//! Construction, inspection and transformation of IR.

use llvr_ana::Verify;
use llvr_core::{
    Buffer, Builder, Context, FastMath, GepFlags, IntPred, Module, Opcode, Ordering, SyncScope,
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

    b.at_end(entry);
    b.br(body);

    b.at_end(body);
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

    b.at_end(exit);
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

    assert_eq!(ops.first(), Some(&Opcode::Phi));
    assert_eq!(ops.last(), Some(&Opcode::CondBr));
    assert!(ops.iter().eq(back.iter().rev()));
    assert_eq!(body.terminator().unwrap().succs().count(), 2);
}

#[test]
fn folds_constants_and_reads_flags() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let mut b = Builder::new(&module);
    let f32 = ctx.f32();
    let f = module.add_func("f", f32.func(&[f32], false));

    b.at_end(f.append_block(""));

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

        b.at_end(f.entry().unwrap());
        b.add(f.param(0).unwrap(), ctx.i64().val(1), "");
    }

    #[test]
    #[should_panic(expected = "another function or module")]
    fn other_function() {
        let ctx = Context::new();
        let module = setup(&ctx);
        let mut b = Builder::new(&module);
        let (f, g) = (module.func("f").unwrap(), module.func("g").unwrap());

        b.at_end(f.entry().unwrap());
        b.add(f.param(0).unwrap(), g.param(0).unwrap(), "");
    }

    #[test]
    #[should_panic(expected = "another function or module")]
    fn other_context() {
        let (ctx, other) = (Context::new(), Context::new());
        let module = setup(&ctx);
        let mut b = Builder::new(&module);

        b.at_end(module.func("f").unwrap().entry().unwrap());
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
fn selects_casts() {
    let ctx = Context::new();
    let (i8, i32, f32, ptr) = (ctx.i8(), ctx.i32(), ctx.f32(), ctx.ptr(0));
    let op = |from: llvr_core::Type<'_>, signed, to| from.null().cast_op(signed, to, true);

    assert_eq!(op(i8, false, i32), Some(Opcode::ZExt));
    assert_eq!(op(i8, true, i32), Some(Opcode::SExt));
    assert_eq!(op(i32, true, i8), Some(Opcode::Trunc));
    assert_eq!(op(i32, false, f32), Some(Opcode::UIToFP));
    assert_eq!(op(f32, false, i32), Some(Opcode::FPToSI));
    assert_eq!(op(ptr, false, ctx.ptr(1)), Some(Opcode::AddrSpaceCast));
    assert_eq!(op(ptr, false, ptr), Some(Opcode::BitCast));
    assert_eq!(op(i8.vector(4), false, i32), Some(Opcode::BitCast));
    assert_eq!(op(i8.vector(4), false, i32.vector(4)), Some(Opcode::ZExt));
    assert_eq!(op(ptr, false, f32), None);
    assert_eq!(op(i8.array(4), false, i32), None);
}

#[test]
fn scopes_atomics() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let f = module.add_func("f", ctx.void().func(&[ctx.ptr(0)], false));
    let mut b = Builder::new(&module);
    b.at_end(f.append_block("entry"));

    let agent = ctx.sync_scope("agent");
    assert_eq!(ctx.sync_scope("singlethread"), SyncScope::THREAD);
    assert_ne!(agent, SyncScope::SYSTEM);

    let fence = b.fence(Ordering::SeqCst, agent);
    assert_eq!((fence.is_atomic(), fence.sync_scope()), (true, Some(agent)));
    assert_eq!(
        fence.to_string().trim(),
        "fence syncscope(\"agent\") seq_cst"
    );
    fence.set_sync_scope(SyncScope::SYSTEM);
    assert_eq!(fence.to_string().trim(), "fence seq_cst");

    let load = b
        .load(ctx.i32(), f.param(0).unwrap(), "x")
        .as_inst()
        .unwrap();
    assert_eq!((load.is_atomic(), load.sync_scope()), (false, None));
}

/// The number of a scope means another one, or none, in other contexts.
#[test]
#[should_panic(expected = "the scope belongs to another context")]
fn rejects_scopes_of_other_contexts() {
    let (ctx, other) = (Context::new(), Context::new());
    let module = Module::new(&ctx, "m");
    let f = module.add_func("f", ctx.void().func(&[], false));
    let mut b = Builder::new(&module);
    b.at_end(f.append_block("entry"));
    b.fence(Ordering::SeqCst, other.sync_scope("agent"));
}

#[test]
fn borrows_buffers() {
    let bytes = *b"some bytes";
    // SAFETY: the bytes outlive the buffer.
    let buf = unsafe { Buffer::borrow(&bytes, "bytes") };
    assert_eq!((buf.as_ptr(), &*buf), (bytes.as_ptr(), &bytes[..]));
}
