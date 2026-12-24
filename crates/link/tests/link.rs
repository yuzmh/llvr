//! Linking.

use std::sync::atomic::{AtomicU32, Ordering};

use llvr_core::Context;
use llvr_link::link;

static ERRORS: AtomicU32 = AtomicU32::new(0);

#[test]
fn links() {
    let ctx = Context::new();
    let mut a = llvr_ir::parse(&ctx, "declare i32 @f()\n@g = external global i32").unwrap();
    let b = llvr_ir::parse(&ctx, "define i32 @f() {\n  ret i32 1\n}\n@g = global i32 2").unwrap();

    link(&mut a, b).unwrap();
    assert!(!a.func("f").unwrap().is_decl());
    assert!(a.global("g").unwrap().init().is_some());
}

#[test]
fn reports_conflicts() {
    let mut ctx = Context::new();
    ctx.on_diagnostic(|_| {
        ERRORS.fetch_add(1, Ordering::Relaxed);
    });
    let parse = || llvr_ir::parse(&ctx, "define void @f() {\n  ret void\n}").unwrap();

    assert!(link(&mut parse(), parse()).is_err());
    assert_eq!(ERRORS.load(Ordering::Relaxed), 1);
}

#[test]
fn rejects_other_contexts() {
    let (a, b) = (Context::new(), Context::new());
    let mut into = llvr_ir::parse(&a, "").unwrap();

    assert!(link(&mut into, llvr_ir::parse(&b, "").unwrap()).is_err());
}

/// Linking merges types with equal bodies and moves their names.
#[test]
fn keeps_copied_names() {
    let ctx = Context::new();
    let code = "%t = type { ptr, i32 }\n@x = ";
    let mut a = llvr_ir::parse(&ctx, &format!("{code}external global %t")).unwrap();
    let b = llvr_ir::parse(&ctx, &format!("{code}global %t zeroinitializer")).unwrap();
    let ty = b.global("x").unwrap().value_type().name().unwrap();
    let ty = ctx.named_type(&ty).unwrap();
    let name = ty.name().unwrap();

    link(&mut a, b).unwrap();
    assert!(name.starts_with("t."));
}
