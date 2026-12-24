//! On-request compilation.
//!
//! [`LLJIT`] compiles modules when their symbols are first looked up:
//!
//! ```
//! use llvr_orc::{LLJIT, SafeModule};
//! use llvr_core::{Builder, Context, Module};
//!
//! let module = SafeModule::new(Context::new(), |ctx| {
//!     let module = Module::new(ctx, "m");
//!     let i32 = ctx.i32();
//!     let f = module.add_func("double", i32.func(&[i32], false));
//!     let mut b = Builder::new(&module);
//!     b.at_end(f.append_block(""));
//!     let x = f.param(0)?;
//!     b.ret(b.add(x, x, ""));
//!     drop(b);
//!
//!     Ok(module)
//! })?;
//!
//! let jit = LLJIT::new()?;
//! jit.main().add_module(module)?;
//!
//! // SAFETY: the type is that of `double`, which has no undefined behavior.
//! let double = unsafe { jit.get::<extern "C" fn(i32) -> i32>("double")? };
//! assert_eq!(double(21), 42);
//! # Ok::<_, llvr_core::Error>(())
//! ```
//!
//! Adding and compiling code is safe. Running it is not, which is why
//! [`LLJIT::get`] is unsafe: its caller vouches for the code and for every address
//! and memory manager that the code relies on.
//!
//! Callbacks run on whichever thread needs a symbol. A panic in one aborts the
//! process.

mod builder;
mod dump;
mod generator;
mod jit;
mod layer;
mod lazy;
mod module;
mod session;
mod unit;

pub use builder::{LLJITBuilder, MachineBuilder};
pub use dump::Dump;
pub use generator::{Generator, Request, Suspended};
pub use jit::LLJIT;
pub use layer::Layer;
pub use lazy::Lazy;
pub use module::{Locked, SafeModule};
pub use session::{Dylib, Found, LookupKind, Name, Session, SymbolFlags, Tracker};
pub use unit::{DependenceGroup, Materializer, Responsibility, Unit};
