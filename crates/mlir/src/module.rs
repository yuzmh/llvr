//! Modules.

use std::{fmt, path::Path};

use llvr_core::{Result, raw::with_cstr};

use crate::{Block, Context, Op, diag::catch, sys::*};

/// The operation that holds all others, `builtin.module`.
///
/// Adding operations takes `&Module`, since it never invalidates a handle. What may
/// delete them, such as a [`Pipeline`](crate::Pipeline), takes `&mut Module`, which
/// ends every borrow.
///
/// `Display` writes the text that [`Module::parse`] reads.
///
/// ```
/// use llvr_mlir::{Context, Module};
///
/// let ctx = Context::new();
/// let module = Module::parse(&ctx, "module attributes {test.x = 7 : i32} {}")?;
///
/// assert_eq!(module.op().attr("test.x").unwrap().as_int(), Some(7));
/// # Ok::<_, llvr_core::Error>(())
/// ```
pub struct Module<'c> {
    raw: MlirModule,
    ctx: &'c Context,
}

impl<'c> Module<'c> {
    /// Creates an empty module.
    pub fn new(ctx: &'c Context) -> Self {
        // SAFETY: the location is valid; the result is owned.
        Self::from_raw(ctx, unsafe {
            mlirModuleCreateEmpty(ctx.unknown().as_raw())
        })
    }

    /// Reads a module in the syntax of MLIR, and verifies it.
    ///
    /// # Errors
    ///
    /// Fails if the text is not a valid module.
    pub fn parse(ctx: &'c Context, text: &str) -> Result<Self> {
        // SAFETY: the context is valid, and a NUL follows the text.
        Self::read(ctx, || {
            with_cstr(text, |data| unsafe {
                let length = text.len();
                mlirModuleCreateParse(ctx.as_raw(), MlirStringRef { data, length })
            })
        })
    }

    /// Reads a module from a file, which its locations name.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be read, or is not a valid module.
    pub fn open(ctx: &'c Context, path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_string_lossy();

        // SAFETY: the context is valid.
        Self::read(ctx, || unsafe {
            mlirModuleCreateParseFromFile(ctx.as_raw(), MlirStringRef::new(&path))
        })
    }

    fn read(ctx: &'c Context, f: impl FnOnce() -> MlirModule) -> Result<Self> {
        catch(ctx.as_raw(), || {
            let raw = f();

            (!raw.ptr.is_null()).then(|| Self::from_raw(ctx, raw))
        })
    }

    /// Takes ownership of a raw module.
    ///
    /// # Contract
    ///
    /// `raw` must be a valid module of the context that nothing else destroys.
    pub fn from_raw(ctx: &'c Context, raw: MlirModule) -> Self {
        Self { raw, ctx }
    }

    /// Releases ownership of the raw module.
    pub fn into_raw(self) -> MlirModule {
        let raw = self.raw;
        std::mem::forget(self);

        raw
    }

    /// Returns the raw module.
    pub fn as_raw(&self) -> MlirModule {
        self.raw
    }

    /// Returns the context.
    pub fn ctx(&self) -> &'c Context {
        self.ctx
    }

    /// Returns the module as an operation, to verify it, walk it, or find a function.
    pub fn op(&self) -> Op<'_> {
        // SAFETY: the module is valid.
        unsafe { Op::from_raw(mlirModuleGetOperation(self.raw)) }
    }

    /// Returns the block of the module.
    pub fn body(&self) -> Block<'_> {
        // SAFETY: the module is valid.
        unsafe { Block::from_raw(mlirModuleGetBody(self.raw)) }
    }

    /// Translates the module into one of LLVM, in any context.
    ///
    /// # Errors
    ///
    /// Fails if it contains anything but functions and globals of `llvm`, or of a
    /// dialect with intrinsics. A [`Pipeline`](crate::Pipeline) converts the others.
    #[cfg(feature = "llvm")]
    pub fn to_llvm<'l>(&self, ctx: &'l llvr_core::Context) -> Result<llvr_core::Module<'l>> {
        self.op().to_llvm(ctx)
    }
}

impl Clone for Module<'_> {
    /// Copies the module within its context.
    fn clone(&self) -> Self {
        // SAFETY: the copy of a module is one, and owned.
        Self::from_raw(self.ctx, unsafe {
            mlirModuleFromOperation(mlirOperationClone(mlirModuleGetOperation(self.raw)))
        })
    }
}

impl Drop for Module<'_> {
    fn drop(&mut self) {
        // SAFETY: the module is owned, and every borrower is gone.
        unsafe { mlirModuleDestroy(self.raw) }
    }
}

impl fmt::Display for Module<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.op().fmt(f)
    }
}

impl fmt::Debug for Module<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.op().fmt(f)
    }
}
