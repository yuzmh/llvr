//! Files.

use std::ffi::{CStr, c_char};
use std::fmt;
use std::marker::PhantomData;

use llvm_sys::object::*;
use llvr_core::raw::fail;
use llvr_core::{Buffer, Context, Error, Result};

use crate::{Section, Sections, Symbol, Symbols};

llvr_core::mirror! {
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

        Sections::new(Section { raw, file: self })
    }

    /// Starts before the first symbol.
    pub fn symbols(&self) -> Symbols<'_> {
        // SAFETY: as for `sections`.
        let raw = if self.is_object() {
            unsafe { LLVMObjectFileCopySymbolIterator(self.raw) }
        } else {
            std::ptr::null_mut()
        };

        Symbols::new(Symbol { raw, file: self })
    }

    /// Returns the section that defines a symbol.
    pub fn section_of(&self, symbol: &Symbol<'_>) -> Option<Section<'_>> {
        if !std::ptr::eq(self.bytes, symbol.file.bytes) {
            return None;
        }

        let section = self.sections().into_inner();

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
    pub(crate) fn text(&self, ptr: *const c_char) -> &str {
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
