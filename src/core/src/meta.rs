//! Metadata.

use std::ffi::c_uint;
use std::fmt;
use std::marker::PhantomData;

use llvm_sys::core::*;
use llvm_sys::debuginfo::*;
use llvm_sys::prelude::*;

use crate::ctx::Context;
use crate::error::text;
use crate::func::Function;
use crate::global::Global;
use crate::inst::Instruction;
use crate::kind::{FlagBehavior, ValueKind};
use crate::module::Module;
use crate::val::Value;

mirror! {
    /// The kind of a metadata object.
    MetadataKind = LLVMMetadataKind {
        Str = LLVMMDStringMetadataKind,
        Constant = LLVMConstantAsMetadataMetadataKind,
        Local = LLVMLocalAsMetadataMetadataKind,
        Placeholder = LLVMDistinctMDOperandPlaceholderMetadataKind,
        Tuple = LLVMMDTupleMetadataKind,
        Location = LLVMDILocationMetadataKind,
        Expression = LLVMDIExpressionMetadataKind,
        GlobalVariableExpression = LLVMDIGlobalVariableExpressionMetadataKind,
        GenericNode = LLVMGenericDINodeMetadataKind,
        Subrange = LLVMDISubrangeMetadataKind,
        Enumerator = LLVMDIEnumeratorMetadataKind,
        BasicType = LLVMDIBasicTypeMetadataKind,
        DerivedType = LLVMDIDerivedTypeMetadataKind,
        CompositeType = LLVMDICompositeTypeMetadataKind,
        SubroutineType = LLVMDISubroutineTypeMetadataKind,
        File = LLVMDIFileMetadataKind,
        CompileUnit = LLVMDICompileUnitMetadataKind,
        Subprogram = LLVMDISubprogramMetadataKind,
        LexicalBlock = LLVMDILexicalBlockMetadataKind,
        LexicalBlockFile = LLVMDILexicalBlockFileMetadataKind,
        Namespace = LLVMDINamespaceMetadataKind,
        Module = LLVMDIModuleMetadataKind,
        TemplateTypeParam = LLVMDITemplateTypeParameterMetadataKind,
        TemplateValueParam = LLVMDITemplateValueParameterMetadataKind,
        GlobalVariable = LLVMDIGlobalVariableMetadataKind,
        LocalVariable = LLVMDILocalVariableMetadataKind,
        Label = LLVMDILabelMetadataKind,
        ObjCProperty = LLVMDIObjCPropertyMetadataKind,
        ImportedEntity = LLVMDIImportedEntityMetadataKind,
        Macro = LLVMDIMacroMetadataKind,
        MacroFile = LLVMDIMacroFileMetadataKind,
        CommonBlock = LLVMDICommonBlockMetadataKind,
        StringType = LLVMDIStringTypeMetadataKind,
        GenericSubrange = LLVMDIGenericSubrangeMetadataKind,
        ArgList = LLVMDIArgListMetadataKind,
        AssignId = LLVMDIAssignIDMetadataKind,
        SubrangeType = LLVMDISubrangeTypeMetadataKind,
        FixedPointType = LLVMDIFixedPointTypeMetadataKind,
    }
}

/// The identifier of `dbg` attachments, which is fixed in LLVM.
const DBG: u32 = 0;

/// A metadata string, node or wrapped value.
///
/// LLVM-C cannot tell which context owns metadata, so the handle also carries
/// the context. Metadata that refers to a value borrows what the value does.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Metadata<'c> {
    raw: LLVMMetadataRef,
    ctx: LLVMContextRef,
    life: PhantomData<&'c Context>,
}

impl<'c> Metadata<'c> {
    /// Wraps raw metadata.
    ///
    /// # Safety
    ///
    /// `raw` must be valid metadata of `ctx` that outlives the inferred
    /// lifetime.
    pub unsafe fn from_raw(raw: LLVMMetadataRef, ctx: LLVMContextRef) -> Self {
        debug_assert!(!raw.is_null());

        Self {
            raw,
            ctx,
            life: PhantomData,
        }
    }

    /// Wraps raw metadata that may be null.
    ///
    /// # Safety
    ///
    /// As for [`Metadata::from_raw`] if `raw` is not null.
    pub(crate) unsafe fn wrap(raw: LLVMMetadataRef, ctx: LLVMContextRef) -> Option<Self> {
        // SAFETY: guaranteed by the caller.
        (!raw.is_null()).then(|| unsafe { Self::from_raw(raw, ctx) })
    }

