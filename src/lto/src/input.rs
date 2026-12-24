//! Bitcode files as a linker sees them.

use std::ffi::CString;
use std::fmt;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;

use llvm_sys::lto::*;
use llvr_core::Result;
use llvr_core::raw::{ctext, text, with_cstr};
use llvr_target::Target;

use crate::CodeGen;
use crate::fix::lto_module_get_symbol_attribute;
use crate::lock::{checked, created, locked, owned};

/// The permissions of the section that holds a symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Permissions {
    /// Executable code.
    Code,
    /// Writable data.
    Data,
    /// Constant data.
    RoData,
}

/// How a module defines a symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Definition {
    /// An ordinary definition.
    Regular,
    /// A common symbol.
    Tentative,
    /// A definition that others override.
    Weak,
    /// A reference that needs a definition.
    Undefined,
    /// A reference that may lack a definition.
    WeakUndefined,
}

/// Where a symbol is visible.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    /// Only in its module.
    Internal,
    /// Only in the linked binary.
    Hidden,
    /// Everywhere, but the binary always uses its own definition.
    Protected,
    /// Everywhere.
    Default,
    /// Everywhere, unless no other binary needs it.
    DefaultCanBeHidden,
}

/// The attributes of a symbol, as a set of `lto_symbol_attributes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SymbolAttrs(pub u32);

use lto_symbol_attributes as attr;

impl SymbolAttrs {
    fn field(self, mask: attr) -> u32 {
        self.0 & mask as u32
    }

    /// Returns the alignment in bytes.
    pub fn align(self) -> u32 {
        1 << self.field(attr::LTO_SYMBOL_ALIGNMENT_MASK)
    }

    /// Returns the permissions of its section.
    pub fn permissions(self) -> Option<Permissions> {
        const CODE: u32 = attr::LTO_SYMBOL_PERMISSIONS_CODE as u32;
        const DATA: u32 = attr::LTO_SYMBOL_PERMISSIONS_DATA as u32;
        const RODATA: u32 = attr::LTO_SYMBOL_PERMISSIONS_RODATA as u32;

        match self.field(attr::LTO_SYMBOL_PERMISSIONS_MASK) {
            CODE => Some(Permissions::Code),
            DATA => Some(Permissions::Data),
            RODATA => Some(Permissions::RoData),
            _ => None,
        }
    }

    /// Returns how the module defines it.
    pub fn definition(self) -> Option<Definition> {
        const REGULAR: u32 = attr::LTO_SYMBOL_DEFINITION_REGULAR as u32;
        const TENTATIVE: u32 = attr::LTO_SYMBOL_DEFINITION_TENTATIVE as u32;
        const WEAK: u32 = attr::LTO_SYMBOL_DEFINITION_WEAK as u32;
        const UNDEFINED: u32 = attr::LTO_SYMBOL_DEFINITION_UNDEFINED as u32;
        const WEAKUNDEF: u32 = attr::LTO_SYMBOL_DEFINITION_WEAKUNDEF as u32;

        match self.field(attr::LTO_SYMBOL_DEFINITION_MASK) {
            REGULAR => Some(Definition::Regular),
            TENTATIVE => Some(Definition::Tentative),
            WEAK => Some(Definition::Weak),
            UNDEFINED => Some(Definition::Undefined),
            WEAKUNDEF => Some(Definition::WeakUndefined),
            _ => None,
        }
    }

    /// Returns where it is visible.
    pub fn scope(self) -> Option<Scope> {
        const INTERNAL: u32 = attr::LTO_SYMBOL_SCOPE_INTERNAL as u32;
        const HIDDEN: u32 = attr::LTO_SYMBOL_SCOPE_HIDDEN as u32;
        const PROTECTED: u32 = attr::LTO_SYMBOL_SCOPE_PROTECTED as u32;
        const DEFAULT: u32 = attr::LTO_SYMBOL_SCOPE_DEFAULT as u32;
        const CAN_BE_HIDDEN: u32 = attr::LTO_SYMBOL_SCOPE_DEFAULT_CAN_BE_HIDDEN as u32;

        match self.field(attr::LTO_SYMBOL_SCOPE_MASK) {
            INTERNAL => Some(Scope::Internal),
            HIDDEN => Some(Scope::Hidden),
            PROTECTED => Some(Scope::Protected),
            DEFAULT => Some(Scope::Default),
            CAN_BE_HIDDEN => Some(Scope::DefaultCanBeHidden),
            _ => None,
        }
    }

    /// Reports whether it belongs to a comdat.
    pub fn is_comdat(self) -> bool {
        self.field(attr::LTO_SYMBOL_COMDAT) != 0
    }

    /// Reports whether it is an alias.
    pub fn is_alias(self) -> bool {
        self.field(attr::LTO_SYMBOL_ALIAS) != 0
    }
}

/// A bitcode module with the symbols that a linker needs.
///
/// Read it with [`CodeGen::module`] to compile it, or with [`LtoModule::new`] to
/// inspect it only.
pub struct LtoModule<'a> {
    raw: lto_module_t,
    /// The code generator that owns its context, or null.
    owner: lto_code_gen_t,
    /// Its path, which libLTO may refer to.
    path: CString,
    life: PhantomData<&'a CodeGen>,
}

