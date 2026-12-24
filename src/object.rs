//! Binary files.
//!
//! LLVM-C has two limits that this module cannot hide. It ends the process on
//! some malformed files, which [`crate::rt::on_fatal`] can report. It also
//! returns names without their length: a name that its format does not terminate,
//! as in WebAssembly or an eight-byte COFF name, has trailing characters.

use std::ffi::{CStr, c_char};
use std::fmt;
use std::marker::PhantomData;

use llvm_sys::object::*;

use crate::buf::Buffer;
use crate::ctx::Context;
use crate::err::{Error, Result, fail};

mirror! {
    /// The format of a binary file.
    BinaryKind = LLVMBinaryType {
        Archive = LLVMBinaryTypeArchive,
        MachOUniversal = LLVMBinaryTypeMachOUniversalBinary,
        CoffImport = LLVMBinaryTypeCOFFImportFile,
        Ir = LLVMBinaryTypeIR,
        WinRes = LLVMBinaryTypeWinRes,
        Coff = LLVMBinaryTypeCOFF,
        Elf32L = LLVMBinaryTypeELF32L,
        Elf32B = LLVMBinaryTypeELF32B,
        Elf64L = LLVMBinaryTypeELF64L,
        Elf64B = LLVMBinaryTypeELF64B,
        MachO32L = LLVMBinaryTypeMachO32L,
        MachO32B = LLVMBinaryTypeMachO32B,
        MachO64L = LLVMBinaryTypeMachO64L,
        MachO64B = LLVMBinaryTypeMachO64B,
        Wasm = LLVMBinaryTypeWasm,
        Offload = LLVMBinaryTypeOffload,
        DxContainer = LLVMBinaryTypeDXcontainer,
    }
}

/// The first bytes of the formats that have a [`BinaryKind`].
///
/// LLVM reads more formats, but asking for the kind of those is undefined.
const MAGICS: &[&[u8]] = &[
    b"!<arch>\n",
    b"!<thin>\n",
    b"\x7fELF",
    b"BC\xc0\xde",
    b"\xde\xc0\x17\x0b",
    b"\0asm",
    b"\xfe\xed\xfa\xce",
    b"\xfe\xed\xfa\xcf",
    b"\xce\xfa\xed\xfe",
    b"\xcf\xfa\xed\xfe",
    b"\xca\xfe\xba\xbe",
    b"\xca\xfe\xba\xbf",
    b"\x10\xff\x10\xad",
    b"DXBC",
    b"MZ",
    b"\0\0\xff\xff",
    b"\0\0\0\0\x20\0\0\0\xff\xff",
    // COFF objects start with their machine: x86, x86-64, ARM and ARM64.
    b"\x4c\x01",
    b"\x64\x86",
    b"\xc4\x01",
    b"\x64\xaa",
    b"\x41\xa6",
    b"\x4e\xa6",
];

/// A binary file that borrows its bytes.
pub struct Binary<'b> {
    raw: LLVMBinaryRef,
    bytes: &'b [u8],
    life: PhantomData<&'b Context>,
}

impl<'b> Binary<'b> {
    /// Reads a file. Only LLVM bitcode needs a context.
    ///
    /// # Errors
    ///
    /// Fails if the format is unknown or the file is malformed.
    pub fn new(buf: &'b Buffer, ctx: Option<&'b Context>) -> Result<Self> {
        let known = |magic: &&[u8]| buf.starts_with(magic);

        if !MAGICS.iter().any(known) {
            return Err(Error::new("unknown binary format"));
        }

        if ctx.is_none() && MAGICS[3..5].iter().any(known) {
            return Err(Error::new("bitcode needs a context"));
        }

        let ctx = ctx.map_or(std::ptr::null_mut(), Context::as_raw);
        let mut msg = std::ptr::null_mut();

        // SAFETY: the buffer and context outlive the result.
        let raw = unsafe { LLVMCreateBinary(buf.as_raw(), ctx, &mut msg) };

        Self::wrap(raw, buf, msg)
    }

