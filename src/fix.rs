//! Functions that llvm-sys omits or declares with wrong signatures.
//!
//! `tests/coverage.rs` compares llvm-sys with the headers and fails if a
//! mismatch is not corrected here, or if a correction is no longer needed.

use std::ffi::c_char;

use llvm_sys::prelude::*;

unsafe extern "C" {
    /// Returns the bytes of constant data. llvm-sys passes the length by value.
    pub fn LLVMGetRawDataValues(C: LLVMValueRef, SizeInBytes: *mut usize) -> *const c_char;

    /// Creates a constant byte from text. llvm-sys truncates the length.
    pub fn LLVMConstByteOfStringAndSize(
        ByteTy: LLVMTypeRef,
        Text: *const c_char,
        SLen: usize,
        Radix: u8,
    ) -> LLVMValueRef;
}
