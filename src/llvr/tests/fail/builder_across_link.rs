//! Linking changes a module, so no builder may use it.

use llvr::{Builder, Context, Module, link};

fn main() {
    let ctx = Context::new();
    let (mut a, b) = (Module::new(&ctx, "a"), Module::new(&ctx, "b"));
    let builder = Builder::new(&a);

    link(&mut a, b).unwrap();
    println!("{:?}", builder.block());
}
