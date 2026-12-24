//! Functions that llvm-sys omits or declares with wrong signatures.
//!
//! `tests/coverage.rs` of `llvr` compares llvm-sys with the headers.
//! It fails if a mismatch is not corrected, or if a correction is not needed.

use std::ffi::{c_char, c_uint};

use llvm_sys::lto::{lto_module_t, thinlto_code_gen_t};

/// An object that ThinLTO returns.
#[repr(C)]
#[allow(non_snake_case)]
pub struct LTOObjectBuffer {
    pub Buffer: *const c_char,
    pub Size: usize,
}

unsafe extern "C" {
    /// `llvm-sys` returns a Rust enum, but the result combines its masks.
    pub fn lto_module_get_symbol_attribute(module: lto_module_t, index: c_uint) -> c_uint;

    /// `llvm-sys` returns a structure with private fields.
    pub fn thinlto_module_get_object(cg: thinlto_code_gen_t, index: c_uint) -> LTOObjectBuffer;
}
