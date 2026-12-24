//! Passes may delete what a handle refers to.

use llvr::{Context, Module, PassOpts, Pipeline};

fn main() {
    let ctx = Context::new();
    let mut module = Module::new(&ctx, "m");
    let func = module.add_func("f", ctx.void().func(&[], false));

    let pipeline = Pipeline::from("globaldce");
    pipeline.run(&mut module, None, &PassOpts::new()).unwrap();
    println!("{func}");
}
