//! Properties of debug information nodes.

use std::ffi::c_char;

use llvm_sys::debuginfo::*;
use llvm_sys::prelude::*;
use llvr_core::raw::text;
use llvr_core::{Metadata, MetadataKind};

use crate::DiFlags;
use crate::fix::LLVMDISubprogramReplaceType;

/// Reports whether a node is a type.
pub fn is_type(md: Metadata<'_>) -> bool {
    matches!(
        md.kind(),
        MetadataKind::BasicType
            | MetadataKind::DerivedType
            | MetadataKind::CompositeType
            | MetadataKind::SubroutineType
            | MetadataKind::StringType
            | MetadataKind::SubrangeType
            | MetadataKind::FixedPointType
    )
}

/// Reports whether a node is a scope, which includes types.
pub fn is_scope(md: Metadata<'_>) -> bool {
    is_type(md)
        || matches!(
            md.kind(),
            MetadataKind::File
                | MetadataKind::CompileUnit
                | MetadataKind::Subprogram
                | MetadataKind::LexicalBlock
                | MetadataKind::LexicalBlockFile
                | MetadataKind::Namespace
                | MetadataKind::Module
                | MetadataKind::CommonBlock
        )
}

/// Reports whether a node is a scope that leads to a subprogram.
pub fn is_local(mut md: Metadata<'_>) -> bool {
    loop {
        match md.kind() {
            MetadataKind::Subprogram => return true,
            // The operands are the file and the enclosing scope.
            MetadataKind::LexicalBlock | MetadataKind::LexicalBlockFile => {
                match md.operands().get(1).copied().flatten() {
                    Some(scope) => md = scope,
                    None => return false,
                }
            }
            _ => return false,
        }
    }
}

/// Reports whether a node is a variable.
pub fn is_variable(md: Metadata<'_>) -> bool {
    matches!(
        md.kind(),
        MetadataKind::LocalVariable | MetadataKind::GlobalVariable
    )
}

/// Reports whether a node is an entity with a DWARF tag.
pub fn is_di(md: Metadata<'_>) -> bool {
    is_scope(md)
        || is_variable(md)
        || matches!(
            md.kind(),
            MetadataKind::GenericNode
                | MetadataKind::Subrange
                | MetadataKind::GenericSubrange
                | MetadataKind::Enumerator
                | MetadataKind::TemplateTypeParam
                | MetadataKind::TemplateValueParam
                | MetadataKind::Label
                | MetadataKind::ObjCProperty
                | MetadataKind::ImportedEntity
        )
}

/// Properties of debug information nodes, absent for other kinds.
pub trait DebugNode<'c>: Copy {
    /// The DWARF tag of an entity.
    fn tag(self) -> Option<u16>;

    /// The line of a location, type, variable or subprogram.
    fn line(self) -> Option<u32>;

    /// The column of a location.
    fn col(self) -> Option<u32>;

    /// The scope of a location or variable.
    fn scope(self) -> Option<Self>;

    /// The location of the call that an inlined location belongs to.
    fn inlined_at(self) -> Option<Self>;

    /// The file of a scope or variable. A file is its own.
    fn file(self) -> Option<Self>;

    /// The name of a file.
    fn file_name(self) -> Option<&'c str>;

    /// The directory of a file.
    fn dir(self) -> Option<&'c str>;

    /// The embedded text of a file, which is empty if there is none.
    fn source(self) -> Option<&'c str>;

    /// The name of a type.
    fn type_name(self) -> Option<&'c str>;

    /// The size of a type in bits.
    fn size_bits(self) -> Option<u64>;

    /// The offset of a member in bits.
    fn offset_bits(self) -> Option<u64>;

    /// The alignment of a type in bits.
    fn align_bits(self) -> Option<u32>;

    /// The properties of a type.
    fn di_flags(self) -> Option<DiFlags>;

    /// The variable and expression of a global variable expression.
    fn global_var(self) -> Option<(Self, Self)>;

    /// Replaces the type of a subprogram.
    ///
    /// # Safety
    ///
    /// If a declaration becomes equal to another one, LLVM may merge them and
    /// delete this one, so no handle to it may be used afterwards.
    #[track_caller]
    unsafe fn replace_type(self, ty: Metadata<'c>);
}

/// Wraps an operand of a node.
fn child<'c>(md: Metadata<'c>, raw: LLVMMetadataRef) -> Option<Metadata<'c>> {
    // SAFETY: the operand is null or belongs to the same context.
    (!raw.is_null()).then(|| unsafe { Metadata::from_raw(raw, md.raw_ctx()) })
}