    /// Returns the raw metadata.
    pub fn as_raw(self) -> LLVMMetadataRef {
        self.raw
    }

    /// Returns the raw context.
    pub fn raw_ctx(self) -> LLVMContextRef {
        self.ctx
    }

    #[track_caller]
    #[doc(hidden)]
    pub fn expect_ctx(self, ctx: LLVMContextRef) {
        assert!(self.ctx == ctx, "the metadata belongs to another context");
    }

    /// Creates a string.
    pub fn str(ctx: &'c Context, text: &str) -> Self {
        // SAFETY: the pointer and length describe `text`, which LLVM copies.
        unsafe {
            Self::from_raw(
                LLVMMDStringInContext2(ctx.as_raw(), text.as_ptr().cast(), text.len()),
                ctx.as_raw(),
            )
        }
    }

    /// Creates a uniqued node. Absent operands are null.
    #[track_caller]
    pub fn node(ctx: &'c Context, ops: &[Option<Metadata<'c>>]) -> Self {
        let mut raws = Self::raws(ctx.as_raw(), ops);

        // SAFETY: the operands belong to the context and may be null.
        unsafe {
            Self::from_raw(
                LLVMMDNodeInContext2(ctx.as_raw(), raws.as_mut_ptr(), raws.len()),
                ctx.as_raw(),
            )
        }
    }

    #[track_caller]
    fn raws(ctx: LLVMContextRef, ops: &[Option<Metadata<'c>>]) -> Vec<LLVMMetadataRef> {
        ops.iter()
            .map(|op| {
                op.map_or(std::ptr::null_mut(), |md| {
                    md.expect_ctx(ctx);
                    assert!(
                        md.kind() != MetadataKind::Local,
                        "a node cannot refer to a local value"
                    );

                    md.raw
                })
            })
            .collect()
    }

    /// Returns the kind.
    pub fn kind(self) -> MetadataKind {
        // SAFETY: the metadata is valid.
        unsafe { LLVMGetMetadataKind(self.raw).into() }
    }

    /// Reports whether this is a node, and not a string or wrapped value.
    pub fn is_node(self) -> bool {
        !matches!(
            self.kind(),
            MetadataKind::Str
                | MetadataKind::Constant
                | MetadataKind::Local
                | MetadataKind::Placeholder
                | MetadataKind::ArgList
        )
    }

    #[track_caller]
    #[doc(hidden)]
    pub fn expect_node(self) {
        assert!(self.is_node(), "expected a node, got {:?}", self.kind());
    }

    /// Returns the metadata as a value, for calls that take metadata.
    pub fn value(self) -> Value<'c> {
        // SAFETY: the metadata belongs to the context.
        unsafe { Value::from_raw(LLVMMetadataAsValue(self.ctx, self.raw)) }
    }

    /// Returns the text of a string.
    pub fn as_str(self) -> Option<&'c str> {
        if self.kind() != MetadataKind::Str {
            return None;
        }

        let mut len = 0;

        // SAFETY: the text is owned by the uniqued string.
        unsafe {
            let ptr = LLVMGetMDString(self.value().as_raw(), &mut len);
            Some(text(ptr, len as usize))
        }
    }

    /// Returns the wrapped value.
    pub fn as_value(self) -> Option<Value<'c>> {
        if !matches!(self.kind(), MetadataKind::Constant | MetadataKind::Local) {
            return None;
        }

        let mut out = std::ptr::null_mut();

        // SAFETY: LLVM reports exactly one operand for a wrapped value.
        unsafe {
            LLVMGetMDNodeOperands(self.value().as_raw(), &mut out);
            Value::wrap(out)
        }
    }

    /// Returns the operands of a node, which are empty for other metadata.
    pub fn operands(self) -> Vec<Option<Metadata<'c>>> {
        if !self.is_node() {
            return Vec::new();
        }

        // SAFETY: the buffer has the length LLVM writes. Operands may be null.
        let raws = unsafe {
            let node = self.value().as_raw();
            let len = LLVMGetMDNodeNumOperands(node) as usize;
            let mut out: Vec<LLVMValueRef> = vec![std::ptr::null_mut(); len];
            LLVMGetMDNodeOperands(node, out.as_mut_ptr());

            out
        };

        // SAFETY: each operand is null or belongs to the same context.
        raws.into_iter()
            .map(|raw| unsafe { Value::wrap(raw) }.map(Value::md))
            .collect()
    }

    /// Replaces an operand of a node.
    ///
    /// # Safety
    ///
    /// If the new contents equal those of another uniqued node, LLVM merges
    /// them and deletes this one, so no handle to it may be used afterwards.
    /// Debug information nodes require an operand of the matching kind.
    #[track_caller]
    pub unsafe fn set_operand(self, idx: u32, op: Metadata<'c>) {
        self.expect_node();
        op.expect_ctx(self.ctx);

        // SAFETY: the node is valid and the index is checked.
        unsafe {
            let node = self.value().as_raw();
            assert!(
                idx < LLVMGetMDNodeNumOperands(node),
                "operand {idx} is out of range"
            );
            LLVMReplaceMDNodeOperandWith(node, idx, op.raw);
        }
    }
}

