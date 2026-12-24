//! Ownership of operands.

use ollvm::{Builder, Context, Module};

#[test]
#[should_panic(expected = "belongs to another function")]
fn rejects_operands_of_other_functions() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let sig = ctx.i32().func(&[ctx.i32()], false);
    let (f, g) = (module.add_func("f", sig), module.add_func("g", sig));
    let mut b = Builder::new(&module);
    let x = f.param(0).unwrap();

    b.position_at_end(f.append_block(""));
    b.add(x, x, "");
    b.position_at_end(g.append_block(""));
    b.add(x, x, "");
}

/// LLVM reuses addresses, so the builder must forget deleted operands.
#[test]
fn forgets_deleted_operands() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let sig = ctx.i32().func(&[ctx.i32()], false);
    let (f, g) = (module.add_func("f", sig), module.add_func("g", sig));
    let (mut a, mut b) = (Builder::new(&module), Builder::new(&module));
    a.position_at_end(f.append_block(""));
    b.position_at_end(g.append_block(""));

    let x = f.param(0).unwrap();
    let old = a.add(x, x, "");
    let addr = old.as_raw();
    // SAFETY: the instruction has no uses and is not used afterwards.
    unsafe { old.as_inst().unwrap().erase() };

    let y = g.param(0).unwrap();
    let new = (0..1000)
        .map(|_| b.add(y, y, ""))
        .find(|v| v.as_raw() == addr)
        .expect("the allocator reuses the address");

    let use_new = std::panic::AssertUnwindSafe(|| a.add(new, x, ""));
    assert!(std::panic::catch_unwind(use_new).is_err());
}