impl<'a> LtoModule<'a> {
    /// Reads bitcode into its own context.
    ///
    /// The path only appears in messages.
    ///
    /// # Errors
    ///
    /// Fails if the bytes are not valid bitcode.
    pub fn new(bytes: &'a [u8], path: &str) -> Result<Self> {
        Target::init_all();

        let path = owned(path);

        // SAFETY: the module borrows the bytes, which it reads lazily, and keeps
        // the path.
        let raw = created(|| unsafe {
            lto_module_create_in_local_context(bytes.as_ptr().cast(), bytes.len(), path.as_ptr())
        })?;

        // SAFETY: the module is owned.
        Ok(unsafe { Self::from_raw(raw, std::ptr::null_mut(), path) })
    }

    pub(super) unsafe fn from_raw(raw: lto_module_t, owner: lto_code_gen_t, path: CString) -> Self {
        Self {
            raw,
            owner,
            path,
            life: PhantomData,
        }
    }

    pub(super) fn into_raw(self) -> lto_module_t {
        let mut this = ManuallyDrop::new(self);
        this.path = CString::default();

        this.raw
    }

    pub(super) fn owner(&self) -> lto_code_gen_t {
        self.owner
    }

    /// Returns the raw module.
    pub fn as_raw(&self) -> lto_module_t {
        self.raw
    }

    /// Returns the target triple.
    pub fn triple(&self) -> &str {
        // SAFETY: the module owns the string.
        unsafe { ctext(lto_module_get_target_triple(self.raw)) }
    }

    /// Sets the target triple.
    pub fn set_triple(&mut self, triple: &str) {
        // SAFETY: LLVM copies the string.
        with_cstr(triple, |p| unsafe {
            lto_module_set_target_triple(self.raw, p)
        })
    }

    /// Iterates over the symbols.
    pub fn symbols(&self) -> impl Iterator<Item = (&str, SymbolAttrs)> {
        // SAFETY: the module is valid.
        let len = unsafe { lto_module_get_num_symbols(self.raw) };

        // SAFETY: the index is in range, and the module owns the strings.
        (0..len).map(|i| unsafe {
            (
                ctext(lto_module_get_symbol_name(self.raw, i)),
                SymbolAttrs(lto_module_get_symbol_attribute(self.raw, i)),
            )
        })
    }

    /// Iterates over the symbols that inline assembly needs from elsewhere.
    pub fn asm_undefined(&self) -> impl Iterator<Item = &str> {
        // SAFETY: the module is valid.
        let len = unsafe { lto_module_get_num_asm_undef_symbols(self.raw) };

        // SAFETY: as for `symbols`.
        (0..len).map(|i| unsafe { ctext(lto_module_get_asm_undef_symbol_name(self.raw, i)) })
    }

    /// Returns the options that the module passes to the linker.
    pub fn linker_options(&self) -> &str {
        // SAFETY: the module owns the string.
        unsafe { ctext(lto_module_get_linkeropts(self.raw)) }
    }

    /// Returns the processor type and subtype of a Mach-O header.
    ///
    /// # Errors
    ///
    /// Fails unless the target uses Mach-O.
    pub fn macho_cpu(&self) -> Result<(u32, u32)> {
        let (mut ty, mut sub) = (0, 0);

        // SAFETY: LLVM sets both results on success.
        checked(|| unsafe { lto_module_get_macho_cputype(self.raw, &mut ty, &mut sub) })?;

        Ok((ty, sub))
    }

    /// Reports whether it has static constructors or destructors.
    pub fn has_ctor_dtor(&self) -> bool {
        // SAFETY: the module is valid.
        unsafe { lto_module_has_ctor_dtor(self.raw) != 0 }
    }

    /// Reports whether it has a summary for [`ThinCodeGen`].
    pub fn is_thin(&self) -> bool {
        // SAFETY: the module is valid.
        unsafe { lto_module_is_thinlto(self.raw) != 0 }
    }
}

impl Drop for LtoModule<'_> {
    fn drop(&mut self) {
        // SAFETY: the module is owned.
        locked(|| unsafe { lto_module_dispose(self.raw) })
    }
}

impl fmt::Debug for LtoModule<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LtoModule({:p})", self.raw)
    }
}

/// A bitcode file with the libraries that it depends on.
pub struct LtoInput<'a> {
    raw: lto_input_t,
    /// Its path, which libLTO refers to.
    _path: CString,
    life: PhantomData<&'a [u8]>,
}

impl<'a> LtoInput<'a> {
    /// Reads bitcode. The path only appears in messages.
    ///
    /// # Errors
    ///
    /// Fails if the bytes are not valid bitcode, or have no data layout.
    pub fn new(bytes: &'a [u8], path: &str) -> Result<Self> {
        let path = owned(path);

        // SAFETY: the input borrows the bytes and keeps the path.
        let raw = created(|| unsafe {
            lto_input_create(bytes.as_ptr().cast(), bytes.len(), path.as_ptr())
        })?;

        Ok(Self {
            raw,
            _path: path,
            life: PhantomData,
        })
    }

    /// Returns the raw input.
    pub fn as_raw(&self) -> lto_input_t {
        self.raw
    }

    /// Iterates over the libraries that must be linked as well.
    pub fn libraries(&self) -> impl Iterator<Item = &str> {
        // SAFETY: the input is valid.
        let len = unsafe { lto_input_get_num_dependent_libraries(self.raw) };

        // SAFETY: the index is in range, and the input owns the text.
        (0..len as usize).map(|i| unsafe {
            let mut len = 0;
            let ptr = lto_input_get_dependent_library(self.raw, i, &mut len);

            text(ptr, len)
        })
    }
}

impl Drop for LtoInput<'_> {
    fn drop(&mut self) {
        // SAFETY: the input is owned.
        locked(|| unsafe { lto_input_dispose(self.raw) })
    }
}

impl fmt::Debug for LtoInput<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LtoInput({:p})", self.raw)
    }
}
