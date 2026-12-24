//! Linking changes a module, so no builder may use it.

use llvr::{Builder, Context, Module, link};

fn main() {
    let ctx = Context::new();
    let (mut a, b) = (Module::new(&ctx, "a"), Module::new(&ctx, "b"));
    // SAFETY: the operands have the right types and belong to the function.
    let builder = Builder::new(&a);

    link(&mut a, b).unwrap();
    println!("{:?}", builder.block());
}
