//! Programs that must not compile.

#[cfg(feature = "full")]
#[test]
fn rejects_unsound_programs() {
    trybuild::TestCases::new().compile_fail("tests/fail/*.rs");
}
