//! Modules that a JIT may compile on any thread.

use std::ffi::c_void;
use std::fmt;
use std::mem::ManuallyDrop;
use std::ops::Deref;

use llvm_sys::error::LLVMErrorRef;
use llvm_sys::orc2::*;
use llvm_sys::prelude::*;

use crate::ctx::Context;
use crate::err::{Error, Result};
use crate::module::Module;
use crate::pass::PassOpts;
use crate::target::Machine;

/// A module that owns its context, or shares it behind a lock.
pub struct SafeModule(LLVMOrcThreadSafeModuleRef);

// SAFETY: every access locks the context, which nothing else refers to.
unsafe impl Send for SafeModule {}
// SAFETY: as above.
unsafe impl Sync for SafeModule {}

impl SafeModule {
    /// Moves a context with one module.
    ///
    /// The function gets the context by reference, so the module it returns is
    /// the only thing that can leave it.
    ///
    /// # Errors
    ///
    /// Fails if the function does, or returns a module of another context.
    pub fn new(
        ctx: Context,
        f: impl for<'c> FnOnce(&'c Context) -> Result<Module<'c>>,
    ) -> Result<Self> {
        let mut all = Self::group(ctx, |ctx| Ok(vec![f(ctx)?]))?;

        all.pop().ok_or_else(|| Error::new("no module"))
    }

    /// Moves a context with several modules, which are never compiled at the
    /// same time.
    ///
    /// # Errors
    ///
    /// Fails if the function does, or returns a module of another context.
    pub fn group(
        ctx: Context,
        f: impl for<'c> FnOnce(&'c Context) -> Result<Vec<Module<'c>>>,
    ) -> Result<Vec<Self>> {
        let modules = f(&ctx)?;

        if modules.iter().any(|m| m.raw_ctx() != ctx.as_raw()) {
            return Err(Error::new("a module belongs to another context"));
        }

        let modules: Vec<LLVMModuleRef> = modules.into_iter().map(Module::into_raw).collect();

        // SAFETY: the context is owned, and nothing borrows it any more. LLVM
        // shares it between the modules, so this reference can go.
        unsafe {
            let shared = LLVMOrcCreateNewThreadSafeContextFromLLVMContext(ctx.into_raw());
            let out = modules
                .into_iter()
                .map(|m| Self(LLVMOrcCreateNewThreadSafeModule(m, shared)))
                .collect();
            LLVMOrcDisposeThreadSafeContext(shared);

            Ok(out)
        }
    }

    /// Copies a module into a new context.
    ///
    /// # Errors
    ///
    /// Fails if the copy cannot be read.
    pub fn copy(module: &Module<'_>) -> Result<Self> {
        let bitcode = module.bitcode();

        Self::new(Context::new(), |ctx| Module::from_bitcode(ctx, &bitcode))
    }

    /// Takes ownership of a raw module.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid module that nothing else disposes, and whose
    /// context is only used through it.
    pub unsafe fn from_raw(raw: LLVMOrcThreadSafeModuleRef) -> Self {
        Self(raw)
    }

    /// Releases ownership of the raw module.
    pub fn into_raw(self) -> LLVMOrcThreadSafeModuleRef {
        ManuallyDrop::new(self).0
    }

    /// Returns the raw module.
    pub fn as_raw(&self) -> LLVMOrcThreadSafeModuleRef {
        self.0
    }

    /// Locks the context and accesses the module.
    ///
    /// # Errors
    ///
    /// Fails if the function does.
    pub fn with<R>(&self, f: impl FnOnce(&mut Locked<'_>) -> Result<R>) -> Result<R> {
        struct Call<F, R> {
            f: Option<F>,
            out: Option<Result<R>>,
        }

        extern "C" fn call<F, R>(data: *mut c_void, module: LLVMModuleRef) -> LLVMErrorRef
        where
            F: FnOnce(&mut Locked<'_>) -> Result<R>,
        {
            // SAFETY: LLVM calls this once, while the caller waits. The module is
            // borrowed, so it is not dropped.
            unsafe {
                let state = &mut *data.cast::<Call<F, R>>();
                let mut locked = Locked(ManuallyDrop::new(Module::from_raw(module)));
                state.out = state.f.take().map(|f| f(&mut locked));
            }

            std::ptr::null_mut()
        }

        fn run<F, R>(module: LLVMOrcThreadSafeModuleRef, f: F) -> Result<R>
        where
            F: FnOnce(&mut Locked<'_>) -> Result<R>,
        {
            let mut state = Call {
                f: Some(f),
                out: None,
            };

            // SAFETY: the state outlives the call.
            unsafe {
                Error::check(LLVMOrcThreadSafeModuleWithModuleDo(
                    module,
                    call::<F, R>,
                    (&raw mut state).cast(),
                ))?;
            }

            state
                .out
                .unwrap_or_else(|| Err(Error::new("LLVM did not access the module")))
        }

        run(self.0, f)
    }
}

impl Drop for SafeModule {
    fn drop(&mut self) {
        // SAFETY: the module is owned.
        unsafe { LLVMOrcDisposeThreadSafeModule(self.0) }
    }
}

impl fmt::Debug for SafeModule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SafeModule({:p})", self.0)
    }
}

/// A module whose context is locked. It dereferences to [`Module`].
pub struct Locked<'a>(ManuallyDrop<Module<'a>>);

impl<'a> Locked<'a> {
    /// Runs a pass pipeline, as [`Module::run`] does.
    ///
    /// # Errors
    ///
    /// Fails if the pipeline is invalid.
    pub fn run(
        &mut self,
        passes: impl AsRef<str>,
        machine: Option<&Machine>,
        opts: &PassOpts,
    ) -> Result<()> {
        self.0.run(passes, machine, opts)
    }

    /// Accesses the module mutably.
    ///
    /// # Safety
    ///
    /// The module must not be replaced or swapped with another one, because the
    /// lock refers to it.
    pub unsafe fn as_mut(&mut self) -> &mut Module<'a> {
        &mut self.0
    }
}

impl<'a> Deref for Locked<'a> {
    type Target = Module<'a>;

    fn deref(&self) -> &Module<'a> {
        &self.0
    }
}

impl fmt::Debug for Locked<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.0, f)
    }
}
