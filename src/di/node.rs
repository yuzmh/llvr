//! Properties of debug information nodes.

use std::ffi::c_char;

use llvm_sys::debuginfo::*;
use llvm_sys::prelude::*;

use super::DiFlags;
use crate::err::text;
use crate::fix::LLVMDISubprogramReplaceType;
use crate::md::{Md, MdKind};

/// Reports whether a node is a type.
pub fn is_type(md: Md<'_>) -> bool {
    matches!(
        md.kind(),
        MdKind::BasicType
            | MdKind::DerivedType
            | MdKind::CompositeType
            | MdKind::SubroutineType
            | MdKind::StringType
            | MdKind::SubrangeType
            | MdKind::FixedPointType
    )
}

/// Reports whether a node is a scope, which includes types.
pub fn is_scope(md: Md<'_>) -> bool {
    is_type(md)
        || matches!(
            md.kind(),
            MdKind::File
                | MdKind::CompileUnit
                | MdKind::Subprogram
                | MdKind::LexicalBlock
                | MdKind::LexicalBlockFile
                | MdKind::Namespace
                | MdKind::Module
                | MdKind::CommonBlock
        )
}

/// Reports whether a node is a scope that leads to a subprogram.
pub fn is_local(mut md: Md<'_>) -> bool {
    loop {
        match md.kind() {
            MdKind::Subprogram => return true,
            // The operands are the file and the enclosing scope.
            MdKind::LexicalBlock | MdKind::LexicalBlockFile => {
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
pub fn is_variable(md: Md<'_>) -> bool {
    matches!(md.kind(), MdKind::LocalVariable | MdKind::GlobalVariable)
}

/// Reports whether a node is an entity with a DWARF tag.
pub fn is_di(md: Md<'_>) -> bool {
    is_scope(md)
        || is_variable(md)
        || matches!(
            md.kind(),
            MdKind::GenericNode
                | MdKind::Subrange
                | MdKind::GenericSubrange
                | MdKind::Enumerator
                | MdKind::TemplateTypeParam
                | MdKind::TemplateValueParam
                | MdKind::Label
                | MdKind::ObjCProperty
                | MdKind::ImportedEntity
        )
}

/// Properties of debug information nodes, absent for other kinds.
impl<'c> Md<'c> {
    fn child(self, raw: LLVMMetadataRef) -> Option<Self> {
        // SAFETY: the operand is null or belongs to the same context.
        unsafe { Self::wrap(raw, self.raw_ctx()) }
    }

    /// The DWARF tag of an entity.
    pub fn tag(self) -> Option<u16> {
        // SAFETY: the kind is checked.
        is_di(self).then(|| unsafe { LLVMGetDINodeTag(self.as_raw()) })
    }

    /// The line of a location, type, variable or subprogram.
    pub fn line(self) -> Option<u32> {
        let raw = self.as_raw();

        // SAFETY: each function matches the kind.
        unsafe {
            match self.kind() {
                MdKind::Location => Some(LLVMDILocationGetLine(raw)),
                MdKind::Subprogram => Some(LLVMDISubprogramGetLine(raw)),
                _ if is_type(self) => Some(LLVMDITypeGetLine(raw)),
                _ if is_variable(self) => Some(LLVMDIVariableGetLine(raw)),
                _ => None,
            }
        }
    }

    /// The column of a location.
    pub fn col(self) -> Option<u32> {
        // SAFETY: the kind is checked.
        (self.kind() == MdKind::Location).then(|| unsafe { LLVMDILocationGetColumn(self.as_raw()) })
    }

    /// The scope of a location or variable.
    pub fn scope(self) -> Option<Self> {
        // SAFETY: each function matches the kind.
        let raw = unsafe {
            match self.kind() {
                MdKind::Location => LLVMDILocationGetScope(self.as_raw()),
                _ if is_variable(self) => LLVMDIVariableGetScope(self.as_raw()),
                _ => return None,
            }
        };

        self.child(raw)
    }

    /// The location of the call that an inlined location belongs to.
    pub fn inlined_at(self) -> Option<Self> {
        if self.kind() != MdKind::Location {
            return None;
        }

        // SAFETY: the kind is checked.
        self.child(unsafe { LLVMDILocationGetInlinedAt(self.as_raw()) })
    }

    /// The file of a scope or variable. A file is its own.
    pub fn file(self) -> Option<Self> {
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

        self.child(raw)
    }

    fn file_text(
        self,
        f: unsafe extern "C" fn(LLVMMetadataRef, *mut u32) -> *const c_char,
    ) -> Option<&'c str> {
        if self.kind() != MdKind::File {
            return None;
        }

        let mut len = 0;

        // SAFETY: the kind is checked, and the context owns the text.
        Some(unsafe { text(f(self.as_raw(), &mut len), len as usize) })
    }

    /// The name of a file.
    pub fn file_name(self) -> Option<&'c str> {
        self.file_text(LLVMDIFileGetFilename)
    }

    /// The directory of a file.
    pub fn dir(self) -> Option<&'c str> {
        self.file_text(LLVMDIFileGetDirectory)
    }

    /// The embedded text of a file, which is empty if there is none.
    pub fn source(self) -> Option<&'c str> {
        self.file_text(LLVMDIFileGetSource)
    }

    /// The name of a type.
    pub fn type_name(self) -> Option<&'c str> {
        let mut len = 0;

        // SAFETY: the kind is checked, and the context owns the text.
        is_type(self).then(|| unsafe { text(LLVMDITypeGetName(self.as_raw(), &mut len), len) })
    }

    /// The size of a type in bits.
    pub fn size_bits(self) -> Option<u64> {
        // SAFETY: the kind is checked.
        is_type(self).then(|| unsafe { LLVMDITypeGetSizeInBits(self.as_raw()) })
    }

    /// The offset of a member in bits.
    pub fn offset_bits(self) -> Option<u64> {
        // SAFETY: the kind is checked.
        is_type(self).then(|| unsafe { LLVMDITypeGetOffsetInBits(self.as_raw()) })
    }

    /// The alignment of a type in bits.
    pub fn align_bits(self) -> Option<u32> {
        // SAFETY: the kind is checked.
        is_type(self).then(|| unsafe { LLVMDITypeGetAlignInBits(self.as_raw()) })
    }

    /// The properties of a type.
    pub fn di_flags(self) -> Option<DiFlags> {
        // SAFETY: the kind is checked.
        is_type(self).then(|| DiFlags(unsafe { LLVMDITypeGetFlags(self.as_raw()) } as u32))
    }

    /// The variable and expression of a global variable expression.
    pub fn global_var(self) -> Option<(Self, Self)> {
        if self.kind() != MdKind::GlobalVariableExpression {
            return None;
        }

        // SAFETY: the kind is checked.
        unsafe {
            Some((
                self.child(LLVMDIGlobalVariableExpressionGetVariable(self.as_raw()))?,
                self.child(LLVMDIGlobalVariableExpressionGetExpression(self.as_raw()))?,
            ))
        }
    }

    /// Replaces the type of a subprogram.
    ///
    /// # Safety
    ///
    /// If a declaration becomes equal to another one, LLVM may merge them and
    /// delete this one, so no handle to it may be used afterwards.
    #[track_caller]
    pub unsafe fn replace_type(self, ty: Md<'c>) {
        ty.expect_ctx(self.raw_ctx());
        assert!(
            self.kind() == MdKind::Subprogram && ty.kind() == MdKind::SubroutineType,
            "expected a subprogram and its type"
        );

        // SAFETY: the kinds are checked.
        unsafe { LLVMDISubprogramReplaceType(self.as_raw(), ty.as_raw()) }
    }
}
