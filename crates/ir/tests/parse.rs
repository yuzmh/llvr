//! Parsing.

use llvr_core::{Buffer, Context};

#[test]
fn parses_inline_text() {
    let ctx = Context::new();
    let module = llvr_ir::llvm!(&ctx, "define void @f() {\n  ret void\n}").unwrap();
    assert!(module.func("f").is_some());

    let error = llvr_ir::llvm!(&ctx, "define nonsense").unwrap_err();
    assert!(error.message().contains(file!()), "{error}");
}

#[test]
fn names_buffers() {
    let ctx = Context::new();
    assert!(
        llvr_ir::parse(&ctx, "@g = global i32 1")
            .unwrap()
            .global("g")
            .is_some()
    );

    let bad = Buffer::new("define nonsense", "input.ll");
    let error = llvr_ir::parse_buffer(&ctx, &bad).unwrap_err();
    assert!(error.message().contains("input.ll:1"), "{error}");
}
