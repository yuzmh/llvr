//! Functions that are compiled by their first call.

use std::fmt;
use std::sync::PoisonError;

use llvm_sys::orc2::*;
use llvr_core::raw::with_cstr;
use llvr_core::{Error, Result};

use crate::{Dylib, LLJIT, Name, SymbolFlags, Unit};

/// Owns the trampolines and stubs. The JIT keeps it until its code is unused.
pub struct Parts {
    calls: LLVMOrcLazyCallThroughManagerRef,
    stubs: LLVMOrcIndirectStubsManagerRef,
}

// SAFETY: both managers lock themselves.
unsafe impl Send for Parts {}
// SAFETY: as above.
unsafe impl Sync for Parts {}

impl Drop for Parts {
    fn drop(&mut self) {
        // SAFETY: both managers are owned, and no code that uses them runs.
        unsafe {
            LLVMOrcDisposeIndirectStubsManager(self.stubs);
            LLVMOrcDisposeLazyCallThroughManager(self.calls);
        }
    }
}

/// Creates functions that compile their target when they are first called.
#[derive(Clone, Copy)]
pub struct Lazy<'j> {
    jit: &'j LLJIT,
    calls: LLVMOrcLazyCallThroughManagerRef,
    stubs: LLVMOrcIndirectStubsManagerRef,
}

impl<'j> Lazy<'j> {
    /// Creates the stubs for a JIT, which keeps them.
    ///
    /// Calls whose target cannot be compiled jump to `failed`, which must not
    /// return. Without it they jump to address zero.
    ///
    /// # Errors
    ///
    /// Fails if LLVM does not support the target.
    pub fn new(jit: &'j LLJIT, failed: Option<extern "C" fn() -> !>) -> Result<Self> {
        let addr = failed.map_or(0, |f| f as usize as u64);
        let mut calls = std::ptr::null_mut();

        // SAFETY: LLVM sets the result on success. The stubs support every target
        // that the trampolines do.
        let stubs = with_cstr(jit.triple(), |p| unsafe {
            Error::check(LLVMOrcCreateLocalLazyCallThroughManager(
                p,
                jit.session().as_raw(),
                addr,
                &mut calls,
            ))?;

            Ok(LLVMOrcCreateLocalIndirectStubsManager(p))
        })?;

        jit.lazy
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Parts { calls, stubs });

        Ok(Self { jit, calls, stubs })
    }

    /// Defines aliases of functions in a library.
    ///
    /// Each entry holds the alias, the function and the linkage of the alias.
    /// Looking up the alias does not compile the function; calling it does.
    #[track_caller]
    pub fn reexport(
        self,
        from: Dylib<'j>,
        aliases: Vec<(Name<'j>, Name<'j>, SymbolFlags)>,
    ) -> Unit<'j> {
        from.expect_jit(self.jit);

        let session = self.jit.session().as_raw();
        let mut raw: Vec<_> = aliases
            .into_iter()
            .map(|(alias, name, flags)| LLVMOrcCSymbolAliasMapPair {
                Name: alias.expect(session),
                Entry: LLVMOrcCSymbolAliasMapEntry {
                    Name: name.expect(session),
                    Flags: (flags | SymbolFlags::CALLABLE).raw(),
                },
            })
            .collect();
        let names = raw.iter().map(|p| p.Name).collect();

        // SAFETY: the JIT keeps both managers. LLVM takes the retained names, but
        // copies the array.
        unsafe {
            let unit = LLVMOrcLazyReexports(
                self.calls,
                self.stubs,
                from.as_raw(),
                raw.as_mut_ptr(),
                raw.len(),
            );

            Unit::from_parts(unit, self.jit, names)
        }
    }
}

impl fmt::Debug for Lazy<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Lazy({:p})", self.calls)
    }
}
