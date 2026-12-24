//! Conversions between LLVM-C and Rust, for code that calls `llvm-sys` itself.
//!
//! Every handle has `as_raw` and `from_raw`. These functions convert strings and
//! messages the same way that this library does.

pub use crate::error::{ctext, fail, text, with_cstr};
