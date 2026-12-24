//! Handles borrow their module.

use llvr::{Context, Module};

fn main() {
    let ctx = Context::new();
    let func = {
        let module = Module::new(&ctx, "m");
        module.add_func("f", ctx.void().func(&[], false))
    };
    println!("{func}");
}