impl fmt::Display for Metadata<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.value(), f)
    }
}

impl fmt::Debug for Metadata<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}({self})", self.kind())
    }
}

/// A node that stands for one that does not exist yet.
///
/// It breaks cycles: other nodes refer to it, then [`TempMetadata::replace`] redirects
/// them to the final node. Dropping it clears the references instead.
pub struct TempMetadata<'c> {
    md: Metadata<'c>,
}

impl<'c> TempMetadata<'c> {
    /// Creates a temporary node.
    #[track_caller]
    pub fn new(ctx: &'c Context, ops: &[Option<Metadata<'c>>]) -> Self {
        let mut raws = Metadata::raws(ctx.as_raw(), ops);

        // SAFETY: the operands belong to the context and may be null.
        let md = unsafe {
            Metadata::from_raw(
                LLVMTemporaryMDNode(ctx.as_raw(), raws.as_mut_ptr(), raws.len()),
                ctx.as_raw(),
            )
        };

        Self { md }
    }

    /// Takes ownership of a temporary node.
    ///
    /// # Safety
    ///
    /// `md` must be a temporary node that nothing else disposes.
    pub unsafe fn from_meta(md: Metadata<'c>) -> Self {
        Self { md }
    }

    /// Returns the node, to use as an operand of others.
    ///
    /// # Safety
    ///
    /// The handle must not be used once the temporary node is replaced or
    /// dropped. The same holds for a node built from it if replacement makes it
    /// equal to another node, because LLVM then merges them.
    pub unsafe fn md(&self) -> Metadata<'c> {
        self.md
    }

    /// Redirects every reference to `new` and deletes the temporary node.
    #[track_caller]
    pub fn replace(self, new: Metadata<'c>) {
        new.expect_ctx(self.md.ctx);
        assert!(new != self.md, "a node cannot replace itself");

        // SAFETY: the node is temporary, and LLVM deletes it here.
        unsafe { LLVMMetadataReplaceAllUsesWith(self.md.raw, new.raw) };

        std::mem::forget(self);
    }
}

impl Drop for TempMetadata<'_> {
    fn drop(&mut self) {
        // SAFETY: the node is temporary and owned.
        unsafe { LLVMDisposeTemporaryMDNode(self.md.raw) }
    }
}

impl fmt::Debug for TempMetadata<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TempMetadata({:?})", self.md)
    }
}

impl<'m> Value<'m> {
    /// Returns the value as metadata, unwrapping metadata used as a value.
    #[track_caller]
    pub fn md(self) -> Metadata<'m> {
        assert!(self.as_block().is_none(), "a block is not metadata");

        // SAFETY: LLVM unwraps metadata and wraps other values.
        unsafe { Metadata::from_raw(LLVMValueAsMetadata(self.as_raw()), self.raw_ctx()) }
    }
}

/// The metadata attached to an instruction or global, by kind.
pub(crate) unsafe fn entries<'m>(
    ctx: LLVMContextRef,
    f: impl FnOnce(*mut usize) -> *mut LLVMValueMetadataEntry,
) -> Vec<(u32, Metadata<'m>)> {
    let mut len = 0;
    let raw = f(&mut len);

    // SAFETY: the array has `len` entries and is released after being read.
    unsafe {
        let out = (0..len as c_uint)
            .map(|i| {
                (
                    LLVMValueMetadataEntriesGetKind(raw, i),
                    Metadata::from_raw(LLVMValueMetadataEntriesGetMetadata(raw, i), ctx),
                )
            })
            .collect();
        LLVMDisposeValueMetadataEntries(raw);

        out
    }
}

