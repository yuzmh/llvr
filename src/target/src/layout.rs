//! Data layouts.

use std::fmt;

use llvm_sys::target::*;
use llvr_core::raw::with_cstr;
use llvr_core::{Context, Global, Message, Module, Type};

llvr_core::mirror! {
    /// The byte order of a target.
    ByteOrder = LLVMByteOrdering {
        Big = LLVMBigEndian,
        Little = LLVMLittleEndian,
    }
}

/// Sizes, alignments and offsets of types on a target.
pub struct Layout {
    raw: LLVMTargetDataRef,
}

// SAFETY: a layout has no thread affinity, and it is `!Sync`.
unsafe impl Send for Layout {}

macro_rules! sizes {
    ($($(#[$doc:meta])* $name:ident -> $ret:ty = $f:ident;)*) => {
        $(
            $(#[$doc])*
            #[track_caller]
            pub fn $name(&self, ty: Type<'_>) -> $ret {
                expect_sized(ty);

                // SAFETY: the type is sized.
                unsafe { $f(self.raw, ty.as_raw()) }
            }
        )*
    };
}

#[track_caller]
fn expect_sized(ty: Type<'_>) {
    assert!(ty.is_sized(), "`{ty}` has no layout");
}

impl Layout {
    /// Parses a layout string.
    ///
    /// # Safety
    ///
    /// LLVM terminates the process if the string is malformed.
    pub unsafe fn new(text: &str) -> Self {
        // SAFETY: guaranteed by the caller.
        with_cstr(text, |p| unsafe { Self::from_raw(LLVMCreateTargetData(p)) })
    }

    /// Takes ownership of a raw layout.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid layout that nothing else disposes.
    pub unsafe fn from_raw(raw: LLVMTargetDataRef) -> Self {
        Self { raw }
    }

    /// Returns the layout of a module.
    pub fn of(module: &Module<'_>) -> Self {
        // SAFETY: the module owns a valid layout, which is copied.
        unsafe { Self::copy(LLVMGetModuleDataLayout(module.as_raw())) }
    }

    /// Copies a layout.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid layout.
    unsafe fn copy(raw: LLVMTargetDataRef) -> Self {
        // SAFETY: the text comes from a valid layout, and is owned.
        unsafe { Self::new(&Message::from_raw(LLVMCopyStringRepOfTargetData(raw))) }
    }

    /// Makes a module use the layout.
    pub fn apply(&self, module: &mut Module<'_>) {
        // SAFETY: LLVM copies the layout.
        unsafe { LLVMSetModuleDataLayout(module.as_raw(), self.raw) }
    }

    /// Returns the raw layout.
    pub fn as_raw(&self) -> LLVMTargetDataRef {
        self.raw
    }

    /// Returns the byte order.
    pub fn byte_order(&self) -> ByteOrder {
        // SAFETY: the layout is valid.
        unsafe { LLVMByteOrder(self.raw).into() }
    }

    /// Returns the size in bytes of a pointer in an address space.
    pub fn ptr_size(&self, space: u32) -> u32 {
        // SAFETY: the layout is valid.
        unsafe { LLVMPointerSizeForAS(self.raw, space) }
    }

    /// Returns the integer type as wide as a pointer in an address space.
    pub fn int_ptr<'c>(&self, ctx: &'c Context, space: u32) -> Type<'c> {
        // SAFETY: the type belongs to the context.
        unsafe { Type::from_raw(LLVMIntPtrTypeForASInContext(ctx.as_raw(), self.raw, space)) }
    }

    sizes! {
        /// Returns the size in bits.
        bits -> u64 = LLVMSizeOfTypeInBits;
        /// Returns the number of bytes a store writes.
        store_size -> u64 = LLVMStoreSizeOfType;
        /// Returns the distance in bytes between consecutive elements.
        size -> u64 = LLVMABISizeOfType;
        /// Returns the ABI alignment in bytes.
        align -> u32 = LLVMABIAlignmentOfType;
        /// Returns the alignment in bytes in a call frame.
        frame_align -> u32 = LLVMCallFrameAlignmentOfType;
        /// Returns the preferred alignment in bytes.
        pref_align -> u32 = LLVMPreferredAlignmentOfType;
    }

    /// Returns the preferred alignment in bytes of a global variable.
    pub fn global_align(&self, global: Global<'_>) -> u32 {
        // SAFETY: the variable is valid.
        unsafe { LLVMPreferredAlignmentOfGlobal(self.raw, global.as_raw()) }
    }

    /// Returns the index of the struct member that contains a byte offset.
    #[track_caller]
    pub fn field_at(&self, ty: Type<'_>, offset: u64) -> u32 {
        assert!(offset < self.size(ty), "offset {offset} is out of range");
        assert!(!ty.is_empty(), "`{ty}` has no members");

        // SAFETY: the offset is within the struct.
        unsafe { LLVMElementAtOffset(self.raw, ty.as_raw(), offset) }
    }

    /// Returns the byte offset of a struct member.
    #[track_caller]
    pub fn offset(&self, ty: Type<'_>, idx: u32) -> u64 {
        expect_sized(ty);
        assert!(ty.field(idx).is_some(), "`{ty}` has no member {idx}");

        // SAFETY: the member exists.
        unsafe { LLVMOffsetOfElement(self.raw, ty.as_raw(), idx) }
    }
}

impl Clone for Layout {
    fn clone(&self) -> Self {
        // SAFETY: the layout is valid.
        unsafe { Self::copy(self.raw) }
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        // SAFETY: the layout is owned.
        unsafe { LLVMDisposeTargetData(self.raw) }
    }
}

impl fmt::Display for Layout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // SAFETY: the string is owned.
        f.write_str(&unsafe { Message::from_raw(LLVMCopyStringRepOfTargetData(self.raw)) })
    }
}

impl fmt::Debug for Layout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Layout({self})")
    }
}
