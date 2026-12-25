//! Passes may delete an operation, so no handle outlives them.

use llvr::mlir::{Context, Module, Pipeline};

fn main() {
    let ctx = Context::new();
    let mut module = Module::new(&ctx);
    let body = module.body();
    let pipeline = Pipeline::new(&ctx, "cse").unwrap();
    pipeline.run(&mut module).unwrap();
    println!("{body}");
}
