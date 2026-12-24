//! Disassembly.
//!
//! ```
//! use llvr_disasm::Disasm;
//! use llvr_target::Target;
//!
//! Target::init_all();
//! let mut disasm = Disasm::new("x86_64-unknown-linux-gnu", "", "")?;
//!
//! for (addr, text) in disasm.insts(&[0x90, 0xc3], 0x1000) {
//!     println!("{addr:#x}{text}");
//! }
//! # Ok::<_, llvr_core::Error>(())
//! ```
//!
//! A [`Symbolizer`] replaces addresses in operands with names.

mod decode;
mod symbolize;

pub use decode::{Disasm, DisasmOpts};
pub use symbolize::{Operand, OperandAt, Reference, Symbolizer, Term};
