//! Execution engines: MCJIT and the interpreter.
//!
//! ORC replaces them for new code, because it reports errors, compiles lazily
//! and removes code. The engines terminate the process if a symbol cannot be
//! resolved.
//!
//! ```
//! use llvr_core::Context;
//! use llvr_exec::{Engine, EngineOpts};
//!
//! let ctx = Context::new();
//! let module = llvr_ir::parse(&ctx, "define i32 @seven() {\n  ret i32 7\n}")?;
//! let engine = Engine::jit(module, &EngineOpts::default())?;
//!
//! let seven = engine.get::<extern "C" fn() -> i32>("seven")?;
//! assert_eq!(seven(), 7);
//! # Ok::<_, llvr_core::Error>(())
//! ```

mod engine;
mod generic;
mod listener;
#[doc(hidden)]
pub mod memory;
mod symbol;

pub use engine::{Engine, EngineOpts};
pub use generic::GenericValue;
pub use listener::JitListener;
pub use memory::MemoryManager;
pub use symbol::Symbol;