    fn wrap(raw: LLVMBinaryRef, bytes: &'b [u8], msg: *mut c_char) -> Result<Self> {
        if raw.is_null() {
            // SAFETY: LLVM sets the message when it fails.
            return Err(unsafe { fail(msg) });
        }

        Ok(Self {
            raw,
            bytes,
            life: PhantomData,
        })
    }

    /// Returns the raw binary.
    pub fn as_raw(&self) -> LLVMBinaryRef {
        self.raw
    }

    /// Returns the format.
    pub fn kind(&self) -> BinaryKind {
        // SAFETY: the format is one of those LLVM-C can name.
        unsafe { LLVMBinaryGetType(self.raw).into() }
    }

    /// Reports whether the file has sections and symbols.
    pub fn is_object(&self) -> bool {
        use BinaryKind::*;

        matches!(
            self.kind(),
            Coff | Elf32L
                | Elf32B
                | Elf64L
                | Elf64B
                | MachO32L
                | MachO32B
                | MachO64L
                | MachO64B
                | Wasm
        )
    }

    /// Returns the bytes of the file.
    pub fn bytes(&self) -> &'b [u8] {
        self.bytes
    }

    /// Returns a buffer that shares the bytes of the file.
    pub fn buffer(&self) -> impl std::ops::Deref<Target = Buffer> + '_ {
        // SAFETY: the binary is valid, and the result is owned. It borrows the
        // bytes, so the guard keeps the binary borrowed.
        Shared(
            unsafe { Buffer::from_raw(LLVMBinaryCopyMemoryBuffer(self.raw)) },
            PhantomData::<&Self>,
        )
    }

    /// Returns the object for an architecture in a Mach-O universal binary.
    ///
    /// # Errors
    ///
    /// Fails if this is another format or has no such object.
    pub fn arch(&self, name: &str) -> Result<Binary<'b>> {
        if self.kind() != BinaryKind::MachOUniversal {
            return Err(Error::new("not a universal binary"));
        }

        let mut msg = std::ptr::null_mut();

        // SAFETY: the format is checked. The result refers to the same bytes.
        let raw = unsafe {
            LLVMMachOUniversalBinaryCopyObjectForArch(
                self.raw,
                name.as_ptr().cast(),
                name.len(),
                &mut msg,
            )
        };

        Self::wrap(raw, self.bytes, msg)
    }

    /// Starts before the first section.
    pub fn sections(&self) -> Sections<'_> {
        // SAFETY: the format is checked. The result is null without sections.
        let raw = if self.is_object() {
            unsafe { LLVMObjectFileCopySectionIterator(self.raw) }
        } else {
            std::ptr::null_mut()
        };

        Sections {
            at: Section { raw, file: self },
            started: false,
        }
    }

    /// Starts before the first symbol.
    pub fn symbols(&self) -> Symbols<'_> {
        // SAFETY: as for `sections`.
        let raw = if self.is_object() {
            unsafe { LLVMObjectFileCopySymbolIterator(self.raw) }
        } else {
            std::ptr::null_mut()
        };

        Symbols {
            at: Symbol { raw, file: self },
            started: false,
        }
    }

    /// Returns the section that defines a symbol.
    pub fn section_of(&self, symbol: &Symbol<'_>) -> Option<Section<'_>> {
        if !std::ptr::eq(self.bytes, symbol.file.bytes) {
            return None;
        }

        let section = self.sections().at;

        if section.raw.is_null() {
            return None;
        }

        // SAFETY: both iterators are valid and belong to this file.
        let end = unsafe {
            LLVMMoveToContainingSection(section.raw, symbol.raw);
            LLVMObjectFileIsSectionIteratorAtEnd(self.raw, section.raw) != 0
        };

        (!end).then_some(section)
    }

    /// Reads a string of the file without reading past its end.
    fn text(&self, ptr: *const c_char) -> &str {
        let range = self.bytes.as_ptr_range();
        let start = ptr.cast::<u8>();

        let bytes = if range.contains(&start) {
            let rest = &self.bytes[start.addr() - range.start.addr()..];
            rest.split(|b| *b == 0).next().unwrap_or(rest)
        } else if ptr.is_null() || start == range.end {
            &[]
        } else {
            // SAFETY: LLVM made this string, and terminates its own strings.
            unsafe { CStr::from_ptr(ptr) }.to_bytes()
        };

        match std::str::from_utf8(bytes) {
            Ok(text) => text,
            Err(e) => std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or(""),
        }
    }
}

