//! Configuration of a JIT.

use std::ffi::{c_char, c_void};
use std::fmt;
use std::mem::ManuallyDrop;

use llvm_sys::orc2::lljit::*;
use llvm_sys::orc2::*;
use llvr_core::raw::{ctext, with_cstr};
use llvr_core::{Error, Message, Result};
use llvr_target::{Target, TargetMachine};

use crate::{LLJIT, Layer, Session};

/// Describes the machine that a [`LLJIT`] compiles for.
pub struct MachineBuilder(LLVMOrcJITTargetMachineBuilderRef);

impl MachineBuilder {
    /// Describes the host.
    ///
    /// # Errors
    ///
    /// Fails if LLVM does not support the host.
    pub fn host() -> Result<Self> {
        Target::init_native()?;
        let mut raw = std::ptr::null_mut();

        // SAFETY: LLVM sets the result on success.
        unsafe { Error::check(LLVMOrcJITTargetMachineBuilderDetectHost(&mut raw))? };

        Ok(Self(raw))
    }

    /// Returns the target triple.
    pub fn triple(&self) -> Message {
        // SAFETY: the builder is valid, and the string is owned.
        unsafe { Message::from_raw(LLVMOrcJITTargetMachineBuilderGetTargetTriple(self.0)) }
    }

    /// Sets the target triple.
    pub fn set_triple(&mut self, triple: &str) {
        // SAFETY: LLVM copies the string.
        with_cstr(triple, |p| unsafe {
            LLVMOrcJITTargetMachineBuilderSetTargetTriple(self.0, p)
        })
    }

    fn into_raw(self) -> LLVMOrcJITTargetMachineBuilderRef {
        ManuallyDrop::new(self).0
    }
}

impl From<TargetMachine> for MachineBuilder {
    fn from(machine: TargetMachine) -> Self {
        // SAFETY: LLVM takes ownership of the machine.
        Self(unsafe { LLVMOrcJITTargetMachineBuilderCreateFromTargetMachine(machine.into_raw()) })
    }
}

impl Drop for MachineBuilder {
    fn drop(&mut self) {
        // SAFETY: the builder is owned.
        unsafe { LLVMOrcDisposeJITTargetMachineBuilder(self.0) }
    }
}

impl fmt::Debug for MachineBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MachineBuilder({:?})", &*self.triple())
    }
}

type LayerFn = Box<dyn for<'s> Fn(Session<'s>, &str) -> Layer<'s>>;

/// Configures a [`LLJIT`].
#[derive(Default)]
pub struct LLJITBuilder {
    machine: Option<MachineBuilder>,
    layer: Option<LayerFn>,
}

impl LLJITBuilder {
    /// Compiles for a machine instead of the host.
    pub fn machine(mut self, machine: impl Into<MachineBuilder>) -> Self {
        self.machine = Some(machine.into());

        self
    }

    /// Links objects with a layer made for the session and target triple.
    pub fn layer(mut self, f: impl for<'s> Fn(Session<'s>, &str) -> Layer<'s> + 'static) -> Self {
        self.layer = Some(Box::new(f));

        self
    }

    /// Creates the JIT.
    ///
    /// # Errors
    ///
    /// Fails if LLVM does not support the machine.
    pub fn build(self) -> Result<LLJIT> {
        extern "C" fn create(
            data: *mut c_void,
            session: LLVMOrcExecutionSessionRef,
            triple: *const c_char,
        ) -> LLVMOrcObjectLayerRef {
            // SAFETY: the function outlives `LLVMOrcCreateLLJIT`, the only caller,
            // and the session and triple are valid during the call.
            unsafe {
                let f = &*data.cast::<LayerFn>();
                f(Session::from_raw(session), ctext(triple)).into_raw()
            }
        }

        Target::init_native()?;
        let mut raw = std::ptr::null_mut();

        // SAFETY: LLVM takes ownership of the builder and the machine, and only
        // calls the layer function before it returns.
        unsafe {
            let builder = LLVMOrcCreateLLJITBuilder();

            if let Some(machine) = self.machine {
                LLVMOrcLLJITBuilderSetJITTargetMachineBuilder(builder, machine.into_raw());
            }

            if let Some(f) = &self.layer {
                let data = (&raw const *f).cast_mut().cast();
                LLVMOrcLLJITBuilderSetObjectLinkingLayerCreator(builder, create, data);
            }

            Error::check(LLVMOrcCreateLLJIT(&mut raw, builder))?;
        }

        // SAFETY: the JIT is owned.
        Ok(unsafe { LLJIT::from_raw(raw) })
    }
}

impl fmt::Debug for LLJITBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LLJITBuilder")
            .field("machine", &self.machine)
            .finish_non_exhaustive()
    }
}
