//! Legacy pass managers.
//!
//! They only run code generation passes. Optimization uses
//! [`Module::run`](crate::Module::run).

use std::fmt;
use std::marker::PhantomData;

use llvm_sys::core::*;
use llvm_sys::prelude::*;
use llvm_sys::target::{LLVMAddTargetLibraryInfo, LLVMTargetLibraryInfoRef};
use llvm_sys::target_machine::LLVMAddAnalysisPasses;

use crate::err::{Error, Result};
use crate::module::Module;
use crate::target::Machine;

/// Runs legacy passes over whole modules.
///
/// The type parameter borrows the machine whose passes were added.
pub struct PassManager<'t> {
    raw: LLVMPassManagerRef,
    life: PhantomData<&'t Machine>,
}

impl<'t> PassManager<'t> {
    /// Creates an empty manager.
    pub fn new() -> Self {
        // SAFETY: the result is owned.
        let raw = unsafe { LLVMCreatePassManager() };

        Self {
            raw,
            life: PhantomData,
        }
    }

    /// Returns the raw manager.
    pub fn as_raw(&self) -> LLVMPassManagerRef {
        self.raw
    }

    /// Adds the analysis passes of a target.
    pub fn add_analysis(&mut self, machine: &'t Machine) {
        // SAFETY: the machine outlives the manager.
        unsafe { LLVMAddAnalysisPasses(machine.as_raw(), self.raw) }
    }

    /// Adds information about the libraries of a target.
    ///
    /// # Safety
    ///
    /// `info` must be valid. LLVM-C cannot create one.
    pub unsafe fn add_library_info(&mut self, info: LLVMTargetLibraryInfoRef) {
        // SAFETY: guaranteed by the caller.
        unsafe { LLVMAddTargetLibraryInfo(info, self.raw) }
    }

    /// Runs the passes and reports whether they changed the module.
    pub fn run(&mut self, module: &mut Module<'_>) -> bool {
        // SAFETY: both are valid, and no handle to the contents exists.
        unsafe { LLVMRunPassManager(self.raw, module.as_raw()) != 0 }
    }
}

impl Default for PassManager<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for PassManager<'_> {
    fn drop(&mut self) {
        // SAFETY: the manager is owned.
        unsafe { LLVMDisposePassManager(self.raw) }
    }
}

impl fmt::Debug for PassManager<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PassManager({:p})", self.raw)
    }
}

/// Runs legacy passes over single functions of one module.
pub struct FuncPassManager<'a, 'c> {
    inner: PassManager<'a>,
    module: &'a mut Module<'c>,
}

impl<'a, 'c> FuncPassManager<'a, 'c> {
    /// Creates an empty manager that borrows the module.
    pub fn new(module: &'a mut Module<'c>) -> Self {
        // SAFETY: the module outlives the manager, and the result is owned.
        let raw = unsafe { LLVMCreateFunctionPassManagerForModule(module.as_raw()) };

        Self {
            inner: PassManager {
                raw,
                life: PhantomData,
            },
            module,
        }
    }

    /// Adds the analysis passes of a target.
    pub fn add_analysis(&mut self, machine: &'a Machine) {
        self.inner.add_analysis(machine);
    }

    /// Returns the module between runs.
    pub fn module(&self) -> &Module<'c> {
        self.module
    }

    /// Runs the initialization of every pass.
    pub fn init(&mut self) -> bool {
        // SAFETY: the manager is valid.
        unsafe { LLVMInitializeFunctionPassManager(self.inner.raw) != 0 }
    }

    /// Runs the passes on a definition and reports whether they changed it.
    ///
    /// # Errors
    ///
    /// Fails if the module has no such definition.
    pub fn run(&mut self, func: &str) -> Result<bool> {
        let raw = self
            .module
            .func(func)
            .filter(|f| !f.is_decl())
            .ok_or_else(|| Error::new(format!("no definition of `{func}`")))?
            .as_raw();

        // SAFETY: the function belongs to the module, which is borrowed mutably.
        Ok(unsafe { LLVMRunFunctionPassManager(self.inner.raw, raw) != 0 })
    }

    /// Runs the finalization of every pass.
    pub fn finish(&mut self) -> bool {
        // SAFETY: the manager is valid.
        unsafe { LLVMFinalizeFunctionPassManager(self.inner.raw) != 0 }
    }
}

impl fmt::Debug for FuncPassManager<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FuncPassManager({:?})", self.module)
    }
}
