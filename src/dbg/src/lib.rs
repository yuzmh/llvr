//! Debug information.
//!
//! [`DiBuilder`] creates the descriptions, [`set_subprogram`] and the records of
//! the builder connect them to code, and [`DebugNode`] reads them.

mod attach;
mod builder;
mod decl;
mod fix;
mod kind;
mod node;

pub use attach::{set_subprogram, strip, subprogram, version, version_of};
pub use builder::{DiBuilder, GlobalVar, MacroFile, Place, TypeOpts, location};
pub use decl::{Bits, Decl, Subprogram, Unit};
pub use kind::{Checksum, DiFlags, Emission, Encoding, Lang, MacroKind};
pub use node::DebugNode;
