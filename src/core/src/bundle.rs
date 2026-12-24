//! Operand bundles.

use std::ffi::c_uint;
use std::fmt;
use std::marker::PhantomData;

use llvm_sys::core::*;
use llvm_sys::prelude::*;

use crate::error::text;
use crate::val::Value;

/// A tagged set of operands attached to a call.
#[repr(transparent)]
pub struct Bundle<'m> {
    raw: LLVMOperandBundleRef,
    life: PhantomData<Value<'m>>,
}

impl<'m> Bundle<'m> {
    /// Creates a bundle.
    pub fn new(tag: &str, args: &[Value<'m>]) -> Self {
        // SAFETY: LLVM copies the tag and the operand list.
        let raw = unsafe {
            LLVMCreateOperandBundle(
                tag.as_ptr().cast(),
                tag.len(),
                Value::raw_slice(args),
                args.len() as c_uint,
            )
        };

        Self {
            raw,
            life: PhantomData,
        }
    }

    /// Returns the bundles of a call.
    pub fn of(call: crate::Instruction<'m>) -> Vec<Self> {
        if !call.is_call() {
            return Vec::new();
        }

        // SAFETY: the indices are in range, and each result is owned.
        unsafe {
            (0..LLVMGetNumOperandBundles(call.as_raw()))
                .map(|i| Self {
                    raw: LLVMGetOperandBundleAtIndex(call.as_raw(), i),
                    life: PhantomData,
                })
                .collect()
        }
    }

    pub(crate) fn raw_slice(bundles: &[Self]) -> *mut LLVMOperandBundleRef {
        bundles.as_ptr().cast_mut().cast()
    }

    /// Returns the tag.
    pub fn tag(&self) -> &str {
        let mut len = 0;

        // SAFETY: the tag is owned by the bundle.
        unsafe {
            let ptr = LLVMGetOperandBundleTag(self.raw, &mut len);
            text(ptr, len)
        }
    }

    /// Iterates over the operands.
    pub fn args(&self) -> impl Iterator<Item = Value<'m>> {
        // SAFETY: the indices are in range.
        let len = unsafe { LLVMGetNumOperandBundleArgs(self.raw) };
        (0..len).map(|i| unsafe { Value::from_raw(LLVMGetOperandBundleArgAtIndex(self.raw, i)) })
    }
}

impl Drop for Bundle<'_> {
    fn drop(&mut self) {
        // SAFETY: the bundle is owned.
        unsafe { LLVMDisposeOperandBundle(self.raw) }
    }
}

impl fmt::Debug for Bundle<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple(self.tag())
            .field(&self.args().collect::<Vec<_>>())
            .finish()
    }
}
