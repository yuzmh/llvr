//! The builder of debug information.

use std::ffi::c_uint;
use std::fmt;
use std::marker::PhantomData;

use llvm_sys::debuginfo::*;
use llvm_sys::prelude::*;
use llvr_core::{Metadata, MetadataKind, Module, Value};

use crate::node;
use crate::{Checksum, Decl, MacroKind, Subprogram, Unit};

mod record;
mod types;

pub use record::{GlobalVar, Place, location};
pub use types::TypeOpts;

/// Creates debug information for a module.
///
/// [`DiBuilder::finalize`] completes the information; without it, some of it is
/// lost. Every method checks the kinds of its nodes, which release builds of
/// LLVM do not, and panics on a mismatch.
pub struct DiBuilder<'m> {
    raw: LLVMDIBuilderRef,
    module: LLVMModuleRef,
    ctx: LLVMContextRef,
    life: PhantomData<Value<'m>>,
}

/// A file whose macros are still being added.
///
/// It borrows the builder, because [`DiBuilder::finalize`] replaces it.
#[derive(Clone, Copy, Debug)]
pub struct MacroFile<'b> {
    raw: LLVMMetadataRef,
    builder: LLVMDIBuilderRef,
    life: PhantomData<&'b ()>,
}

impl<'m> DiBuilder<'m> {
    /// Creates a builder for a module.
    pub fn new(module: &'m Module<'_>) -> Self {
        // SAFETY: the module outlives the builder, and the result is owned.
        Self::wrap(module, unsafe { LLVMCreateDIBuilder(module.as_raw()) })
    }

    /// Creates a builder that expects every node to be complete when created.
    pub fn strict(module: &'m Module<'_>) -> Self {
        // SAFETY: as for `new`.
        Self::wrap(module, unsafe {
            LLVMCreateDIBuilderDisallowUnresolved(module.as_raw())
        })
    }

    fn wrap(module: &'m Module<'_>, raw: LLVMDIBuilderRef) -> Self {
        Self {
            raw,
            module: module.as_raw(),
            ctx: module.raw_ctx(),
            life: PhantomData,
        }
    }

    /// Returns the raw builder.
    pub fn as_raw(&self) -> LLVMDIBuilderRef {
        self.raw
    }

    /// Completes the debug information.
    pub fn finalize(self) {
        // SAFETY: the builder is valid, and nothing borrows its temporary nodes.
        unsafe { LLVMDIBuilderFinalize(self.raw) }
    }

    /// Completes the debug information of one subprogram.
    #[track_caller]
    pub fn finalize_subprogram(&self, sp: Metadata<'m>) {
        self.expect(sp, MetadataKind::Subprogram);

        // SAFETY: the node is a subprogram of this context.
        unsafe { LLVMDIBuilderFinalizeSubprogram(self.raw, sp.as_raw()) }
    }

    #[track_caller]
    fn expect(&self, md: Metadata<'m>, kind: MetadataKind) -> LLVMMetadataRef {
        md.expect_ctx(self.ctx);
        assert!(md.kind() == kind, "expected {kind:?}, got {:?}", md.kind());

        md.as_raw()
    }

    #[track_caller]
    fn file_of(&self, file: Option<Metadata<'m>>) -> LLVMMetadataRef {
        file.map_or(std::ptr::null_mut(), |md| {
            self.expect(md, MetadataKind::File)
        })
    }

    #[track_caller]
    fn scope_of(&self, scope: Option<Metadata<'m>>) -> LLVMMetadataRef {
        scope.map_or(std::ptr::null_mut(), |md| {
            md.expect_ctx(self.ctx);
            assert!(node::is_scope(md), "expected a scope, got {:?}", md.kind());

            md.as_raw()
        })
    }

    #[track_caller]
    fn local_scope(&self, scope: Option<Metadata<'m>>) -> LLVMMetadataRef {
        let md = scope.expect("the entity needs a scope");
        md.expect_ctx(self.ctx);
        assert!(node::is_local(md), "expected a scope in a subprogram");

        md.as_raw()
    }

    #[track_caller]
    fn node_of(&self, md: Option<Metadata<'m>>) -> LLVMMetadataRef {
        md.map_or(std::ptr::null_mut(), |md| {
            md.expect_ctx(self.ctx);
            md.expect_node();

            md.as_raw()
        })
    }

    #[track_caller]
    fn raws(&self, nodes: &[Metadata<'m>]) -> Vec<LLVMMetadataRef> {
        nodes.iter().map(|md| self.node_of(Some(*md))).collect()
    }

    fn out(&self, raw: LLVMMetadataRef) -> Metadata<'m> {
        // SAFETY: LLVM returns a node of this context.
        unsafe { Metadata::from_raw(raw, self.ctx) }
    }

