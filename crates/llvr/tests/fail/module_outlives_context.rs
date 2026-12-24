//! A module borrows its context.

use llvr::{Context, Module};

fn main() {
    let module = {
        let ctx = Context::new();
        Module::new(&ctx, "m")
    };
    println!("{module}");
}
