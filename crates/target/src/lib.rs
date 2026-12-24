//! Targets, data layouts and code generation.
//!
//! A [`TargetMachine`] turns a module into assembly or an object file. The module
//! should have its triple and data layout before it is optimized:
//!
//! ```
//! use llvr_core::Context;
//! use llvr_target::{FileType, TargetMachine};
//!
//! let ctx = Context::new();
//! let mut module = llvr_ir::parse(&ctx, "define i32 @f() {\n  ret i32 7\n}")?;
//!
//! let machine = TargetMachine::host()?;
//! module.set_triple(&machine.triple());
//! machine.layout().apply(&mut module);
//!
//! let object = machine.emit(&mut module, FileType::Object)?;
//! assert!(!object.is_empty());
//! # Ok::<_, llvr_core::Error>(())
//! ```
//!
//! For another target, call [`Target::init_all`] and then [`TargetMachine::new`]
//! with its triple.

mod layout;
mod machine;
mod target;

pub use layout::{ByteOrder, Layout};
pub use machine::{
    CodeGenLevel, CodeModel, FileType, GlobalIselAbort, MachineOpts, RelocModel, TargetMachine,
};
pub use target::Target;
