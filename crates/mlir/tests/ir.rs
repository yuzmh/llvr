//! Building and reading operations, types and attributes. Without any dialect.

use std::sync::{Arc, Mutex};

use llvr_core::Severity;
use llvr_mlir::{Builder, Context, DYNAMIC, Module, Pipeline, Type, Walk};

#[test]
fn types_are_those_of_the_text() {
    let ctx = Context::new();
    let f32 = ctx.f32();
    let space = Some(ctx.int(64).int(3));
    let same: &[(Type<'_>, &str)] = &[
        (ctx.int(7), "i7"),
        (ctx.index(), "index"),
        (ctx.none(), "none"),
        (ctx.f16(), "f16"),
        (ctx.bf16(), "bf16"),
        (ctx.tf32(), "tf32"),
        (ctx.f64(), "f64"),
        (ctx.f4e2m1fn(), "f4E2M1FN"),
        (ctx.f6e2m3fn(), "f6E2M3FN"),
        (ctx.f6e3m2fn(), "f6E3M2FN"),
        (ctx.f8e3m4(), "f8E3M4"),
        (ctx.f8e4m3(), "f8E4M3"),
        (ctx.f8e4m3fn(), "f8E4M3FN"),
        (ctx.f8e4m3fnuz(), "f8E4M3FNUZ"),
        (ctx.f8e4m3b11fnuz(), "f8E4M3B11FNUZ"),
        (ctx.f8e5m2(), "f8E5M2"),
        (ctx.f8e5m2fnuz(), "f8E5M2FNUZ"),
        (ctx.f8e8m0fnu(), "f8E8M0FNU"),
        (f32.vector(&[4, 8]), "vector<4x8xf32>"),
        (f32.tensor(&[DYNAMIC, 8]), "tensor<?x8xf32>"),
        (f32.memref(&[DYNAMIC], None, space), "memref<?xf32, 3>"),
        (
            f32.memref(&[4, 8], Some(ctx.strided(DYNAMIC, &[16, 1])), None),
            "memref<4x8xf32, strided<[16, 1], offset: ?>>",
        ),
        (ctx.func(&[f32, ctx.index()], &[f32]), "(f32, index) -> f32"),
    ];

    for (ty, text) in same {
        assert_eq!(ty.to_string(), *text);
        assert_eq!(*ty, ctx.parse_type(text).unwrap());
    }

    let mem = f32.memref(&[DYNAMIC, 8], None, space);
    assert_eq!(mem.elem(), Some(f32));
    assert_eq!(mem.dims().collect::<Vec<_>>(), [DYNAMIC, 8]);
    assert_eq!(mem.space(), space);
    assert_eq!((ctx.int(7).bits(), f32.bits()), (Some(7), Some(32)));
    assert_eq!(ctx.index().bits(), None);
    assert_eq!(f32.dims().len(), 0);

    let func = ctx.func(&[f32, ctx.index()], &[mem]);
    assert_eq!(func.inputs().last(), Some(ctx.index()));
    assert_eq!(func.results().next(), Some(mem));
}

#[test]
fn attributes_are_those_of_the_text() {
    let ctx = Context::new();
    let (i32, f32) = (ctx.int(32), ctx.f32());
    let (i, j) = (ctx.dim(0), ctx.dim(1));
    let set = ctx.set(1, 1, &[i, ctx.sym(0) + i * -1 + -1], &[false, false]);
    let bytes: Vec<u8> = [1.0f32, 2.0].iter().flat_map(|x| x.to_ne_bytes()).collect();
    let same = [
        (i32.int(-1), "-1 : i32"),
        (ctx.int(128).int(-1), "-1 : i128"),
        (ctx.int(8).int(255), "-1 : i8"),
        (ctx.index().int(4), "4 : index"),
        (f32.float(0.5), "5.000000e-01 : f32"),
        (ctx.bool(true), "true"),
        (ctx.unit(), "unit"),
        (ctx.str("a\"b"), "\"a\\22b\""),
        (ctx.symbol("f"), "@f"),
        (ctx.array(&[ctx.unit(), f32.attr()]), "[unit, f32]"),
        (ctx.dict(&[("x", i32.int(1))]), "{x = 1 : i32}"),
        (ctx.i32s(&[1, 2]), "array<i32: 1, 2>"),
        (ctx.i64s(&[]), "array<i64>"),
        (
            f32.vector(&[4]).splat(f32.float(1.0)),
            "dense<1.000000e+00> : vector<4xf32>",
        ),
        (
            f32.tensor(&[2]).dense(&bytes),
            "dense<[1.000000e+00, 2.000000e+00]> : tensor<2xf32>",
        ),
        (
            ctx.map(2, 0, &[j.floor_div(4), i.ceil_div(2) + 1]).attr(),
            "affine_map<(d0, d1) -> (d1 floordiv 4, d0 ceildiv 2 + 1)>",
        ),
        (ctx.identity(2).attr(), "affine_map<(d0, d1) -> (d0, d1)>"),
        (
            set.attr(),
            "affine_set<(d0)[s0] : (d0 >= 0, -d0 + s0 - 1 >= 0)>",
        ),
    ];

    for (attr, text) in same {
        assert_eq!(attr, ctx.parse_attr(text).unwrap(), "{attr} is not {text}");
    }

    assert_eq!(i32.int(-7).as_int(), Some(-7));
    assert_eq!(ctx.parse_attr("7 : ui64").unwrap().as_int(), Some(7));
    assert_eq!(ctx.int(128).int(1).as_int(), None);
    assert_eq!(f32.float(0.5).as_float(), Some(0.5));
    assert_eq!(f32.float(0.5).ty(), Some(f32));
    assert_eq!(ctx.bool(true).as_bool(), Some(true));
    assert_eq!(ctx.str("x").as_str(), Some("x"));
    assert_eq!(ctx.symbol("f").as_str(), Some("f"));
    assert_eq!(f32.attr().as_type(), Some(f32));
    assert_eq!((ctx.unit().ty(), ctx.unit().as_int()), (None, None));
    assert_eq!(ctx.array(&[ctx.unit()]).items().len(), 1);

    let map = ctx.map(2, 1, &[i + j]).attr().as_map().unwrap();
    assert_eq!((map.dims(), map.syms()), (2, 1));
    assert_eq!(map.results().next(), Some(i + j));
}

/// Invalid requests stop before MLIR reads what is not there.
#[test]
fn wrong_requests_panic() {
    let ctx = Context::new();
    let module = Module::new(&ctx);
    let f32 = ctx.f32();
    let wrong: &[&dyn Fn()] = &[
        &|| drop(f32.vector(&[0]).to_string()),
        &|| drop(ctx.none().tensor(&[2]).vector(&[2]).to_string()),
        &|| drop(f32.int(1).to_string()),
        &|| drop(ctx.int(8).float(1.0).to_string()),
        &|| drop(f32.vector(&[2]).splat(ctx.f64().float(1.0)).to_string()),
        &|| drop(f32.tensor(&[DYNAMIC]).splat(f32.float(1.0)).to_string()),
        &|| drop(f32.tensor(&[3]).dense(&[0; 8]).to_string()),
        &|| drop(ctx.map(1, 0, &[ctx.dim(0) + ctx.dim(1)]).to_string()),
        &|| drop(ctx.dim(0).modulo(0).to_string()),
        &|| drop(module.op().result(0).to_string()),
        &|| drop(format!("{:?}", module.op().region(1))),
        &|| module.op().erase(),
    ];

    for (k, f) in wrong.iter().enumerate() {
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        assert!(out.is_err(), "request {k} is accepted");
    }
}

#[test]
fn builds_and_changes_operations() {
    let ctx = Context::new();
    ctx.allow_unregistered(true);

    let mut module = Module::new(&ctx);
    let i32 = ctx.int(32);

    {
        let mut b = Builder::new(&module);
        b.set_loc(ctx.loc("a.x", 3, 4).named("v"));

        let f = b.op("t.func").attr("sym_name", ctx.str("f")).regions(2);
        let f = f.build();
        let entry = f.region(0).add_block(&[i32, i32], b.loc());
        let exit = f.region(0).add_block(&[i32], b.loc());

        let sum = b.within(entry, |b| {
            let (x, y) = (entry.arg(0), entry.arg(1));
            let sum = b.op("t.add").operands(&[x, y]).results(&[i32]).build();
            b.op("t.br")
                .operands(&[sum.result(0)])
                .succs(&[exit])
                .build();

            sum
        });
        b.within(exit, |b| b.op("t.ret").operands(&[exit.arg(0)]).build());
        module.op().verify().unwrap();

        assert_eq!(module.op().find("f"), Some(f));
        assert_eq!(module.op().find("g"), None);
        assert_eq!((f.name(), f.parent()), ("t.func", Some(module.op())));
        assert_eq!(f.region(0).blocks().count(), 2);
        assert_eq!((f.body(), entry.next()), (entry, Some(exit)));
        assert_eq!((exit.parent(), exit.region()), (Some(f), f.region(0)));
        assert_eq!(entry.ops().count(), 2);
        assert_eq!(sum.next().unwrap().succs().next(), Some(exit));
        assert_eq!(sum.loc().to_string(), "loc(\"v\"(\"a.x\":3:4))");

        let (x, value) = (entry.arg(0), sum.result(0));
        assert_eq!(
            (value.def(), value.block(), value.pos()),
            (Some(sum), None, 0)
        );
        assert_eq!((x.def(), x.block()), (None, Some(entry)));
        assert_eq!(x.uses().collect::<Vec<_>>(), [(sum, 0)]);
        x.replace(entry.arg(1));
        assert_eq!(x.uses().count(), 0);
        sum.set_operand(1, x);
        assert_eq!(sum.operands().collect::<Vec<_>>(), [entry.arg(1), x]);

        sum.set_attr("k", ctx.unit());
        assert_eq!(sum.attrs().collect::<Vec<_>>(), [("k", ctx.unit())]);
        assert!(sum.remove_attr("k") && !sum.remove_attr("k"));

        b.before(sum);
        let copy = b.copy(sum);
        assert_eq!(copy.next(), Some(sum));
        sum.move_before(copy);
        assert_eq!(sum.next(), Some(copy));
        copy.erase();

        let mut names = Vec::new();
        module.op().walk(|op| {
            names.push(op.name());
            if op.name() == "t.br" {
                Walk::Stop
            } else {
                Walk::On
            }
        });
        assert_eq!(names, ["builtin.module", "t.func", "t.add", "t.br"]);

        let mut count = 0;
        module.op().walk(|op| {
            count += 1;
            if op == f { Walk::Skip } else { Walk::On }
        });
        assert_eq!(count, 2);
    }

    let text = module.to_string();
    assert_eq!(Module::parse(&ctx, &text).unwrap().to_string(), text);
    assert_eq!(module.clone().to_string(), text);

    let pipe = Pipeline::new(&ctx, "symbol-dce,cse").unwrap();
    pipe.run(&mut module).unwrap();
    assert!(pipe.to_string().contains("cse"));
}

#[test]
fn errors_have_the_text_of_mlir() {
    let mut ctx = Context::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    ctx.on_diagnostic(move |d| log.lock().unwrap().push((d.severity(), d.to_string())));

    let err = Module::parse(&ctx, "module {\n  nonsense.op\n}").unwrap_err();
    assert!(err.message().contains(":2:3"), "{err}");
    assert!(err.message().contains("nonsense"), "{err}");

    assert!(ctx.parse_type("vector<").is_err());
    assert!(ctx.parse_attr("#no.such").is_err());
    assert!(Module::open(&ctx, "/no/such/file").is_err());

    let err = Pipeline::new(&ctx, "no-such-pass").unwrap_err();
    assert!(err.message().contains("no-such-pass"), "{err}");

    let module = Module::new(&ctx);
    let b = Builder::new(&module);
    assert!(!ctx.has_op("t.op") && ctx.has_op("builtin.module"));
    let cast = b.op("builtin.module").infer().unwrap_err();
    assert!(cast.message().contains("infer"), "{cast}");

    // Every error went to its caller.
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .all(|(s, _)| *s != Severity::Error)
    );
}

#[test]
fn a_context_moves_between_threads() {
    let mut ctx = Context::new();
    ctx.use_threads(true);

    std::thread::spawn(move || {
        let mut module = Module::new(&ctx);
        let pipe = Pipeline::new(&ctx, "canonicalize").unwrap();
        pipe.run(&mut module).unwrap();
    })
    .join()
    .unwrap();
}
