//! Optimization pipelines.
//!
//! A [`Pipeline`] names the passes and [`PassOpts`] sets how they run. A target
//! machine lets the passes know the costs of its instructions:
//!
//! ```
//! use llvr_core::Context;
//! use llvr_pass::{Level, PassOpts, Pipeline};
//!
//! let ctx = Context::new();
//! let mut module = llvr_ir::parse(&ctx, "define i32 @f() {
//!   %x = alloca i32
//!   store i32 7, ptr %x
//!   %y = load i32, ptr %x
//!   ret i32 %y
//! }")?;
//!
//! Pipeline::new().default(Level::O2).run(&mut module, None, &PassOpts::new())?;
//! assert!(module.to_string().contains("ret i32 7"));
//! # Ok::<_, llvr_core::Error>(())
//! ```

pub mod legacy;
mod opts;
mod pipeline;

pub use opts::PassOpts;
pub use pipeline::{Level, Pipeline};