impl<'m> Instruction<'m> {
    /// Reports whether any metadata is attached.
    pub fn has_meta(self) -> bool {
        // SAFETY: this is an instruction.
        unsafe { LLVMHasMetadata(self.as_raw()) != 0 }
    }

    /// Returns the node attached under a kind from [`Context::meta_kind`].
    pub fn meta_at(self, kind: u32) -> Option<Metadata<'m>> {
        // SAFETY: the result is null if there is no such attachment.
        unsafe { Value::wrap(LLVMGetMetadata(self.as_raw(), kind)).map(Value::md) }
    }

    /// Attaches a node under a kind, or removes the attachment.
    #[track_caller]
    pub fn set_meta(self, kind: u32, md: Option<Metadata<'m>>) {
        if let Some(md) = md {
            md.expect_ctx(self.raw_ctx());
            md.expect_node();
            assert!(
                kind != DBG || md.kind() == MetadataKind::Location,
                "`dbg` expects a debug location"
            );
        }

        let raw = md.map_or(std::ptr::null_mut(), |md| md.value().as_raw());

        // SAFETY: the metadata is null or a node of this context.
        unsafe { LLVMSetMetadata(self.as_raw(), kind, raw) }
    }

    /// Returns every attachment except the debug location.
    pub fn metas(self) -> Vec<(u32, Metadata<'m>)> {
        // SAFETY: this is an instruction.
        unsafe {
            entries(self.raw_ctx(), |len| {
                LLVMInstructionGetAllMetadataOtherThanDebugLoc(self.as_raw(), len)
            })
        }
    }

    /// Returns the debug location.
    pub fn debug_loc(self) -> Option<Metadata<'m>> {
        // SAFETY: the result is null if there is no location.
        unsafe { Metadata::wrap(LLVMInstructionGetDebugLoc(self.as_raw()), self.raw_ctx()) }
    }

    /// Sets or removes the debug location.
    #[track_caller]
    pub fn set_debug_loc(self, loc: Option<Metadata<'m>>) {
        let raw = loc.map_or(std::ptr::null_mut(), |md| {
            md.expect_ctx(self.raw_ctx());
            assert!(
                md.kind() == MetadataKind::Location,
                "expected a debug location"
            );

            md.raw
        });

        // SAFETY: the metadata is null or a location of this context.
        unsafe { LLVMInstructionSetDebugLoc(self.as_raw(), raw) }
    }
}

/// Metadata of functions and variables, with the kind that `dbg` expects.
macro_rules! global_meta {
    ($($name:ident => $dbg:ident;)*) => {
        $(
            impl<'m> $name<'m> {
                #[track_caller]
                fn expect_md(self, kind: u32, md: Metadata<'m>) {
                    md.expect_ctx(self.raw_ctx());
                    md.expect_node();
                    assert!(
                        kind != DBG || md.kind() == MetadataKind::$dbg,
                        concat!("`dbg` expects a ", stringify!($dbg))
                    );
                }

                /// Attaches a node under a kind, replacing previous ones.
                #[track_caller]
                pub fn set_meta(self, kind: u32, md: Metadata<'m>) {
                    self.expect_md(kind, md);

                    // SAFETY: the metadata is a node of this context.
                    unsafe { LLVMGlobalSetMetadata(self.as_raw(), kind, md.as_raw()) }
                }

                /// Attaches a node under a kind, keeping previous ones.
                #[track_caller]
                pub fn add_meta(self, kind: u32, md: Metadata<'m>) {
                    self.expect_md(kind, md);

                    // SAFETY: the metadata is a node of this context.
                    unsafe { LLVMGlobalAddMetadata(self.as_raw(), kind, md.as_raw()) }
                }

                /// Removes the nodes attached under a kind.
                pub fn erase_meta(self, kind: u32) {
                    // SAFETY: this is a global object.
                    unsafe { LLVMGlobalEraseMetadata(self.as_raw(), kind) }
                }

                /// Removes every attachment.
                pub fn clear_meta(self) {
                    // SAFETY: this is a global object.
                    unsafe { LLVMGlobalClearMetadata(self.as_raw()) }
                }

                /// Returns every attachment.
                pub fn metas(self) -> Vec<(u32, Metadata<'m>)> {
                    // SAFETY: this is a global object.
                    unsafe {
                        entries(self.raw_ctx(), |len| {
                            LLVMGlobalCopyAllMetadata(self.as_raw(), len)
                        })
                    }
                }
            }
        )*
    };
}

