//! The functions of the dialects, and the passes around them.

#![cfg(all(
    feature = "affine",
    feature = "arith",
    feature = "linalg",
    feature = "math",
    feature = "scf",
    feature = "tensor",
    feature = "bufferization",
    feature = "cf",
    feature = "func",
    feature = "llvm",
    feature = "memref",
    feature = "vector"
))]

use llvr_ana::Verify;
use llvr_core::{FloatPred, IntPred};
use llvr_mlir::{
    Builder, Context, DYNAMIC, Module, Pipeline, Value, affine, arith, func,
    linalg::{self, Iter},
    llvm, math, memref, scf, tensor,
    vector::{self, Kind},
};

/// What takes loops, vectors and memory to LLVM.
const DOWN: &str = "lower-affine,convert-scf-to-cf,expand-strided-metadata,lower-affine,\
    convert-math-to-llvm,convert-vector-to-llvm,finalize-memref-to-llvm,convert-arith-to-llvm,\
    convert-func-to-llvm,convert-cf-to-llvm,reconcile-unrealized-casts";

fn index<'m>(b: &Builder<'m>, value: i64) -> Value<'m> {
    arith::constant(b, b.ctx().index().int(value))
}

/// Runs passes, and returns the text.
fn run(module: &mut Module<'_>, passes: &str) -> String {
    let pipe = Pipeline::new(module.ctx(), passes).unwrap();
    pipe.run(module).unwrap();

    module.to_string()
}

/// Checks that the module becomes a valid one of LLVM.
fn lower(module: &mut Module<'_>, passes: &str) -> String {
    run(module, &format!("{passes}{DOWN}"));

    let ctx = llvr_core::Context::new();
    let out = module.to_llvm(&ctx).unwrap();
    out.verify().unwrap();

    out.to_string()
}

/// `sqrt(x) + y` of tensors in two operations.
fn tensors(ctx: &Context) -> Module<'_> {
    let module = Module::new(ctx);
    let mut b = Builder::new(&module);
    let ty = ctx.f32().tensor(&[DYNAMIC, 8]);
    let f = func::func(&b, "f", &[ty, ty], &[ty]);
    let (x, y) = (f.body().arg(0), f.body().arg(1));
    let maps = [ctx.identity(2); 3];

    b.within(f.body(), |b| {
        let zero = index(b, 0);
        let size = tensor::dim(b, x, zero);
        let out = tensor::empty(b, ty, &[size]);
        let iters = [Iter::Parallel; 2];

        let root = linalg::generic(b, &[x], &[out], &maps[..2], &iters);
        b.within(root.body(), |b| {
            let v = math::sqrt(b, root.body().arg(0));
            linalg::yields(b, &[v])
        });

        let sum = linalg::generic(b, &[root.result(0), y], &[out], &maps, &iters);
        b.within(sum.body(), |b| {
            let v = arith::addf(b, sum.body().arg(0), sum.body().arg(1));
            linalg::yields(b, &[v])
        });
        func::ret(b, &[sum.result(0)]);
    });

    drop(b);
    module.op().verify().unwrap();

    module
}

#[test]
fn fuses_and_bufferizes_tensors() {
    let ctx = Context::new();
    let mut module = tensors(&ctx);

    let text = run(&mut module, "linalg-fuse-elementwise-ops,canonicalize,cse");
    assert_eq!(text.matches("linalg.generic").count(), 1, "{text}");

    let text = run(
        &mut module,
        "one-shot-bufferize{bufferize-function-boundaries \
         function-boundary-type-conversion=identity-layout-map},\
         func.func(convert-linalg-to-affine-loops,affine-loop-fusion,affine-scalrep),\
         loop-invariant-code-motion,canonicalize",
    );
    assert_eq!(text.matches("affine.for").count(), 2, "{text}");

    let text = run(
        &mut module,
        "func.func(affine-super-vectorize{virtual-vector-size=8})",
    );
    assert!(text.contains("vector<8xf32>"), "{text}");

    let text = lower(&mut module, "func.func(convert-vector-to-scf),");
    assert!(text.contains("<8 x float> @llvm.sqrt"), "{text}");
}

