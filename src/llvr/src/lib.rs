//! LLVM for Rust.
//!
//! ```
//! use llvr::{Builder, Context, Module, Verify};
//!
//! fn main() -> llvr::Result<()> {
//!     let ctx = Context::new();
//!     let module = Module::new(&ctx, "example");
//!     let mut b = Builder::new(&module);
//!
//!     let ty = ctx.i32();
//!     let f = module.add_func("add", ty.func(&[ty, ty], false));
//!
//!     b.at_end(f.append_block("entry"));
//!     let sum = b.add(f.param(0)?, f.param(1)?, "sum");
//!     b.ret(sum);
//!
//!     module.verify()?;
//!     println!("{module}");
//!
//!     Ok(())
//! }
//! ```
//!
//! The root holds the types that build IR. Every other component is a module
//! behind a Cargo feature with the same name. All of them are enabled by
//! default except `lto`, which needs libLTO; the feature `full` includes it.
//!
//! # Ownership
//!
//! A [`Context`] owns types and constants, a [`Module`] owns functions and their
//! contents. Handles such as [`Value`] and [`Function`] are copied pointers that
//! borrow their owner. Adding IR takes a shared reference. What may delete IR
//! takes `&mut Module`, which ends every borrow, or is unsafe.
//!
//! # LLVM-C
//!
//! [`sys`] is the version of `llvm-sys` that this library uses. Handles convert
//! with `as_raw` and `from_raw`, and [`raw`] converts strings.

pub use llvm_sys as sys;
pub use llvr_core::{
    Alias, Aliases, Asm, AsmDialect, At, Attr, Block, Blocks, Buffer, Builder, Bundle, Class,
    Comdat, ComdatKind, Context, DbgKind, Denormal, Diagnostic, DllStorage, Error, FastMath, Flag,
    FlagBehavior, FloatPred, Function, Functions, GepFlags, Global, Globals, IFunc, IFuncs,
    Instruction, Instructions, IntPred, Linkage, Message, Metadata, MetadataKind, Module,
    NamedMetadata, NamedMetadataIter, Opcode, Ordering, Params, PtrAuth, Record, Records, Result,
    RmwOp, Severity, Source, TailKind, TempMetadata, ThreadLocal, Type, TypeKind, UnnamedAddr, Use,
    Value, ValueKind, Visibility, blake3, intrinsic, raw, rt,
};

#[cfg(feature = "ana")]
pub use llvr_ana::{self as ana, Verify};
#[cfg(feature = "bit")]
pub use llvr_bit as bit;
#[cfg(feature = "dbg")]
pub use llvr_dbg as dbg;
#[cfg(feature = "disasm")]
pub use llvr_disasm as disasm;
#[cfg(feature = "exec")]
pub use llvr_exec as exec;
#[cfg(feature = "ir")]
pub use llvr_ir::{self as ir, llvm};
#[cfg(feature = "link")]
pub use llvr_link as link;
#[cfg(feature = "lto")]
pub use llvr_lto as lto;
#[cfg(feature = "obj")]
pub use llvr_obj as obj;
#[cfg(feature = "orc")]
pub use llvr_orc as orc;
#[cfg(feature = "pass")]
pub use llvr_pass as pass;
#[cfg(feature = "remark")]
pub use llvr_remark as remark;
#[cfg(feature = "target")]
pub use llvr_target as target;