global_meta! {
    Function => Subprogram;
    Global => GlobalVariableExpression;
}

/// The source position of an instruction, function or variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source<'m> {
    /// The directory.
    pub dir: &'m str,
    /// The file name.
    pub file: &'m str,
    /// The line, or zero if unknown.
    pub line: u32,
    /// The column, or zero if unknown.
    pub col: u32,
}

impl<'m> Value<'m> {
    /// Returns the source position of an instruction, function or variable.
    pub fn source(self) -> Option<Source<'m>> {
        if !matches!(
            self.kind(),
            ValueKind::Instruction | ValueKind::Function | ValueKind::GlobalVariable
        ) {
            return None;
        }

        let (mut dlen, mut flen) = (0, 0);

        // SAFETY: the kind is checked, and the context owns the strings. The
        // name is null if there is no debug information.
        unsafe {
            let file = LLVMGetDebugLocFilename(self.as_raw(), &mut flen);

            if file.is_null() {
                return None;
            }

            let dir = LLVMGetDebugLocDirectory(self.as_raw(), &mut dlen);

            Some(Source {
                dir: text(dir, dlen as usize),
                file: text(file, flen as usize),
                line: LLVMGetDebugLocLine(self.as_raw()),
                col: LLVMGetDebugLocColumn(self.as_raw()),
            })
        }
    }
}

/// A named list of nodes in a module.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct NamedMetadata<'m> {
    raw: LLVMNamedMDNodeRef,
    module: LLVMModuleRef,
    life: PhantomData<Value<'m>>,
}

impl<'m> NamedMetadata<'m> {
    /// Returns the raw list.
    pub fn as_raw(self) -> LLVMNamedMDNodeRef {
        self.raw
    }

    /// Returns the name.
    pub fn name(self) -> &'m str {
        let mut len = 0;

        // SAFETY: the name is owned by the list and never changes.
        unsafe { text(LLVMGetNamedMetadataName(self.raw, &mut len), len) }
    }

    /// Returns the nodes.
    pub fn nodes(self) -> Vec<Metadata<'m>> {
        crate::error::with_cstr(self.name(), |p| {
            // SAFETY: the buffer has the length LLVM writes.
            let raws = unsafe {
                let len = LLVMGetNamedMetadataNumOperands(self.module, p) as usize;
                let mut out: Vec<LLVMValueRef> = vec![std::ptr::null_mut(); len];
                LLVMGetNamedMetadataOperands(self.module, p, out.as_mut_ptr());

                out
            };

            // SAFETY: the operands are nodes of the module's context.
            raws.into_iter()
                .filter_map(|raw| unsafe { Value::wrap(raw) }.map(Value::md))
                .collect()
        })
    }

    /// Appends a node.
    #[track_caller]
    pub fn push(self, md: Metadata<'m>) {
        // SAFETY: the module is valid.
        md.expect_ctx(unsafe { LLVMGetModuleContext(self.module) });
        md.expect_node();

        // SAFETY: the metadata is a node of the module's context.
        crate::error::with_cstr(self.name(), |p| unsafe {
            LLVMAddNamedMetadataOperand(self.module, p, md.value().as_raw())
        })
    }
}

impl fmt::Debug for NamedMetadata<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple(self.name()).field(&self.nodes()).finish()
    }
}

/// Iterates over the named metadata of a module.
#[derive(Clone)]
pub struct NamedMetadataIter<'m> {
    ends: Option<(LLVMNamedMDNodeRef, LLVMNamedMDNodeRef)>,
    module: LLVMModuleRef,
    life: PhantomData<Value<'m>>,
}

impl<'m> NamedMetadataIter<'m> {
    fn item(&self, raw: LLVMNamedMDNodeRef) -> NamedMetadata<'m> {
        NamedMetadata {
            raw,
            module: self.module,
            life: PhantomData,
        }
    }
}

impl<'m> Iterator for NamedMetadataIter<'m> {
    type Item = NamedMetadata<'m>;