#[test]
fn builds_named_operations() {
    let ctx = Context::new();
    let mut module = Module::new(&ctx);

    {
        let mut b = Builder::new(&module);
        let ty = ctx.f32().tensor(&[4, 4]);
        let f = func::func(&b, "f", &[ty, ty], &[ctx.f32()]);
        let (x, y) = (f.body().arg(0), f.body().arg(1));

        b.within(f.body(), |b| {
            let zero = arith::constant(b, ctx.f32().float(0.0));
            let empty = tensor::empty(b, ty, &[]);
            let fill = linalg::named(b, "linalg.fill", &[zero], &[empty], &[]);
            let sum = linalg::named(b, "linalg.add", &[x, y], &[empty], &[]);
            let mul = linalg::named(
                b,
                "linalg.matmul",
                &[x, sum.result(0)],
                &[fill.result(0)],
                &[],
            );

            let at = index(b, 1);
            let v = tensor::insert(b, zero, mul.result(0), &[at, at]);
            let v = tensor::cast(b, v, ctx.f32().tensor(&[DYNAMIC, 4]));
            let v = tensor::extract(b, v, &[at, at]);
            func::ret(b, &[v]);
        });
        module.op().verify().unwrap();
    }

    lower(
        &mut module,
        "one-shot-bufferize{bufferize-function-boundaries},\
         func.func(convert-linalg-to-loops),",
    );
}

