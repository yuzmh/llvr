//! Arguments and results of interpreted calls.

use std::ffi::c_void;
use std::fmt;

use llvm_sys::execution_engine::*;
use llvr_core::{Type, TypeKind};

/// An argument or result of [`Engine::run`](crate::Engine::run).
pub struct GenericValue(LLVMGenericValueRef);

impl GenericValue {
    /// Takes ownership of a raw value.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid value that nothing else disposes.
    pub unsafe fn from_raw(raw: LLVMGenericValueRef) -> Self {
        Self(raw)
    }

    /// Creates an integer of a type.
    #[track_caller]
    pub fn int(ty: Type<'_>, n: u64, signed: bool) -> Self {
        assert!(ty.is_int(), "`{ty}` is not an integer type");

        // SAFETY: the type is an integer type.
        Self(unsafe { LLVMCreateGenericValueOfInt(ty.as_raw(), n, signed.into()) })
    }

    /// Creates a `float` or `double`.
    #[track_caller]
    pub fn float(ty: Type<'_>, x: f64) -> Self {
        expect_float(ty);

        // SAFETY: LLVM supports the type.
        Self(unsafe { LLVMCreateGenericValueOfFloat(ty.as_raw(), x) })
    }

    /// Creates a pointer.
    #[expect(clippy::not_unsafe_ptr_arg_deref, reason = "it is only stored")]
    pub fn ptr(p: *mut c_void) -> Self {
        // SAFETY: the pointer is only stored.
        Self(unsafe { LLVMCreateGenericValueOfPointer(p) })
    }

    /// Returns the bit width of an integer.
    pub fn width(&self) -> u32 {
        // SAFETY: the value is valid.
        unsafe { LLVMGenericValueIntWidth(self.0) }
    }

    /// Returns the low 64 bits of an integer.
    pub fn to_int(&self, signed: bool) -> u64 {
        // SAFETY: the value is valid.
        unsafe { LLVMGenericValueToInt(self.0, signed.into()) }
    }

    /// Returns a pointer.
    pub fn to_ptr(&self) -> *mut c_void {
        // SAFETY: the value is valid, and LLVM initializes all of it.
        unsafe { LLVMGenericValueToPointer(self.0) }
    }

    /// Returns a `float` or `double`, which must be the type of the value.
    #[track_caller]
    pub fn to_float(&self, ty: Type<'_>) -> f64 {
        expect_float(ty);

        // SAFETY: LLVM supports the type, and initializes all of the value.
        unsafe { LLVMGenericValueToFloat(ty.as_raw(), self.0) }
    }

    /// Returns the raw value.
    pub fn as_raw(&self) -> LLVMGenericValueRef {
        self.0
    }
}

#[track_caller]
fn expect_float(ty: Type<'_>) {
    assert!(
        matches!(ty.kind(), TypeKind::Float | TypeKind::Double),
        "`{ty}` is neither `float` nor `double`"
    );
}

impl Drop for GenericValue {
    fn drop(&mut self) {
        // SAFETY: the value is owned.
        unsafe { LLVMDisposeGenericValue(self.0) }
    }
}

impl fmt::Debug for GenericValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GenericValue({:p})", self.0)
    }
}
