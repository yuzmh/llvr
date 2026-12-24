//! Binary files: objects, archives and bitcode.
//!
//! ```no_run
//! use llvr_core::Buffer;
//! use llvr_obj::Binary;
//!
//! let buf = Buffer::new(std::fs::read("main.o").unwrap(), "main.o");
//! let file = Binary::new(&buf, None)?;
//! let mut sections = file.sections();
//!
//! // Sections and symbols reuse one position, so they are not iterators.
//! while let Some(section) = sections.next() {
//!     println!("{} {}", section.name(), section.size());
//! }
//! # Ok::<_, llvr_core::Error>(())
//! ```
//!
//! LLVM-C has two limits that this crate cannot hide. It ends the process on
//! some malformed files, which `rt::on_fatal` can report. It also returns names
//! without their length: a name that its format does not terminate, as in
//! WebAssembly or an eight-byte COFF name, has trailing characters.

mod binary;
mod item;

pub use binary::{Binary, BinaryKind};
pub use item::{Reloc, Relocs, Section, Sections, Symbol, Symbols};