impl Drop for Binary<'_> {
    fn drop(&mut self) {
        // SAFETY: the binary is owned.
        unsafe { LLVMDisposeBinary(self.raw) }
    }
}

impl fmt::Debug for Binary<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Binary({:?}, {} bytes)", self.kind(), self.bytes.len())
    }
}

/// A buffer that borrows the bytes of a file.
struct Shared<'a, 'b>(Buffer, PhantomData<&'a Binary<'b>>);

impl std::ops::Deref for Shared<'_, '_> {
    type Target = Buffer;

    fn deref(&self) -> &Buffer {
        &self.0
    }
}

/// Visits the sections of a file.
///
/// LLVM moves one iterator over the file, so this is not an [`Iterator`]: use
/// `while let Some(section) = sections.next()`.
pub struct Sections<'a> {
    at: Section<'a>,
    started: bool,
}

/// A section of a file.
pub struct Section<'a> {
    raw: LLVMSectionIteratorRef,
    file: &'a Binary<'a>,
}

/// Visits the symbols of a file, as [`Sections`] does.
pub struct Symbols<'a> {
    at: Symbol<'a>,
    started: bool,
}

/// A symbol of a file.
pub struct Symbol<'a> {
    raw: LLVMSymbolIteratorRef,
    file: &'a Binary<'a>,
}

/// Visits the relocations of a section, as [`Sections`] does.
pub struct Relocs<'a> {
    at: Reloc<'a>,
    started: bool,
}

/// A relocation of a section.
pub struct Reloc<'a> {
    raw: LLVMRelocationIteratorRef,
    section: &'a Section<'a>,
}

macro_rules! cursor {
    ($($iter:ident $item:ident $next:ident $drop:ident |$at:ident| $end:expr;)*) => {
        $(
            impl<'a> $iter<'a> {
                /// Moves to the next item, or returns `None` at the end.
                #[allow(clippy::should_implement_trait)]
                pub fn next(&mut self) -> Option<&$item<'a>> {
                    let $at = &self.at;

                    if $at.raw.is_null() {
                        return None;
                    }

                    // SAFETY: the iterator is valid, and only moves if it is not
                    // at the end.
                    unsafe {
                        if self.started && $end == 0 {
                            $next($at.raw);
                        }

                        self.started = true;

                        ($end == 0).then_some(&self.at)
                    }
                }
            }

            impl Drop for $item<'_> {
                fn drop(&mut self) {
                    if !self.raw.is_null() {
                        // SAFETY: the iterator is owned.
                        unsafe { $drop(self.raw) }
                    }
                }
            }

            impl fmt::Debug for $iter<'_> {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    write!(f, concat!(stringify!($iter), "({:p})"), self.at.raw)
                }
            }
        )*
    };
}

cursor! {
    Sections Section LLVMMoveToNextSection LLVMDisposeSectionIterator
        |at| LLVMObjectFileIsSectionIteratorAtEnd(at.file.raw, at.raw);
    Symbols Symbol LLVMMoveToNextSymbol LLVMDisposeSymbolIterator
        |at| LLVMObjectFileIsSymbolIteratorAtEnd(at.file.raw, at.raw);
    Relocs Reloc LLVMMoveToNextRelocation LLVMDisposeRelocationIterator
        |at| LLVMIsRelocationIteratorAtEnd(at.section.raw, at.raw);
}

