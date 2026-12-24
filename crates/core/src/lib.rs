//! The core of LLVR: contexts, modules, types, values and builders.
//!
//! Use the crate `llvr`, which joins this one with the components that build on
//! it.
//!
//! ```
//! use llvr_core::{Builder, Context, IntPred, Module};
//!
//! let ctx = Context::new();
//! let module = Module::new(&ctx, "m");
//! let i32 = ctx.i32();
//! let f = module.add_func("max", i32.func(&[i32, i32], false));
//! let (x, y) = (f.param(0)?, f.param(1)?);
//!
//! let mut b = Builder::new(&module);
//! b.at_end(f.append_block("entry"));
//! let more = b.icmp(IntPred::Sgt, x, y, "more");
//! b.ret(b.select(more, x, y, "max"));
//!
//! let names: Vec<_> = f.blocks().flat_map(|bb| bb.insts()).map(|i| i.op()).collect();
//! assert_eq!(names.len(), 3);
//! # Ok::<_, llvr_core::Error>(())
//! ```

#[macro_use]
mod kind;
#[macro_use]
mod val;

mod attr;
pub mod blake3;
mod block;
mod buf;
mod builder;
mod bundle;
mod class;
mod comdat;
mod ctx;
mod diag;
mod error;
mod fix;
mod func;
mod global;
mod inst;
pub mod intrinsic;
mod meta;
mod module;
pub mod raw;
mod record;
pub mod rt;
mod scope;
mod ty;

pub use attr::{At, Attr};
pub use block::{Block, Blocks};
pub use buf::Buffer;
pub use builder::Builder;
pub use bundle::Bundle;
pub use class::Class;
pub use comdat::{Comdat, ComdatKind};
pub use ctx::Context;
pub use diag::Diagnostic;
pub use error::{Error, Message, Result};
pub use func::{Function, Functions, Params};
pub use global::{Alias, Aliases, Global, Globals, IFunc, IFuncs};
pub use inst::{Instruction, Instructions};
pub use kind::{
    AsmDialect, DbgKind, Denormal, DllStorage, FastMath, FlagBehavior, FloatPred, GepFlags,
    IntPred, Linkage, Opcode, Ordering, RmwOp, Severity, TailKind, ThreadLocal, TypeKind,
    UnnamedAddr, ValueKind, Visibility,
};
pub use meta::{
    Flag, Metadata, MetadataKind, NamedMetadata, NamedMetadataIter, Source, TempMetadata,
};
pub use module::Module;
pub use record::{Record, Records};
pub use scope::SyncScope;
pub use ty::{Asm, Type};
pub use val::{PtrAuth, Use, Value};
