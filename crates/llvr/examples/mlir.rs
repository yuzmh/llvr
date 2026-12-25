//! Builds a loop over vectors in MLIR, turns it into LLVM, and runs it.

use llvr::{
    LLJIT, Result, SafeModule, Verify,
    mlir::{
        Builder, Context, Module, Pipeline, arith, func, scf,
        vector::{self, Kind},
    },
};

const LEN: i64 = 1024;

/// The dot product of two arrays, eight elements at a time.
fn build(ctx: &Context) -> Result<Module<'_>> {
    let module = Module::new(ctx);
    let mut b = Builder::new(&module);
    let (f32, index) = (ctx.f32(), ctx.index());
    let (mem, vec) = (f32.memref(&[LEN], None, None), f32.vector(&[8]));

    let f = func::func(&b, "dot", &[mem, mem], &[f32]);
    let (x, y) = (f.body().arg(0), f.body().arg(1));

    b.within(f.body(), |b| {
        let [start, end, step] = [0, LEN, 8].map(|k| arith::constant(b, index.int(k)));
        let zero = arith::constant(b, vec.splat(f32.float(0.0)));

        let sum = scf::for_loop(b, start, end, step, &[zero]);
        let (i, acc) = (sum.body().arg(0), sum.body().arg(1));

        b.within(sum.body(), |b| {
            let u = vector::load(b, vec, x, &[i]);
            let v = vector::load(b, vec, y, &[i]);
            scf::yields(b, &[vector::fma(b, u, v, acc)])
        });

        let total = vector::reduction(b, Kind::Add, sum.result(0));
        func::ret(b, &[total])
    });

    drop(b);
    module.op().verify()?;

    Ok(module)
}

fn main() -> Result<()> {
    let ctx = Context::new();
    let mut module = build(&ctx)?;
    println!("{module}");

    let pipeline = Pipeline::new(
        &ctx,
        "convert-scf-to-cf,convert-vector-to-llvm,finalize-memref-to-llvm,\
         convert-func-to-llvm{use-bare-ptr-memref-call-conv},convert-arith-to-llvm,\
         convert-cf-to-llvm,reconcile-unrealized-casts",
    )?;
    pipeline.run(&mut module)?;

    let code = SafeModule::new(llvr::Context::new(), |llvm| {
        let code = module.to_llvm(llvm)?;
        code.verify()?;
        println!("{code}");

        Ok(code)
    })?;

    let jit = LLJIT::new()?;
    jit.main().add_module(code)?;
    let dot = jit.get::<extern "C" fn(*const f32, *const f32) -> f32>("dot")?;

    let x = vec![2.0; LEN as usize];
    let y = vec![0.5; LEN as usize];
    assert_eq!(dot(x.as_ptr(), y.as_ptr()), LEN as f32);

    Ok(())
}
