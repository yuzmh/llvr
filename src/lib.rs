//! LLVM-C as a native Rust library.
//!
//! ```
//! use ollvm::{Builder, Context, Module};
//!
//! fn main() -> ollvm::Result<()> {
//!     let ctx = Context::new();
//!     let module = Module::new(&ctx, "example");
//!     let mut b = Builder::new(&module);
//!
//!     let ty = ctx.i32();
//!     let sig = ty.func(&[ty, ty], false);
//!
//!     let f = module.add_func("add", sig);
//!     let entry = f.append_block("entry");
//!
//!     b.position_at_end(entry);
//!
//!     let x = f.param(0)?;
//!     let y = f.param(1)?;
//!
//!     let res = b.add(x, y, "res");
//!
//!     b.ret(res);
//!
//!     module.verify()?;
//!
//!     println!("{module}");
//!
//!     Ok(())
//! }
//! ```

pub use llvm_sys as sys;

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
pub mod di;
mod diag;
pub mod disasm;
pub mod engine;
mod err;
mod fix;
mod func;
mod global;
mod inst;
pub mod intrinsic;
mod layout;
pub mod legacy;
#[cfg(feature = "lto")]
pub mod lto;
mod md;
mod module;
pub mod object;
pub mod orc;
mod pass;
mod record;
pub mod remark;
pub mod rt;
mod symbol;
mod target;
mod ty;

pub use attr::{At, Attr};
pub use block::{Block, Blocks};
pub use buf::Buffer;
pub use builder::Builder;
pub use bundle::Bundle;
pub use class::Class;
pub use comdat::{Comdat, ComdatKind};
pub use ctx::Context;
pub use di::DiBuilder;
pub use diag::Diagnostic;
pub use disasm::Disasm;
pub use err::{Error, Message, Result};
pub use func::{Func, Funcs, Params};
pub use global::{Alias, Aliases, Global, Globals, IFunc, IFuncs};
pub use inst::{Inst, Insts};
pub use kind::{
    AsmDialect, DbgKind, Denormal, DllStorage, FastMath, FlagBehavior, FloatPred, GepFlags,
    IntPred, Linkage, Op, Ordering, RmwOp, Severity, TailKind, ThreadLocal, TypeKind, UnnamedAddr,
    ValueKind, Visibility,
};
pub use layout::{ByteOrder, Layout};
pub use md::{Flag, Md, MdKind, NamedMd, NamedMds, Source, TempMd};
pub use module::Module;
pub use object::Binary;
pub use pass::{Level, PassOpts, Pipeline};
pub use record::{Record, Records};
pub use symbol::Symbol;
pub use target::{
    CodeGenLevel, CodeModel, FileType, GlobalIselAbort, Machine, MachineOpts, Reloc, Target,
};
pub use ty::{Asm, Type};
pub use val::{PtrAuth, Use, Uses, Value};