/// Reads a property of a file.
fn file_text<'c>(
    md: Metadata<'c>,
    f: unsafe extern "C" fn(LLVMMetadataRef, *mut u32) -> *const c_char,
) -> Option<&'c str> {
    if md.kind() != MetadataKind::File {
        return None;
    }

    let mut len = 0;

    // SAFETY: the kind is checked, and the context owns the text.
    Some(unsafe { text(f(md.as_raw(), &mut len), len as usize) })
}

impl<'c> DebugNode<'c> for Metadata<'c> {
    fn tag(self) -> Option<u16> {
        // SAFETY: the kind is checked.
        is_di(self).then(|| unsafe { LLVMGetDINodeTag(self.as_raw()) })
    }

    fn line(self) -> Option<u32> {
        let raw = self.as_raw();

        // SAFETY: each function matches the kind.
        unsafe {
            match self.kind() {
                MetadataKind::Location => Some(LLVMDILocationGetLine(raw)),
                MetadataKind::Subprogram => Some(LLVMDISubprogramGetLine(raw)),
                _ if is_type(self) => Some(LLVMDITypeGetLine(raw)),
                _ if is_variable(self) => Some(LLVMDIVariableGetLine(raw)),
                _ => None,
            }
        }
    }

    fn col(self) -> Option<u32> {
        // SAFETY: the kind is checked.
        (self.kind() == MetadataKind::Location)
            .then(|| unsafe { LLVMDILocationGetColumn(self.as_raw()) })
    }

    fn scope(self) -> Option<Self> {
        // SAFETY: each function matches the kind.
        let raw = unsafe {
            match self.kind() {
                MetadataKind::Location => LLVMDILocationGetScope(self.as_raw()),
                _ if is_variable(self) => LLVMDIVariableGetScope(self.as_raw()),
                _ => return None,
            }
        };

        child(self, raw)
    }

    fn inlined_at(self) -> Option<Self> {
        if self.kind() != MetadataKind::Location {
            return None;
        }

        // SAFETY: the kind is checked.
        child(self, unsafe { LLVMDILocationGetInlinedAt(self.as_raw()) })
    }

    fn file(self) -> Option<Self> {
        // SAFETY: each function matches the kind.
        let raw = unsafe {
            if is_scope(self) {
                LLVMDIScopeGetFile(self.as_raw())
            } else if is_variable(self) {
                LLVMDIVariableGetFile(self.as_raw())
            } else {
                return None;
            }
        };

        child(self, raw)
    }

    fn file_name(self) -> Option<&'c str> {
        file_text(self, LLVMDIFileGetFilename)
    }

    fn dir(self) -> Option<&'c str> {
        file_text(self, LLVMDIFileGetDirectory)
    }

    fn source(self) -> Option<&'c str> {
        file_text(self, LLVMDIFileGetSource)
    }

    fn type_name(self) -> Option<&'c str> {
        let mut len = 0;

        // SAFETY: the kind is checked, and the context owns the text.
        is_type(self).then(|| unsafe { text(LLVMDITypeGetName(self.as_raw(), &mut len), len) })
    }

    fn size_bits(self) -> Option<u64> {
        // SAFETY: the kind is checked.
        is_type(self).then(|| unsafe { LLVMDITypeGetSizeInBits(self.as_raw()) })
    }

    fn offset_bits(self) -> Option<u64> {
        // SAFETY: the kind is checked.
        is_type(self).then(|| unsafe { LLVMDITypeGetOffsetInBits(self.as_raw()) })
    }

    fn align_bits(self) -> Option<u32> {
        // SAFETY: the kind is checked.
        is_type(self).then(|| unsafe { LLVMDITypeGetAlignInBits(self.as_raw()) })
    }

    fn di_flags(self) -> Option<DiFlags> {
        // SAFETY: the kind is checked.
        is_type(self).then(|| DiFlags(unsafe { LLVMDITypeGetFlags(self.as_raw()) } as u32))
    }

    fn global_var(self) -> Option<(Self, Self)> {
        if self.kind() != MetadataKind::GlobalVariableExpression {
            return None;
        }

        // SAFETY: the kind is checked.
        unsafe {
            Some((
                child(
                    self,
                    LLVMDIGlobalVariableExpressionGetVariable(self.as_raw()),
                )?,
                child(
                    self,
                    LLVMDIGlobalVariableExpressionGetExpression(self.as_raw()),
                )?,
            ))
        }
    }

    #[track_caller]
    unsafe fn replace_type(self, ty: Metadata<'c>) {
        ty.expect_ctx(self.raw_ctx());
        assert!(
            self.kind() == MetadataKind::Subprogram && ty.kind() == MetadataKind::SubroutineType,
            "expected a subprogram and its type"
        );

        // SAFETY: the kinds are checked.
        unsafe { LLVMDISubprogramReplaceType(self.as_raw(), ty.as_raw()) }
    }
}
