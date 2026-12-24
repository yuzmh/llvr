//! Modules of one context share state without locks.

use llvr::{Context, Module};

fn share<T: Sync>(_: T) {}

fn main() {
    let ctx = Context::new();
    share(Module::new(&ctx, "m"));
}