    fn next(&mut self) -> Option<NamedMetadata<'m>> {
        let (first, last) = self.ends?;

        // SAFETY: `first` has a successor unless it is the last one.
        self.ends = (first != last).then(|| (unsafe { LLVMGetNextNamedMetadata(first) }, last));

        Some(self.item(first))
    }
}

impl DoubleEndedIterator for NamedMetadataIter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        let (first, last) = self.ends?;

        // SAFETY: `last` has a predecessor unless it is the first one.
        self.ends = (first != last).then(|| (first, unsafe { LLVMGetPreviousNamedMetadata(last) }));

        Some(self.item(last))
    }
}

/// A flag that records how a module must be compiled or linked.
#[derive(Clone, Debug)]
pub struct Flag<'m> {
    /// How linking merges the flag.
    pub behavior: FlagBehavior,
    /// The name.
    pub key: String,
    /// The value.
    pub md: Metadata<'m>,
}

/// Module-level metadata.
impl<'c> Module<'c> {
    /// Looks up named metadata.
    pub fn named_meta(&self, name: &str) -> Option<NamedMetadata<'_>> {
        // SAFETY: the pointer and length describe `name`.
        let raw = unsafe { LLVMGetNamedMetadata(self.as_raw(), name.as_ptr().cast(), name.len()) };

        (!raw.is_null()).then_some(NamedMetadata {
            raw,
            module: self.as_raw(),
            life: PhantomData,
        })
    }

    /// Returns named metadata, creating it if needed.
    ///
    /// # Panics
    ///
    /// Panics if the name contains a NUL, which LLVM-C cannot look up later.
    #[track_caller]
    pub fn ensure_named_meta(&self, name: &str) -> NamedMetadata<'_> {
        assert!(!name.contains('\0'), "the name contains a NUL");

        // SAFETY: the pointer and length describe `name`.
        let raw = unsafe {
            LLVMGetOrInsertNamedMetadata(self.as_raw(), name.as_ptr().cast(), name.len())
        };

        NamedMetadata {
            raw,
            module: self.as_raw(),
            life: PhantomData,
        }
    }

    /// Iterates over the named metadata.
    pub fn named_metas(&self) -> NamedMetadataIter<'_> {
        // SAFETY: both ends are null if there is none.
        let (first, last) = unsafe {
            (
                LLVMGetFirstNamedMetadata(self.as_raw()),
                LLVMGetLastNamedMetadata(self.as_raw()),
            )
        };

        NamedMetadataIter {
            ends: (!first.is_null()).then_some((first, last)),
            module: self.as_raw(),
            life: PhantomData,
        }
    }

    /// Returns the module flags.
    pub fn flags(&self) -> Vec<Flag<'_>> {
        let mut len = 0;

        // SAFETY: the array has `len` entries, and it is released after its
        // keys are copied.
        unsafe {
            let raw = LLVMCopyModuleFlagsMetadata(self.as_raw(), &mut len);
            let out = (0..len as c_uint)
                .map(|i| {
                    let mut klen = 0;
                    let key = LLVMModuleFlagEntriesGetKey(raw, i, &mut klen);

                    Flag {
                        behavior: LLVMModuleFlagEntriesGetFlagBehavior(raw, i).into(),
                        key: text(key, klen).to_owned(),
                        md: Metadata::from_raw(
                            LLVMModuleFlagEntriesGetMetadata(raw, i),
                            self.raw_ctx(),
                        ),
                    }
                })
                .collect();
            LLVMDisposeModuleFlagsMetadata(raw);

            out
        }
    }

    /// Returns the value of a module flag.
    pub fn flag(&self, key: &str) -> Option<Metadata<'_>> {
        // SAFETY: the result is null if there is no such flag.
        unsafe {
            Metadata::wrap(
                LLVMGetModuleFlag(self.as_raw(), key.as_ptr().cast(), key.len()),
                self.raw_ctx(),
            )
        }
    }

    /// Adds a module flag.
    #[track_caller]
    pub fn add_flag(&self, behavior: FlagBehavior, key: &str, md: Metadata<'c>) {
        md.expect_ctx(self.raw_ctx());

        // SAFETY: the metadata belongs to the module's context.
        unsafe {
            LLVMAddModuleFlag(
                self.as_raw(),
                behavior.into(),
                key.as_ptr().cast(),
                key.len(),
                md.raw,
            )
        }
    }
}