    /// Creates the compile unit. A builder makes only one.
    #[track_caller]
    pub fn unit(&self, unit: Unit<'_, 'm>) -> Metadata<'m> {
        let file = self.expect(unit.file, MetadataKind::File);

        // SAFETY: the file belongs to this context, and LLVM copies the strings.
        self.out(unsafe {
            LLVMDIBuilderCreateCompileUnit(
                self.raw,
                unit.lang.into(),
                file,
                unit.producer.as_ptr().cast(),
                unit.producer.len(),
                unit.optimized.into(),
                unit.flags.as_ptr().cast(),
                unit.flags.len(),
                unit.runtime,
                unit.split_name.as_ptr().cast(),
                unit.split_name.len(),
                unit.emission.into(),
                unit.dwo_id,
                unit.split_inlining.into(),
                unit.profiling.into(),
                unit.sysroot.as_ptr().cast(),
                unit.sysroot.len(),
                unit.sdk.as_ptr().cast(),
                unit.sdk.len(),
            )
        })
    }

    /// Describes a source file.
    pub fn file(&self, name: &str, dir: &str) -> Metadata<'m> {
        // SAFETY: LLVM copies the strings.
        self.out(unsafe {
            LLVMDIBuilderCreateFile(
                self.raw,
                name.as_ptr().cast(),
                name.len(),
                dir.as_ptr().cast(),
                dir.len(),
            )
        })
    }

    /// Describes a source file with its checksum in hexadecimal and its text.
    pub fn file_with_checksum(
        &self,
        name: &str,
        dir: &str,
        checksum: (Checksum, &str),
        source: &str,
    ) -> Metadata<'m> {
        // SAFETY: LLVM copies the strings.
        self.out(unsafe {
            LLVMDIBuilderCreateFileWithChecksum(
                self.raw,
                name.as_ptr().cast(),
                name.len(),
                dir.as_ptr().cast(),
                dir.len(),
                checksum.0.into(),
                checksum.1.as_ptr().cast(),
                checksum.1.len(),
                source.as_ptr().cast(),
                source.len(),
            )
        })
    }

    /// Describes a source module, such as a Clang module.
    #[track_caller]
    pub fn module(
        &self,
        scope: Option<Metadata<'m>>,
        name: &str,
        macros: &str,
        include: &str,
        api_notes: &str,
    ) -> Metadata<'m> {
        // SAFETY: the scope belongs to this context, and LLVM copies the strings.
        self.out(unsafe {
            LLVMDIBuilderCreateModule(
                self.raw,
                self.scope_of(scope),
                name.as_ptr().cast(),
                name.len(),
                macros.as_ptr().cast(),
                macros.len(),
                include.as_ptr().cast(),
                include.len(),
                api_notes.as_ptr().cast(),
                api_notes.len(),
            )
        })
    }

    /// Describes a namespace, whose symbols may be visible in its parent.
    #[track_caller]
    pub fn namespace(&self, scope: Option<Metadata<'m>>, name: &str, export: bool) -> Metadata<'m> {
        // SAFETY: the scope belongs to this context, and LLVM copies the name.
        self.out(unsafe {
            LLVMDIBuilderCreateNameSpace(
                self.raw,
                self.scope_of(scope),
                name.as_ptr().cast(),
                name.len(),
                export.into(),
            )
        })
    }

    /// Describes a function of a [`DiBuilder::subroutine_type`].
    ///
    /// [`set_subprogram`](crate::set_subprogram) attaches it to its code.
    #[track_caller]
    pub fn subprogram(
        &self,
        decl: Decl<'_, 'm>,
        ty: Metadata<'m>,
        opts: Subprogram<'_>,
    ) -> Metadata<'m> {
        // SAFETY: the kinds of the nodes are checked, and LLVM copies the names.
        self.out(unsafe {
            LLVMDIBuilderCreateFunction(
                self.raw,
                self.scope_of(decl.scope),
                decl.name.as_ptr().cast(),
                decl.name.len(),
                opts.linkage_name.as_ptr().cast(),
                opts.linkage_name.len(),
                self.file_of(decl.file),
                decl.line,
                self.expect(ty, MetadataKind::SubroutineType),
                opts.local.into(),
                opts.definition.into(),
                opts.scope_line,
                opts.flags.0 as LLVMDIFlags,
                opts.optimized.into(),
            )
        })
    }

    /// Describes a block with its own variables in a subprogram.
    #[track_caller]
    pub fn lexical_block(
        &self,
        scope: Metadata<'m>,
        file: Option<Metadata<'m>>,
        line: u32,
        col: u32,
    ) -> Metadata<'m> {
        // SAFETY: the kinds of the nodes are checked.
        self.out(unsafe {
            LLVMDIBuilderCreateLexicalBlock(
                self.raw,
                self.local_scope(Some(scope)),
                self.file_of(file),
                line,
                col,
            )
        })
    }

    /// Describes a part of a scope that comes from another file.
    #[track_caller]
    pub fn lexical_block_file(
        &self,
        scope: Metadata<'m>,
        file: Option<Metadata<'m>>,
        discriminator: u32,
    ) -> Metadata<'m> {
        // SAFETY: the kinds of the nodes are checked.
        self.out(unsafe {
            LLVMDIBuilderCreateLexicalBlockFile(
                self.raw,
                self.local_scope(Some(scope)),
                self.file_of(file),
                discriminator,
            )
        })
    }

    /// Describes the import of a namespace, module, alias or other entity.
    ///
    /// Only imports of single entities have a name. `elems` renames parts of an
    /// imported module or alias.
    #[track_caller]
    pub fn import(
        &self,
        decl: Decl<'_, 'm>,
        entity: Metadata<'m>,
        elems: &[Metadata<'m>],
    ) -> Metadata<'m> {
        let (scope, file) = (self.scope_of(decl.scope), self.file_of(decl.file));
        let mut elems = self.raws(elems);
        let (ptr, len) = (elems.as_mut_ptr(), elems.len() as c_uint);
        entity.expect_ctx(self.ctx);
        assert!(node::is_di(entity), "cannot import {:?}", entity.kind());

        let (raw, entity, line) = (self.raw, entity.as_raw(), decl.line);

        // SAFETY: the kinds of the nodes are checked.
        self.out(unsafe {
            match self.out(entity).kind() {
                MetadataKind::Namespace if decl.name.is_empty() && len == 0 => {
                    LLVMDIBuilderCreateImportedModuleFromNamespace(raw, scope, entity, file, line)
                }
                MetadataKind::Module if decl.name.is_empty() => {
                    LLVMDIBuilderCreateImportedModuleFromModule(
                        raw, scope, entity, file, line, ptr, len,
                    )
                }
                MetadataKind::ImportedEntity if decl.name.is_empty() => {
                    LLVMDIBuilderCreateImportedModuleFromAlias(
                        raw, scope, entity, file, line, ptr, len,
                    )
                }
                _ => LLVMDIBuilderCreateImportedDeclaration(
                    raw,
                    scope,
                    entity,
                    file,
                    line,
                    decl.name.as_ptr().cast(),
                    decl.name.len(),
                    ptr,
                    len,
                ),
            }
        })
    }

    #[track_caller]
    fn macro_parent(&self, parent: Option<MacroFile<'_>>) -> LLVMMetadataRef {
        parent.map_or(std::ptr::null_mut(), |file| {
            assert!(file.builder == self.raw, "the file is from another builder");

            file.raw
        })
    }

    /// Describes the definition or removal of a macro.
    #[track_caller]
    pub fn macro_def(
        &self,
        parent: Option<MacroFile<'_>>,
        line: u32,
        kind: MacroKind,
        name: &str,
        value: &str,
    ) -> Metadata<'m> {
        assert!(
            matches!(kind, MacroKind::Define | MacroKind::Undef),
            "expected a definition or removal"
        );

        // SAFETY: the parent belongs to this builder, and LLVM copies the strings.
        self.out(unsafe {
            LLVMDIBuilderCreateMacro(
                self.raw,
                self.macro_parent(parent),
                line,
                kind.into(),
                name.as_ptr().cast(),
                name.len(),
                value.as_ptr().cast(),
                value.len(),
            )
        })
    }

    /// Describes a file included at a line, to which macros can be added.
    #[track_caller]
    pub fn macro_file<'b>(
        &'b self,
        parent: Option<MacroFile<'b>>,
        line: u32,
        file: Metadata<'m>,
    ) -> MacroFile<'b> {
        // SAFETY: the parent belongs to this builder.
        let raw = unsafe {
            LLVMDIBuilderCreateTempMacroFile(
                self.raw,
                self.macro_parent(parent),
                line,
                self.expect(file, MetadataKind::File),
            )
        };

        MacroFile {
            raw,
            builder: self.raw,
            life: PhantomData,
        }
    }
}

impl Drop for DiBuilder<'_> {
    fn drop(&mut self) {
        // SAFETY: the builder is owned.
        unsafe { LLVMDisposeDIBuilder(self.raw) }
    }
}

impl fmt::Debug for DiBuilder<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DiBuilder({:p})", self.raw)
    }
}
