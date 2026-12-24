//! Binary files: objects, archives and bitcode.
//!
//! LLVM-C has two limits that this crate cannot hide. It ends the process on
//! some malformed files, which `rt::on_fatal` can report. It also returns names
//! without their length: a name that its format does not terminate, as in
//! WebAssembly or an eight-byte COFF name, has trailing characters.

mod binary;
mod item;

pub use binary::{Binary, BinaryKind};
pub use item::{Reloc, Relocs, Section, Sections, Symbol, Symbols};
