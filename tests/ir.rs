//! Construction, inspection and transformation of IR.

use ollvm::{
    Builder, Context, FastMath, FileType, GepFlags, IntPred, Level, Machine, MachineOpts, Module,
    Op, PassOpts, Pipeline, Target,
};

fn sum(ctx: &Context) -> Module<'_> {
    let module = Module::new(ctx, "sum");
    let mut b = Builder::new(&module);
    let (i32, ptr) = (ctx.i32(), ctx.ptr(0));

    let f = module.add_func("sum", i32.func(&[ptr, i32], false));
    let entry = f.append_block("entry");
    let body = f.append_block("body");
    let exit = f.append_block("exit");
    let (data, len) = (f.param(0).unwrap(), f.param(1).unwrap());

    b.position_at_end(entry);
    b.br(body);

    b.position_at_end(body);
    let i = b.phi(i32, "i");
    let acc = b.phi(i32, "acc");
    let addr = b.gep(i32, data, &[*i], GepFlags::INBOUNDS, "addr");
    let v = b.load(i32, addr, "v");
    let next_acc = b.add(*acc, v, "acc.next");
    let next_i = b.nuw_add(*i, i32.val(1), "i.next");
    let more = b.icmp(IntPred::Ult, next_i, len, "more");
    b.cond_br(more, body, exit);

    i.add_incoming(&[(i32.val(0), entry), (next_i, body)]);
    acc.add_incoming(&[(i32.val(0), entry), (next_acc, body)]);

    b.position_at_end(exit);
    b.ret(next_acc);
    drop(b);

    module.verify().unwrap();
    module
}

#[test]
fn builds_and_iterates() {
    let ctx = Context::new();
    let module = sum(&ctx);

    let names: Vec<_> = module
        .funcs()
        .flat_map(|f| f.blocks())
        .map(|b| b.name())
        .collect();
    assert_eq!(names, ["entry", "body", "exit"]);

    let body = module.func("sum").unwrap().blocks().nth(1).unwrap();
    let ops: Vec<_> = body.insts().map(|i| i.op()).collect();
    let back: Vec<_> = body.insts().rev().map(|i| i.op()).collect();

    assert_eq!(ops.first(), Some(&Op::Phi));
    assert_eq!(ops.last(), Some(&Op::CondBr));
    assert!(ops.iter().eq(back.iter().rev()));
    assert_eq!(body.terminator().unwrap().succs().count(), 2);
}

#[test]
fn runs_pipelines() {
    let ctx = Context::new();
    let mut module = sum(&ctx);

    let pipe = Pipeline::new().default(Level::O2);
    module.run(&pipe, None, &PassOpts::new()).unwrap();
    module.verify().unwrap();

    let err = module.run("no-such-pass", None, &PassOpts::new());
    assert!(err.unwrap_err().message().contains("no-such-pass"));
}

#[test]
fn emits_objects() {
    Target::init_all();

    let ctx = Context::new();
    let mut module = sum(&ctx);
    let triple = Target::default_triple();
    let machine = Machine::new(&triple, &MachineOpts::default()).unwrap();

    module.set_triple(&triple);
    module.set_layout(&machine.layout());

    let asm = machine.emit(&mut module.clone(), FileType::Asm).unwrap();
    let obj = machine.emit(&mut module, FileType::Object).unwrap();

    assert!(std::str::from_utf8(&asm).unwrap().contains("sum:"));
    assert_eq!(&obj[..4], b"\x7fELF");
}

#[test]
fn round_trips() {
    let ctx = Context::new();
    let module = sum(&ctx);

    let text = Module::parse_str(&ctx, &module.to_string()).unwrap();
    let code = Module::from_bitcode(&ctx, &module.bitcode()).unwrap();
    let lazy = Module::from_bitcode_lazy(&ctx, module.bitcode()).unwrap();

    for other in [&text, &code, &lazy] {
        assert_eq!(
            other.func("sum").unwrap().value_type(),
            module.func("sum").unwrap().value_type()
        );
    }

    assert!(Module::parse_str(&ctx, "define nonsense").is_err());
}

#[test]
fn folds_constants_and_reads_flags() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let mut b = Builder::new(&module);
    let f32 = ctx.f32();
    let f = module.add_func("f", f32.func(&[f32], false));

    b.position_at_end(f.append_block(""));

    let four = b.add(ctx.i32().val(1), ctx.i32().val(3), "");
    assert_eq!(four.as_u64(), Some(4));

    let x = f.param(0).unwrap();
    let y = b.fmul(x, x, "y");
    let inst = y.as_inst().unwrap();
    inst.set_fast_math(FastMath::REASSOC | FastMath::CONTRACT);
    b.ret(y);

    assert!(inst.fast_math().unwrap().has(FastMath::CONTRACT));
    assert!(!inst.fast_math().unwrap().has(FastMath::NO_NANS));
    assert_eq!(inst.nuw(), None);
    module.verify().unwrap();
}

mod misuse {
    use super::*;

    fn setup<'c>(ctx: &'c Context) -> Module<'c> {
        let module = Module::new(ctx, "m");
        let i32 = ctx.i32();

        for name in ["f", "g"] {
            module
                .add_func(name, i32.func(&[i32], false))
                .append_block("entry");
        }

        module
    }

    #[test]
    #[should_panic(expected = "expected `i32`")]
    fn mixed_types() {
        let ctx = Context::new();
        let module = setup(&ctx);
        let mut b = Builder::new(&module);
        let f = module.func("f").unwrap();

        b.position_at_end(f.entry().unwrap());
        b.add(f.param(0).unwrap(), ctx.i64().val(1), "");
    }

    #[test]
    #[should_panic(expected = "another function or module")]
    fn other_function() {
        let ctx = Context::new();
        let module = setup(&ctx);
        let mut b = Builder::new(&module);
        let (f, g) = (module.func("f").unwrap(), module.func("g").unwrap());

        b.position_at_end(f.entry().unwrap());
        b.add(f.param(0).unwrap(), g.param(0).unwrap(), "");
    }

    #[test]
    #[should_panic(expected = "another function or module")]
    fn other_context() {
        let (ctx, other) = (Context::new(), Context::new());
        let module = setup(&ctx);
        let mut b = Builder::new(&module);

        b.position_at_end(module.func("f").unwrap().entry().unwrap());
        b.ret(other.i32().val(1));
    }

    #[test]
    #[should_panic(expected = "no insertion point")]
    fn unpositioned() {
        let ctx = Context::new();
        let module = setup(&ctx);

        Builder::new(&module).unreachable();
    }
}

#[test]
fn parses_inline_text() {
    let ctx = Context::new();
    let module = ollvm::llvm!(&ctx, "define void @f() {\n  ret void\n}").unwrap();
    assert!(module.func("f").is_some());

    let error = ollvm::llvm!(&ctx, "define nonsense").unwrap_err();
    assert!(error.message().contains(file!()), "{error}");
}