impl Section<'_> {
    /// Returns the name.
    pub fn name(&self) -> &str {
        // SAFETY: the section is valid.
        self.file.text(unsafe { LLVMGetSectionName(self.raw) })
    }

    /// Returns the size in bytes.
    pub fn size(&self) -> u64 {
        // SAFETY: the section is valid.
        unsafe { LLVMGetSectionSize(self.raw) }
    }

    /// Returns the address.
    pub fn addr(&self) -> u64 {
        // SAFETY: the section is valid.
        unsafe { LLVMGetSectionAddress(self.raw) }
    }

    /// Returns the contents, or `None` if the file does not store them.
    pub fn contents(&self) -> Option<&[u8]> {
        // SAFETY: the section is valid.
        let ptr = unsafe { LLVMGetSectionContents(self.raw) }.cast::<u8>();
        let start = ptr.addr().checked_sub(self.file.bytes.as_ptr().addr())?;
        let len = usize::try_from(self.size()).ok()?;

        // A section without contents starts at the header of the file.
        if start == 0 {
            return (len == 0).then_some(&[]);
        }

        self.file.bytes.get(start..start.checked_add(len)?)
    }

    /// Reports whether a symbol is defined in the section.
    pub fn contains(&self, symbol: &Symbol<'_>) -> bool {
        // SAFETY: both are valid, and belong to one file.
        std::ptr::eq(self.file.bytes, symbol.file.bytes)
            && unsafe { LLVMGetSectionContainsSymbol(self.raw, symbol.raw) != 0 }
    }

    /// Starts before the first relocation.
    pub fn relocs(&self) -> Relocs<'_> {
        // SAFETY: the section is valid, and the result is owned.
        let raw = unsafe { LLVMGetRelocations(self.raw) };

        Relocs {
            at: Reloc { raw, section: self },
            started: false,
        }
    }
}

impl Symbol<'_> {
    /// Returns the name.
    pub fn name(&self) -> &str {
        // SAFETY: the symbol is valid.
        self.file.text(unsafe { LLVMGetSymbolName(self.raw) })
    }

    /// Returns the address.
    pub fn addr(&self) -> u64 {
        // SAFETY: the symbol is valid.
        unsafe { LLVMGetSymbolAddress(self.raw) }
    }

    /// Returns the size in bytes, which only ELF and common symbols have.
    pub fn size(&self) -> u64 {
        // SAFETY: the symbol is valid.
        unsafe { LLVMGetSymbolSize(self.raw) }
    }
}

impl Reloc<'_> {
    /// Returns the offset in the section.
    pub fn offset(&self) -> u64 {
        // SAFETY: the relocation is valid.
        unsafe { LLVMGetRelocationOffset(self.raw) }
    }

    /// Returns the symbol that the relocation refers to.
    pub fn symbol(&self) -> Option<Symbol<'_>> {
        let file = self.section.file;

        // SAFETY: the relocation is valid, and the result is owned.
        let symbol = Symbol {
            raw: unsafe { LLVMGetRelocationSymbol(self.raw) },
            file,
        };

        // SAFETY: the symbol belongs to the file.
        let end = unsafe { LLVMObjectFileIsSymbolIteratorAtEnd(file.raw, symbol.raw) != 0 };

        (!end).then_some(symbol)
    }

    /// Returns the type as a number that the target defines.
    pub fn kind(&self) -> u64 {
        // SAFETY: the relocation is valid.
        unsafe { LLVMGetRelocationType(self.raw) }
    }

    /// Returns the name of the type as LLVM does: allocated by `malloc`, owned
    /// by the caller, and without a terminator or length.
    ///
    /// No safe text can be made from it, so prefer [`Reloc::kind`].
    pub fn raw_kind_name(&self) -> *const c_char {
        // SAFETY: the relocation is valid.
        unsafe { LLVMGetRelocationTypeName(self.raw) }
    }
}

impl fmt::Debug for Section<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Section({:?}, {} bytes)", self.name(), self.size())
    }
}

impl fmt::Debug for Symbol<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Symbol({:?} at {:#x})", self.name(), self.addr())
    }
}

impl fmt::Debug for Reloc<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Reloc({} at {:#x})", self.kind(), self.offset())
    }
}
