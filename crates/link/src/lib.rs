//! Linking of modules.
//!
//! ```
//! use llvr_core::Context;
//!
//! let ctx = Context::new();
//! let mut a = llvr_ir::parse(&ctx, "declare void @g()")?;
//! let b = llvr_ir::parse(&ctx, "define void @g() {\n  ret void\n}")?;
//!
//! llvr_link::link(&mut a, b)?;
//! assert!(a.to_string().contains("define void @g()"));
//! # Ok::<_, llvr_core::Error>(())
//! ```

use llvm_sys::linker::LLVMLinkModules2;
use llvr_core::{Error, Module, Result};

/// Links a module into another one of the same context.
///
/// # Errors
///
/// Fails if the contexts differ or symbols conflict. The reason of a conflict
/// goes to the diagnostic handler of the context; without one LLVM terminates
/// the process.
pub fn link<'c>(into: &mut Module<'c>, other: Module<'c>) -> Result<()> {
    if into.raw_ctx() != other.raw_ctx() {
        return Err(Error::new("linked modules must share a context"));
    }

    // SAFETY: the contexts match, and LLVM always consumes the source.
    if unsafe { LLVMLinkModules2(into.as_raw(), other.into_raw()) } != 0 {
        return Err(Error::new("the modules could not be linked"));
    }

    Ok(())
}
