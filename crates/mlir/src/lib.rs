//! MLIR: operations of many dialects, passes that lower them, and LLVM modules.
//!
//! A [`Context`] owns types and attributes, a [`Module`] owns operations. Handles such
//! as [`Op`], [`Block`] and [`Value`] are the pointers of MLIR, copied freely, and
//! borrow their owner. A [`Builder`] appends operations, a [`Pipeline`] transforms
//! them.
//!
//! MLIR has more operations than any interface can name, so [`Builder::op`] builds
//! each of them from its name. The modules of the dialects only shorten the frequent
//! ones.
//!
//! # Features
//!
//! Each dialect is a feature, which registers its operations, its passes and what its
//! conversion to LLVM needs. A dialect without its feature is not linked, and its
//! operations cannot be parsed.
//!
//! # Errors
//!
//! What MLIR reports as an error becomes the [`Error`](llvr_core::Error) of the call
//! that caused it, with its place and notes. Everything else goes to
//! [`Context::on_diagnostic`].
//!
//! # Libraries
//!
//! MLIR is searched where LLVM is, or in `MLIR_SYS_230_PREFIX`. It needs the archives
//! of its C interface, `libMLIRCAPI*.a`. The rest comes from the shared library, if
//! there is one, and else from archives. `LLVR_MLIR_LINK` decides with `shared` or
//! `static`.

#[macro_use]
mod handle;

#[cfg(feature = "affine")]
pub mod affine;
#[cfg(feature = "arith")]
pub mod arith;
mod attr;
mod block;
mod builder;
mod ctx;
mod diag;
#[cfg(feature = "func")]
pub mod func;
#[cfg(feature = "gpu")]
pub mod gpu;
#[cfg(feature = "linalg")]
pub mod linalg;
#[cfg(feature = "llvm")]
pub mod llvm;
mod loc;
mod map;
#[cfg(feature = "math")]
pub mod math;
#[cfg(feature = "memref")]
pub mod memref;
mod module;
mod op;
mod pass;
#[cfg(feature = "scf")]
pub mod scf;
mod setup;
pub mod sys;
#[cfg(feature = "tensor")]
pub mod tensor;
mod ty;
mod val;
#[cfg(feature = "vector")]
pub mod vector;

pub use attr::Attr;
pub use block::{Block, Region};
pub use builder::{Builder, OpBuilder};
pub use ctx::Context;
pub use diag::Diagnostic;
pub use loc::Loc;
pub use map::{Expr, Map, Set};
pub use module::Module;
pub use op::{Op, Walk};
pub use pass::Pipeline;
pub use ty::{DYNAMIC, Type};
pub use val::Value;
