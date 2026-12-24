//! Reading and writing of bitcode.
//!
//! ```
//! use llvr_core::{Context, Module};
//!
//! let ctx = Context::new();
//! let module = Module::new(&ctx, "m");
//! module.add_func("f", ctx.void().func(&[], false));
//!
//! let buf = llvr_bit::write(&module);
//! let copy = llvr_bit::read(&ctx, &buf)?;
//! assert!(copy.func("f").is_some());
//! # Ok::<_, llvr_core::Error>(())
//! ```
//!
//! [`read_lazy`] owns the buffer and reads the bodies of functions when they are
//! needed.

mod read;
mod write;

pub use read::{read, read_lazy};
#[cfg(unix)]
pub use write::write_fd;
pub use write::{write, write_file};
