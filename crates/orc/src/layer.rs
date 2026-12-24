//! Layers that link objects.

use std::{ffi::c_void, fmt, marker::PhantomData, mem::ManuallyDrop};

use llvm_sys::orc2::{ee::*, *};
use llvr_core::{Error, Result};
use llvr_exec::{JitListener, MemoryManager, memory};

use crate::{LLJIT, Session};

/// Links objects into memory. [`LLJITBuilder::layer`](crate::LLJITBuilder::layer)
/// selects one.
pub struct Layer<'j> {
    raw: LLVMOrcObjectLayerRef,
    dyld: bool,
    life: PhantomData<&'j LLJIT>,
}

impl<'j> Layer<'j> {
    unsafe fn from_parts(raw: LLVMOrcObjectLayerRef, dyld: bool) -> Self {
        Self {
            raw,
            dyld,
            life: PhantomData,
        }
    }

    /// Links with JITLink into this process.
    ///
    /// JITLink does not support every target of LLVM: it cannot link objects of
    /// Windows on ARM.
    ///
    /// # Errors
    ///
    /// Fails if the page size is unknown.
    pub fn link(session: Session<'j>) -> Result<Self> {
        let mut raw = std::ptr::null_mut();

        // SAFETY: the session is valid. LLVM sets the result on success.
        unsafe {
            Error::check(LLVMOrcCreateObjectLinkingLayerWithInProcessMemoryManager(
                &mut raw,
                session.as_raw(),
            ))?;

            Ok(Self::from_parts(raw, false))
        }
    }

    /// Links with RuntimeDyld.
    ///
    /// `reserve` allocates all sections of an object together, which keeps them
    /// close to each other.
    pub fn dyld(session: Session<'j>, reserve: bool) -> Self {
        // SAFETY: the session is valid.
        unsafe {
            let raw = if reserve {
                LLVMOrcCreateRTDyldObjectLinkingLayerWithSectionMemoryManagerReserveAlloc(
                    session.as_raw(),
                    1,
                )
            } else {
                LLVMOrcCreateRTDyldObjectLinkingLayerWithSectionMemoryManager(session.as_raw())
            };

            Self::from_parts(raw, true)
        }
    }

    /// Links with RuntimeDyld into memory that managers allocate.
    ///
    /// The function makes one manager for each object.
    pub fn dyld_with<F, M>(session: Session<'j>, f: F) -> Self
    where
        F: Fn() -> M + Send + Sync + 'static,
        M: MemoryManager,
    {
        extern "C" fn create<F: Fn() -> M, M: MemoryManager>(data: *mut c_void) -> *mut c_void {
            // SAFETY: the function is alive until `end`.
            let f = unsafe { &*data.cast::<F>() };

            memory::into_raw(f())
        }

        extern "C" fn end<F>(data: *mut c_void) {
            // SAFETY: LLVM calls this once, after the last use.
            drop(unsafe { Box::from_raw(data.cast::<F>()) });
        }

        let f = Box::into_raw(Box::new(f));

        // SAFETY: the callbacks match the state that they receive, and LLVM
        // releases the function and every manager.
        unsafe {
            let calls = memory::callbacks();
            let raw = LLVMOrcCreateRTDyldObjectLinkingLayerWithMCJITMemoryManagerLikeCallbacks(
                session.as_raw(),
                f.cast(),
                create::<F, M>,
                end::<F>,
                calls.code,
                calls.data,
                calls.finalize,
                Some(calls.destroy),
            );

            Self::from_parts(raw, true)
        }
    }

    /// Reports linked code to a debugger or profiler.
    ///
    /// # Errors
    ///
    /// Fails unless the layer uses RuntimeDyld.
    pub fn listen(&mut self, listener: JitListener) -> Result<()> {
        if !self.dyld {
            return Err(Error::new("only RuntimeDyld layers have listeners"));
        }

        // SAFETY: the layer has the required type, and listeners live forever.
        unsafe {
            LLVMOrcRTDyldObjectLinkingLayerRegisterJITEventListener(self.raw, listener.as_raw())
        }

        Ok(())
    }

    /// Returns the raw layer.
    pub fn as_raw(&self) -> LLVMOrcObjectLayerRef {
        self.raw
    }

    pub(super) fn into_raw(self) -> LLVMOrcObjectLayerRef {
        ManuallyDrop::new(self).raw
    }
}

impl Drop for Layer<'_> {
    fn drop(&mut self) {
        // SAFETY: the layer is owned.
        unsafe { LLVMOrcDisposeObjectLayer(self.raw) }
    }
}

impl fmt::Debug for Layer<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Layer({:p})", self.raw)
    }
}
