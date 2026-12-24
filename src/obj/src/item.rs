//! Sections, symbols and relocations.

use std::ffi::c_char;
use std::fmt;

use llvm_sys::object::*;

use crate::Binary;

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
    pub(crate) raw: LLVMSectionIteratorRef,
    pub(crate) file: &'a Binary<'a>,
}

/// Visits the symbols of a file, as [`Sections`] does.
pub struct Symbols<'a> {
    at: Symbol<'a>,
    started: bool,
}

/// A symbol of a file.
pub struct Symbol<'a> {
    pub(crate) raw: LLVMSymbolIteratorRef,
    pub(crate) file: &'a Binary<'a>,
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
                pub(crate) fn new(at: $item<'a>) -> Self {
                    Self { at, started: false }
                }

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
        |at| LLVMObjectFileIsSectionIteratorAtEnd(at.file.as_raw(), at.raw);
    Symbols Symbol LLVMMoveToNextSymbol LLVMDisposeSymbolIterator
        |at| LLVMObjectFileIsSymbolIteratorAtEnd(at.file.as_raw(), at.raw);
    Relocs Reloc LLVMMoveToNextRelocation LLVMDisposeRelocationIterator
        |at| LLVMIsRelocationIteratorAtEnd(at.section.raw, at.raw);
}

impl<'a> Sections<'a> {
    pub(crate) fn into_inner(self) -> Section<'a> {
        self.at
    }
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
        let start = ptr.addr().checked_sub(self.file.bytes().as_ptr().addr())?;
        let len = usize::try_from(self.size()).ok()?;

        // A section without contents starts at the header of the file.
        if start == 0 {
            return (len == 0).then_some(&[]);
        }

        self.file.bytes().get(start..start.checked_add(len)?)
    }

    /// Reports whether a symbol is defined in the section.
    pub fn contains(&self, symbol: &Symbol<'_>) -> bool {
        // SAFETY: both are valid, and belong to one file.
        std::ptr::eq(self.file.bytes(), symbol.file.bytes())
            && unsafe { LLVMGetSectionContainsSymbol(self.raw, symbol.raw) != 0 }
    }

    /// Starts before the first relocation.
    pub fn relocs(&self) -> Relocs<'_> {
        // SAFETY: the section is valid, and the result is owned.
        let raw = unsafe { LLVMGetRelocations(self.raw) };

        Relocs::new(Reloc { raw, section: self })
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
        let end = unsafe { LLVMObjectFileIsSymbolIteratorAtEnd(file.as_raw(), symbol.raw) != 0 };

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
