//! Verification.

use llvr_ana::Verify;
use llvr_core::{Builder, Context, Module};

#[test]
fn lists_violations() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let f = module.add_func("broken", ctx.void().func(&[], false));
    let block = f.append_block("entry");

    let error = module.verify().unwrap_err();
    assert!(
        error.message().contains("does not have terminator"),
        "{error}"
    );
    assert!(f.verify().unwrap_err().message().contains("`broken`"));

    let mut b = Builder::new(&module);
    b.at_end(block);
    b.ret_void();
    module.verify().unwrap();
    f.verify().unwrap();
}
