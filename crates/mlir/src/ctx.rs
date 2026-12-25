//! The context.

use std::{ffi::c_void, fmt};

use crate::{Diagnostic, setup, sys::*};

type Handler = dyn FnMut(Diagnostic<'_>) + Send;

/// Owns the types and attributes shared by a set of modules, and the dialects.
///
/// It has the dialects of the enabled features. A context may move between threads,
/// but must not be shared. MLIR uses threads of its own only after
/// [`Context::use_threads`].
///
/// ```
/// use llvr_mlir::Context;
///
/// let ctx = Context::new();
///
/// assert_eq!(ctx.f32().vector(&[8]), ctx.parse_type("vector<8xf32>")?);
/// # Ok::<_, llvr_core::Error>(())
/// ```
pub struct Context {
    raw: MlirContext,
}

// SAFETY: a context has no thread affinity. It is `!Sync`, and every handle derived
// from it borrows it and is `!Send`, so moving it moves all access.
unsafe impl Send for Context {}

impl Context {
    /// Creates a context, and loads the dialects of the enabled features.
    pub fn new() -> Self {
        // SAFETY: always valid; the result is owned.
        let raw = unsafe { mlirContextCreateWithThreading(false) };
        setup::dialects(raw);

        Self { raw }
    }

    /// Takes ownership of a raw context, and changes nothing in it.
    ///
    /// # Contract
    ///
    /// `raw` must be a valid context that nothing else destroys or uses from another
    /// thread.
    pub fn from_raw(raw: MlirContext) -> Self {
        Self { raw }
    }

    /// Releases ownership of the raw context.
    pub fn into_raw(self) -> MlirContext {
        let raw = self.raw;
        std::mem::forget(self);

        raw
    }

    /// Returns the raw context.
    #[inline]
    pub fn as_raw(&self) -> MlirContext {
        self.raw
    }

    /// Lets passes run on several functions at once, with a pool of threads.
    ///
    /// Starting it costs more than the passes save for small modules.
    pub fn use_threads(&mut self, on: bool) {
        // SAFETY: nothing else uses the context during the call.
        unsafe { mlirContextEnableMultithreading(self.raw, on) }
    }

    /// Accepts operations, types and attributes of dialects that are not loaded.
    pub fn allow_unregistered(&self, on: bool) {
        // SAFETY: plain setter.
        unsafe { mlirContextSetAllowUnregisteredDialects(self.raw, on) }
    }

    /// Reports whether a loaded dialect defines an operation such as `"arith.addf"`.
    pub fn has_op(&self, name: &str) -> bool {
        // SAFETY: the context is valid.
        unsafe { mlirContextIsRegisteredOperation(self.raw, MlirStringRef::new(name)) }
    }

    /// Installs a handler for what no call returns as an error, such as warnings and
    /// remarks. The last one that is installed receives them.
    ///
    /// A panic in the handler aborts the process.
    pub fn on_diagnostic(&mut self, f: impl FnMut(Diagnostic<'_>) + Send + 'static) {
        extern "C" fn call(raw: MlirDiagnostic, data: *mut c_void) -> MlirLogicalResult {
            // SAFETY: `data` is the boxed handler, which lives as long as it is
            // installed. MLIR reports one diagnostic at a time.
            let f = unsafe { &mut *data.cast::<Box<Handler>>() };
            f(Diagnostic::from_raw(raw));

            MlirLogicalResult { value: 1 }
        }

        extern "C" fn delete(data: *mut c_void) {
            // SAFETY: MLIR calls this once, when it drops the handler.
            drop(unsafe { Box::from_raw(data.cast::<Box<Handler>>()) });
        }

        let handler: Box<Box<Handler>> = Box::new(Box::new(f));
        let data = Box::into_raw(handler).cast();

        // SAFETY: `delete` frees the handler together with the context.
        unsafe { mlirContextAttachDiagnosticHandler(self.raw, call, data, Some(delete)) };
    }
}

impl Default for Context {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the context is owned, and every borrower is gone.
        unsafe { mlirContextDestroy(self.raw) }
    }
}

impl fmt::Debug for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Context({:p})", self.raw.ptr)
    }
}