#[cfg(feature = "transform")]
#[test]
fn tiles_with_a_script() {
    let ctx = Context::new();
    let mut module = tensors(&ctx);
    let script = "module attributes {transform.with_named_sequence} {
      transform.named_sequence @__transform_main(%m: !transform.any_op {transform.readonly}) {
        %op = transform.structured.match ops{[\"linalg.generic\"]} in %m
          : (!transform.any_op) -> !transform.any_op
        %tile, %loop = transform.structured.tile_using_for %op tile_sizes [4]
          : (!transform.any_op) -> (!transform.any_op, !transform.any_op)
        transform.yield
      }
    }";
    let script = Module::parse(&ctx, script).unwrap();
    module
        .op()
        .set_attr("transform.with_named_sequence", ctx.unit());
    Builder::new(&module).copy(script.body().first().unwrap());

    let text = run(&mut module, "transform-interpreter,canonicalize");
    assert_eq!(text.matches("scf.for").count(), 2, "{text}");
    assert!(text.contains("tensor.extract_slice"), "{text}");
}

#[test]
fn builds_loops_and_branches() {
    let ctx = Context::new();
    let mut module = Module::new(&ctx);

    {
        let mut b = Builder::new(&module);
        let (f32, idx) = (ctx.f32(), ctx.index());
        let mem = f32.memref(&[DYNAMIC], None, None);

        func::declare(&b, "g", &[f32], &[f32]);
        let f = func::func(&b, "f", &[mem, idx], &[f32]);
        func::set_arg_attr(f, 0, "llvm.noalias", ctx.unit());
        let (x, n) = (f.body().arg(0), f.body().arg(1));

        b.within(f.body(), |b| {
            let (zero, one) = (index(b, 0), index(b, 1));
            let none = arith::constant(b, f32.float(0.0));

            let sum = scf::for_loop(b, zero, n, one, &[none]);
            let (i, acc) = (sum.body().arg(0), sum.body().arg(1));
            b.within(sum.body(), |b| {
                let v = memref::load(b, x, &[i]);
                let more = arith::cmpf(b, FloatPred::Ogt, v, none);

                let part = scf::if_else(b, more, &[f32], true);
                b.within(part.body(), |b| scf::yields(b, &[v]));
                b.within(part.region(1).first().unwrap(), |b| {
                    let v = func::call(b, "g", &[v], &[f32]).result(0);
                    scf::yields(b, &[v])
                });

                let next = arith::addf(b, acc, part.result(0));
                scf::yields(b, &[next]);
            });

            let half = scf::while_loop(b, &[n], &[idx]);
            b.within(half.body(), |b| {
                let v = half.body().arg(0);
                let go = arith::cmpi(b, IntPred::Ugt, v, one);
                scf::condition(b, go, &[v])
            });
            let next = half.region(1).first().unwrap();
            b.within(next, |b| {
                let v = arith::shrui(b, next.arg(0), one);
                scf::yields(b, &[v])
            });

            let all = scf::parallel(b, &[zero], &[n], &[one]);
            b.within(all.body(), |b| {
                memref::store(b, sum.result(0), x, &[all.body().arg(0)]);
                b.op("scf.reduce").build()
            });

            func::ret(b, &[sum.result(0)]);
        });
        module.op().verify().unwrap();
    }

    assert!(module.to_string().contains("llvm.noalias"));
    lower(&mut module, "");
}

#[test]
fn builds_affine_loops() {
    let ctx = Context::new();
    let mut module = Module::new(&ctx);

    {
        let mut b = Builder::new(&module);
        let idx = ctx.index();
        let mem = ctx.f32().memref(&[DYNAMIC], None, None);
        let f = func::func(&b, "f", &[mem, idx], &[]);
        let (x, n) = (f.body().arg(0), f.body().arg(1));

        b.within(f.body(), |b| {
            let none = arith::constant(b, ctx.f32().float(0.0));
            let start = ctx.map(0, 0, &[ctx.constant(0)]);
            let end = ctx.map(0, 1, &[ctx.sym(0)]);
            let next = ctx.map(1, 0, &[ctx.dim(0) + 1]);

            let sum = affine::for_loop(b, (start, &[]), (end, &[n]), 2, &[none]);
            let (i, acc) = (sum.body().arg(0), sum.body().arg(1));
            b.within(sum.body(), |b| {
                let v = affine::load(b, x, ctx.identity(1), &[i]);
                let set = ctx.set(1, 0, &[ctx.dim(0) + -8], &[false]);
                let far = affine::if_else(b, set, &[i], false);
                b.within(far.body(), |b| {
                    affine::store(b, v, x, next, &[i]);
                    affine::yields(b, &[])
                });

                let v = arith::addf(b, acc, v);
                affine::yields(b, &[v])
            });

            let at = affine::apply(b, next, &[n]);
            memref::store(b, sum.result(0), x, &[at]);
            func::ret(b, &[]);
        });
        module.op().verify().unwrap();
    }

    lower(&mut module, "");
}

#[test]
fn builds_vectors_and_numbers() {
    let ctx = Context::new();
    let mut module = Module::new(&ctx);

    {
        let mut b = Builder::new(&module);
        let (f32, i32) = (ctx.f32(), ctx.int(32));
        let vec = f32.vector(&[8]);
        let f = func::func(&b, "f", &[f32, i32], &[f32]);
        let (x, k) = (f.body().arg(0), f.body().arg(1));

        b.within(f.body(), |b| {
            let zero = index(b, 0);
            let mem = memref::alloca(b, f32.memref(&[8], None, None), &[]);
            let size = memref::dim(b, mem, zero);
            let heap = memref::alloc(b, f32.memref(&[DYNAMIC], None, None), &[size]);

            let v = vector::broadcast(b, x, vec);
            let v = vector::fma(b, v, v, v);
            let v = math::fma(b, v, v, v);
            let more = arith::cmpf(b, FloatPred::Une, v, v);
            let v = arith::select(b, more, v, v);
            vector::store(b, v, mem, &[zero]);
            let v = vector::load(b, vec, mem, &[zero]);
            let one = vector::extract(b, v, &[3]);
            let v = vector::insert(b, one, v, &[0]);
            memref::dealloc(b, heap);

            for kind in [Kind::Add, Kind::Mul, Kind::Minnumf, Kind::Maximumf] {
                vector::reduction(b, kind, v);
            }

            let bits = arith::bitcast(b, v, i32.vector(&[8]));

            for kind in [Kind::Minsi, Kind::Maxui, Kind::And, Kind::Or, Kind::Xor] {
                vector::reduction(b, kind, bits);
            }

            let wide = arith::extsi(b, k, ctx.int(64));
            let wide = arith::index_cast(b, wide, ctx.index());
            let wide = arith::index_castui(b, wide, i32);
            let y = arith::sitofp(b, arith::addi(b, wide, k), f32);
            func::ret(b, &[math::powf(b, arith::negf(b, y), x)]);
        });
        module.op().verify().unwrap();
    }

    lower(&mut module, "");
}

/// The dialect alone is enough for a kernel.
#[test]
fn builds_llvm() {
    let ctx = Context::new();
    let module = Module::new(&ctx);
    let mut b = Builder::new(&module);
    let (f32, i64) = (ctx.f32(), ctx.int(64));
    let ty = ctx.void().llvm_func(&[ctx.ptr(1), i64]);
    let f = llvm::func(&b, "k", ty);
    f.set_attr(
        "CConv",
        ctx.parse_attr("#llvm.cconv<ptx_kernelcc>").unwrap(),
    );

    b.within(f.body(), |b| {
        let ptr = llvm::gep(b, f32, f.body().arg(0), f.body().arg(1));
        let v = llvm::load(b, f32, ptr);
        let v = llvm::intrinsic(b, "llvm.nvvm.sqrt.f", &[v], &[f32]).result(0);
        llvm::store(b, v, ptr);
        llvm::ret(b, &[]);
    });
    module.op().verify().unwrap();

    let pair = ctx.llvm_struct(&[f32, i64.llvm_array(2)], false);
    assert_eq!(pair.to_string(), "!llvm.struct<(f32, array<2 x i64>)>");

    let llvm = llvr_core::Context::new();
    let out = module.to_llvm(&llvm).unwrap();
    out.verify().unwrap();
    let text = out.to_string();
    assert!(text.contains("define ptx_kernel void @k"), "{text}");
    assert!(text.contains("getelementptr float"), "{text}");
}
