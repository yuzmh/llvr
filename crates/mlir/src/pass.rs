//! Passes.

use std::fmt;

use llvr_core::{Error, Result};

use crate::{Context, Module, diag::catch, setup, sys::*};

/// Passes in the order in which they run on a module.
///
/// Text names them, as for `mlir-opt`. Passes in parentheses after the name of an
/// operation run on each of those, and options stand in braces:
///
/// ```
/// use llvr_mlir::{Context, Pipeline};
///
/// let ctx = Context::new();
///
/// Pipeline::new(&ctx, "canonicalize{max-iterations=3},cse")?;
/// assert!(Pipeline::new(&ctx, "nonsense").is_err());
/// # Ok::<_, llvr_core::Error>(())
/// ```
///
/// The passes of a dialect need its feature, and those that convert it to LLVM also need
/// `llvm`. A pipeline that is used again starts faster than a new one.
pub struct Pipeline<'c> {
    raw: MlirPassManager,
    ctx: &'c Context,
}

impl<'c> Pipeline<'c> {
    /// Reads a pipeline.
    ///
    /// # Errors
    ///
    /// Fails if the text is invalid, or names a pass that does not exist.
    pub fn new(ctx: &'c Context, text: &str) -> Result<Self> {
        setup::passes();

        // SAFETY: the context is valid; the result is owned.
        let raw = unsafe { mlirPassManagerCreate(ctx.as_raw()) };
        let pipe = Self { raw, ctx };
        let mut msg = String::new();

        extern "C" fn collect(part: MlirStringRef, data: *mut std::ffi::c_void) {
            // SAFETY: `data` is the string above, which only this call uses.
            unsafe { &mut *data.cast::<String>() }.push_str(part.text());
        }

        // SAFETY: the string outlives the call.
        let done = unsafe {
            mlirOpPassManagerAddPipeline(
                mlirPassManagerGetAsOpPassManager(raw),
                MlirStringRef::new(text),
                collect,
                (&raw mut msg).cast(),
            )
        };

        if done.value == 0 {
            return Err(Error::new(msg.trim_end()));
        }

        Ok(pipe)
    }

    /// Turns the check after each pass on or off. It is on at first, and finds mistakes
    /// of a pass where they happen.
    pub fn verify(&mut self, on: bool) {
        // SAFETY: the pipeline is valid.
        unsafe { mlirPassManagerEnableVerifier(self.raw, on) }
    }

    /// Runs the passes on a module.
    ///
    /// Passes delete and replace operations, so this ends every borrow of the module.
    ///
    /// # Errors
    ///
    /// Fails if a pass does, or leaves an invalid module. The module then stays as it
    /// was at that moment.
    ///
    /// # Panics
    ///
    /// Panics if the module belongs to another context.
    #[track_caller]
    pub fn run(&self, module: &mut Module<'_>) -> Result<()> {
        assert!(
            module.ctx().as_raw() == self.ctx.as_raw(),
            "the module belongs to another context"
        );

        // SAFETY: the pipeline and the module are valid, and no handle to the contents
        // exists.
        catch(self.ctx.as_raw(), || unsafe {
            let done = mlirPassManagerRunOnOp(self.raw, mlirModuleGetOperation(module.as_raw()));

            (done.value != 0).then_some(())
        })
    }
}

impl Drop for Pipeline<'_> {
    fn drop(&mut self) {
        // SAFETY: the pipeline is owned.
        unsafe { mlirPassManagerDestroy(self.raw) }
    }
}

impl fmt::Display for Pipeline<'_> {
    /// Writes the passes with all their options.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // SAFETY: the pipeline is valid.
        crate::handle::print(f, |call, data| unsafe {
            mlirPrintPassPipeline(mlirPassManagerGetAsOpPassManager(self.raw), call, data)
        })
    }
}

impl fmt::Debug for Pipeline<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
