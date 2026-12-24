//! Debug information.

use std::ffi::c_uint;
use std::fmt;
use std::marker::PhantomData;

use llvm_sys::debuginfo::*;
use llvm_sys::prelude::*;

use crate::func::Func;
use crate::md::{Md, MdKind};
use crate::module::Module;
use crate::val::Value;

mod kind;
mod node;
mod record;
mod types;

pub use kind::{Checksum, DiFlags, Emission, Encoding, Lang, MacroKind};
pub use record::{GlobalVar, Place};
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

/// Where an entity is declared.
#[derive(Clone, Copy, Debug, Default)]
pub struct Decl<'a, 'm> {
    /// The enclosing scope.
    pub scope: Option<Md<'m>>,
    /// The name.
    pub name: &'a str,
    /// The file.
    pub file: Option<Md<'m>>,
    /// The line, or zero.
    pub line: u32,
}

/// The size of an entity in bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Bits {
    /// The size.
    pub size: u64,
    /// The alignment, or zero for the natural one.
    pub align: u32,
}

/// The options of a compile unit.
#[derive(Clone, Copy, Debug)]
pub struct Unit<'a, 'm> {
    /// The source language.
    pub lang: Lang,
    /// The main file.
    pub file: Md<'m>,
    /// The name and version of the compiler.
    pub producer: &'a str,
    /// Whether the code is optimized.
    pub optimized: bool,
    /// The command line options of the compiler.
    pub flags: &'a str,
    /// The version of the Objective-C runtime.
    pub runtime: u32,
    /// The name of the split debug file.
    pub split_name: &'a str,
    /// How much information is emitted.
    pub emission: Emission,
    /// The identifier of the split debug file.
    pub dwo_id: u32,
    /// Whether inlined functions are described in the main file.
    pub split_inlining: bool,
    /// Whether to emit extra information for profiling.
    pub profiling: bool,
    /// The system root.
    pub sysroot: &'a str,
    /// The name of the SDK.
    pub sdk: &'a str,
}

impl<'a, 'm> Unit<'a, 'm> {
    /// A unit with full information and no other options.
    pub fn new(lang: Lang, file: Md<'m>, producer: &'a str) -> Self {
        Self {
            lang,
            file,
            producer,
            optimized: false,
            flags: "",
            runtime: 0,
            split_name: "",
            emission: Emission::Full,
            dwo_id: 0,
            split_inlining: true,
            profiling: false,
            sysroot: "",
            sdk: "",
        }
    }
}

/// The options of a subprogram.
#[derive(Clone, Copy, Debug)]
pub struct Subprogram<'a> {
    /// The mangled name.
    pub linkage_name: &'a str,
    /// Whether the function is only visible in its unit.
    pub local: bool,
    /// Whether this is a definition.
    pub definition: bool,
    /// The line where the body starts.
    pub scope_line: u32,
    /// Other properties.
    pub flags: DiFlags,
    /// Whether the code is optimized.
    pub optimized: bool,
}

