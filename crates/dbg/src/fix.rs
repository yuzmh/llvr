//! Functions that llvm-sys omits or declares with wrong signatures.
//!
//! `tests/coverage.rs` of `llvr` compares llvm-sys with the headers.
//! It fails if a mismatch is not corrected, or if a correction is not needed.

use std::ffi::{c_char, c_uint};

use llvm_sys::prelude::*;

unsafe extern "C" {
    /// Replaces the type of a subprogram. Missing from llvm-sys.
    pub fn LLVMDISubprogramReplaceType(
        Subprogram: LLVMMetadataRef,
        SubroutineType: LLVMMetadataRef,
    );

    /// Creates an array type with dynamic bounds. llvm-sys passes one subscript
    /// instead of an array.
    pub fn LLVMDIBuilderCreateDynamicArrayType(
        Builder: LLVMDIBuilderRef,
        Scope: LLVMMetadataRef,
        Name: *const c_char,
        NameLen: usize,
        LineNo: c_uint,
        File: LLVMMetadataRef,
        Size: u64,
        AlignInBits: u32,
        Ty: LLVMMetadataRef,
        Subscripts: *mut LLVMMetadataRef,
        NumSubscripts: c_uint,
        DataLocation: LLVMMetadataRef,
        Associated: LLVMMetadataRef,
        Allocated: LLVMMetadataRef,
        Rank: LLVMMetadataRef,
        BitStride: LLVMMetadataRef,
    ) -> LLVMMetadataRef;

    /// Creates a label. llvm-sys widens the line.
    pub fn LLVMDIBuilderCreateLabel(
        Builder: LLVMDIBuilderRef,
        Context: LLVMMetadataRef,
        Name: *const c_char,
        NameLen: usize,
        File: LLVMMetadataRef,
        LineNo: c_uint,
        AlwaysPreserve: LLVMBool,
    ) -> LLVMMetadataRef;

    /// Appends a label record. llvm-sys drops the result.
    pub fn LLVMDIBuilderInsertLabelAtEnd(
        Builder: LLVMDIBuilderRef,
        LabelInfo: LLVMMetadataRef,
        Location: LLVMMetadataRef,
        InsertAtEnd: LLVMBasicBlockRef,
    ) -> LLVMDbgRecordRef;
}
