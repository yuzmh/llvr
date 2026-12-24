//! Link-time optimization with libLTO.
//!
//! [`CodeGen`] merges bitcode modules and compiles them as one. [`ThinCodeGen`]
//! compiles them separately, but imports functions between them.
//!
//! ```
//! use llvr_core::Context;
//! use llvr_lto::CodeGen;
//! use llvr_target::Target;
//!
//! let ctx = Context::new();
//! let mut a = llvr_ir::parse(&ctx, "declare i32 @g()\ndefine i32 @f() {\n  \
//!     %x = call i32 @g()\n  ret i32 %x\n}")?;
//! let mut b = llvr_ir::parse(&ctx, "define i32 @g() {\n  ret i32 1\n}")?;
//!
//! for m in [&mut a, &mut b] {
//!     m.set_triple(&Target::default_triple());
//! }
//!
//! let mut cg = CodeGen::new()?;
//! cg.add(cg.module(&llvr_bit::write(&a), "a.bc")?)?;
//! cg.add(cg.module(&llvr_bit::write(&b), "b.bc")?)?;
//! cg.preserve("f");
//! assert!(cg.compile()?.starts_with(b"\x7fELF") || !cfg!(target_os = "linux"));
//! # Ok::<_, llvr_core::Error>(())
//! ```
//!
//! libLTO reports errors through one global string. A global lock therefore
//! serializes its use, and diagnostic handlers must not call this module.

mod fix;
mod info;
mod input;
mod lock;
mod merge;
mod thin;

pub use info::{
    PicModel, api_version, has_objc_category, is_bitcode, is_bitcode_file, runtime_symbols,
    set_options, version,
};
pub use input::{Definition, LtoInput, LtoModule, Permissions, Scope, SymbolAttrs};
pub use merge::CodeGen;
pub use thin::{Cache, ThinCodeGen, ThinObjects};