impl Default for Subprogram<'_> {
    fn default() -> Self {
        Self {
            linkage_name: "",
            local: false,
            definition: true,
            scope_line: 0,
            flags: DiFlags::NONE,
            optimized: false,
        }
    }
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
    pub fn finalize_subprogram(&self, sp: Md<'m>) {
        self.expect(sp, MdKind::Subprogram);

        // SAFETY: the node is a subprogram of this context.
        unsafe { LLVMDIBuilderFinalizeSubprogram(self.raw, sp.as_raw()) }
    }

    #[track_caller]
    fn expect(&self, md: Md<'m>, kind: MdKind) -> LLVMMetadataRef {
        md.expect_ctx(self.ctx);
        assert!(md.kind() == kind, "expected {kind:?}, got {:?}", md.kind());

        md.as_raw()
    }

    #[track_caller]
    fn file_of(&self, file: Option<Md<'m>>) -> LLVMMetadataRef {
        file.map_or(std::ptr::null_mut(), |md| self.expect(md, MdKind::File))
    }

    #[track_caller]
    fn scope_of(&self, scope: Option<Md<'m>>) -> LLVMMetadataRef {
        scope.map_or(std::ptr::null_mut(), |md| {
            md.expect_ctx(self.ctx);
            assert!(node::is_scope(md), "expected a scope, got {:?}", md.kind());

            md.as_raw()
        })
    }

    #[track_caller]
    fn local_scope(&self, scope: Option<Md<'m>>) -> LLVMMetadataRef {
        let md = scope.expect("the entity needs a scope");
        md.expect_ctx(self.ctx);
        assert!(node::is_local(md), "expected a scope in a subprogram");

        md.as_raw()
    }

    #[track_caller]
    fn node_of(&self, md: Option<Md<'m>>) -> LLVMMetadataRef {
        md.map_or(std::ptr::null_mut(), |md| {
            md.expect_ctx(self.ctx);
            md.expect_node();

            md.as_raw()
        })
    }

    #[track_caller]
    fn raws(&self, nodes: &[Md<'m>]) -> Vec<LLVMMetadataRef> {
        nodes.iter().map(|md| self.node_of(Some(*md))).collect()
    }

    fn out(&self, raw: LLVMMetadataRef) -> Md<'m> {
        // SAFETY: LLVM returns a node of this context.
        unsafe { Md::from_raw(raw, self.ctx) }
    }

    /// Creates the compile unit. A builder makes only one.
    #[track_caller]
    pub fn unit(&self, unit: Unit<'_, 'm>) -> Md<'m> {
        let file = self.expect(unit.file, MdKind::File);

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
    pub fn file(&self, name: &str, dir: &str) -> Md<'m> {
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
    ) -> Md<'m> {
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
        scope: Option<Md<'m>>,
        name: &str,
        macros: &str,
        include: &str,
        api_notes: &str,
    ) -> Md<'m> {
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
    pub fn namespace(&self, scope: Option<Md<'m>>, name: &str, export: bool) -> Md<'m> {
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
    /// [`Func::set_subprogram`] attaches it to its code.
    #[track_caller]
    pub fn subprogram(&self, decl: Decl<'_, 'm>, ty: Md<'m>, opts: Subprogram<'_>) -> Md<'m> {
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
                self.expect(ty, MdKind::SubroutineType),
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
        scope: Md<'m>,
        file: Option<Md<'m>>,
        line: u32,
        col: u32,
    ) -> Md<'m> {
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
        scope: Md<'m>,
        file: Option<Md<'m>>,
        discriminator: u32,
    ) -> Md<'m> {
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
    pub fn import(&self, decl: Decl<'_, 'm>, entity: Md<'m>, elems: &[Md<'m>]) -> Md<'m> {
        let (scope, file) = (self.scope_of(decl.scope), self.file_of(decl.file));
        let mut elems = self.raws(elems);
        let (ptr, len) = (elems.as_mut_ptr(), elems.len() as c_uint);
        entity.expect_ctx(self.ctx);
        assert!(node::is_di(entity), "cannot import {:?}", entity.kind());

        let (raw, entity, line) = (self.raw, entity.as_raw(), decl.line);

        // SAFETY: the kinds of the nodes are checked.
        self.out(unsafe {
            match self.out(entity).kind() {
                MdKind::Namespace if decl.name.is_empty() && len == 0 => {
                    LLVMDIBuilderCreateImportedModuleFromNamespace(raw, scope, entity, file, line)
                }
                MdKind::Module if decl.name.is_empty() => {
                    LLVMDIBuilderCreateImportedModuleFromModule(
                        raw, scope, entity, file, line, ptr, len,
                    )
                }
                MdKind::ImportedEntity if decl.name.is_empty() => {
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
    ) -> Md<'m> {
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
        file: Md<'m>,
    ) -> MacroFile<'b> {
        // SAFETY: the parent belongs to this builder.
        let raw = unsafe {
            LLVMDIBuilderCreateTempMacroFile(
                self.raw,
                self.macro_parent(parent),
                line,
                self.expect(file, MdKind::File),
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

/// The version of debug information that this LLVM writes.
pub fn version() -> u32 {
    // SAFETY: always valid.
    unsafe { LLVMDebugMetadataVersion() }
}

impl Module<'_> {
    /// The version of the debug information, or zero without any.
    pub fn di_version(&self) -> u32 {
        // SAFETY: the module is valid.
        unsafe { LLVMGetModuleDebugMetadataVersion(self.as_raw()) }
    }

    /// Removes all debug information, and reports whether there was any.
    pub fn strip_di(&mut self) -> bool {
        // SAFETY: the module is valid, and no handle to its contents exists.
        unsafe { LLVMStripModuleDebugInfo(self.as_raw()) != 0 }
    }
}

impl<'m> Func<'m> {
    /// Returns the subprogram that describes the function.
    pub fn subprogram(self) -> Option<Md<'m>> {
        // SAFETY: the result is null if there is no subprogram.
        unsafe { Md::wrap(LLVMGetSubprogram(self.as_raw()), self.raw_ctx()) }
    }

    /// Sets or removes the subprogram that describes the function.
    #[track_caller]
    pub fn set_subprogram(self, sp: Option<Md<'m>>) {
        let raw = sp.map_or(std::ptr::null_mut(), |md| {
            md.expect_ctx(self.raw_ctx());
            assert!(md.kind() == MdKind::Subprogram, "expected a subprogram");

            md.as_raw()
        });

        // SAFETY: the node is null or a subprogram of this context.
        unsafe { LLVMSetSubprogram(self.as_raw(), raw) }
    }
}
