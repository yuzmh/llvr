//! Execution engines: MCJIT and the interpreter.
//!
//! ORC replaces them for new code, because it reports errors, compiles lazily
//! and removes code. The engines terminate the process if a symbol cannot be
//! resolved.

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
