//! Programs that must not compile.

#[cfg(all(feature = "full", feature = "mlir"))]
#[test]
fn rejects_unsound_programs() {
    trybuild::TestCases::new().compile_fail("tests/fail/*.rs");
}
