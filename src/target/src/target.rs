//! Registered targets.

use std::fmt;
use std::sync::{Mutex, Once, OnceLock, PoisonError};

use llvm_sys::target::*;
use llvm_sys::target_machine::*;
use llvr_core::raw::{ctext, fail, with_cstr};
use llvr_core::{Error, Message, Result};

/// A registered target.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Target {
    raw: LLVMTargetRef,
}

// SAFETY: targets are immutable once their initialization has completed, which
// happens before a `Target` can be obtained.
unsafe impl Send for Target {}
// SAFETY: as above.
unsafe impl Sync for Target {}

include!(concat!(env!("OUT_DIR"), "/targets.rs"));

/// Serializes changes of the global registry.
static REGISTRY: Mutex<()> = Mutex::new(());

impl Target {
    /// Registers every target built into LLVM. Later calls do nothing.
    ///
    /// LLVM reads its registry without a lock, so call this before other threads
    /// use LLVM.
    pub fn init_all() {
        static ONCE: Once = Once::new();

        ONCE.call_once(|| {
            let _lock = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);

            // SAFETY: the lock serializes the registration.
            unsafe {
                LLVM_InitializeAllTargetInfos();
                LLVM_InitializeAllTargets();
                LLVM_InitializeAllTargetMCs();
                LLVM_InitializeAllAsmPrinters();
                LLVM_InitializeAllAsmParsers();
                LLVM_InitializeAllDisassemblers();
            }
        });
    }

    /// Returns the names of the targets built into LLVM, such as `X86`.
    pub fn built() -> impl Iterator<Item = &'static str> {
        TARGETS.iter().map(|(name, _)| *name)
    }

    /// Registers one target by a name from [`Target::built`].
    ///
    /// As for [`Target::init_all`], call this before other threads use LLVM.
    ///
    /// # Errors
    ///
    /// Fails if LLVM was built without the target.
    pub fn init(name: &str) -> Result<()> {
        let (_, funcs) = TARGETS
            .iter()
            .find(|(n, _)| *n == name)
            .ok_or_else(|| Error::new(format!("LLVM was built without the target `{name}`")))?;
        let _lock = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);

        for f in *funcs {
            // SAFETY: the lock serializes the registration, which LLVM may repeat.
            unsafe { f() }
        }

        Ok(())
    }

    /// Registers the target of the host. Later calls do nothing.
    ///
    /// # Errors
    ///
    /// Fails if LLVM was built without the host target.
    pub fn init_native() -> Result<()> {
        static OK: OnceLock<bool> = OnceLock::new();

        let ok = *OK.get_or_init(|| {
            let _lock = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);

            // SAFETY: the lock serializes the registration.
            unsafe {
                LLVM_InitializeNativeTarget() == 0
                    && LLVM_InitializeNativeAsmPrinter() == 0
                    && LLVM_InitializeNativeAsmParser() == 0
                    && LLVM_InitializeNativeDisassembler() == 0
            }
        });

        if !ok {
            return Err(Error::new("LLVM has no native target"));
        }

        Ok(())
    }

    /// Looks up a target by name, such as `"x86-64"`.
    pub fn by_name(name: &str) -> Option<Self> {
        // SAFETY: the result is null if there is no such target.
        let raw = with_cstr(name, |p| unsafe { LLVMGetTargetFromName(p) });

        (!raw.is_null()).then_some(Self { raw })
    }

    /// Looks up the target of a triple.
    ///
    /// # Errors
    ///
    /// Fails if the target is unknown or not registered.
    pub fn from_triple(triple: &str) -> Result<Self> {
        let (mut raw, mut msg) = (std::ptr::null_mut(), std::ptr::null_mut());

        // SAFETY: the out-parameters are valid; the message is owned on failure.
        with_cstr(triple, |p| unsafe {
            if LLVMGetTargetFromTriple(p, &mut raw, &mut msg) != 0 {
                return Err(fail(msg));
            }

            Ok(Self { raw })
        })
    }

    /// Iterates over the registered targets.
    pub fn all() -> impl Iterator<Item = Self> {
        // SAFETY: the list is immutable once registered; null ends it.
        let first = unsafe { LLVMGetFirstTarget() };

        std::iter::successors((!first.is_null()).then_some(Self { raw: first }), |t| {
            let raw = unsafe { LLVMGetNextTarget(t.raw) };
            (!raw.is_null()).then_some(Self { raw })
        })
    }

    /// Wraps a raw target.
    ///
    /// # Safety
    ///
    /// `raw` must be a registered target.
    pub unsafe fn from_raw(raw: LLVMTargetRef) -> Self {
        Self { raw }
    }

    /// Returns the raw target.
    pub fn as_raw(self) -> LLVMTargetRef {
        self.raw
    }

    /// Returns the name.
    pub fn name(self) -> &'static str {
        // SAFETY: the string is static.
        unsafe { ctext(LLVMGetTargetName(self.raw)) }
    }

    /// Returns the description.
    pub fn description(self) -> &'static str {
        // SAFETY: the string is static.
        unsafe { ctext(LLVMGetTargetDescription(self.raw)) }
    }

    /// Reports whether the target supports just-in-time compilation.
    pub fn has_jit(self) -> bool {
        // SAFETY: the target is valid.
        unsafe { LLVMTargetHasJIT(self.raw) != 0 }
    }

    /// Reports whether the target can generate code.
    pub fn has_machine(self) -> bool {
        // SAFETY: the target is valid.
        unsafe { LLVMTargetHasTargetMachine(self.raw) != 0 }
    }

    /// Reports whether the target can assemble code.
    pub fn has_asm(self) -> bool {
        // SAFETY: the target is valid.
        unsafe { LLVMTargetHasAsmBackend(self.raw) != 0 }
    }

    /// Returns the default triple of this LLVM build.
    pub fn default_triple() -> Message {
        // SAFETY: the string is owned.
        unsafe { Message::from_raw(LLVMGetDefaultTargetTriple()) }
    }

    /// Normalizes a triple.
    pub fn normalize(triple: &str) -> Message {
        // SAFETY: the string is owned.
        with_cstr(triple, |p| unsafe {
            Message::from_raw(LLVMNormalizeTargetTriple(p))
        })
    }

    /// Returns the name of the host processor.
    pub fn host_cpu() -> Message {
        // SAFETY: the string is owned.
        unsafe { Message::from_raw(LLVMGetHostCPUName()) }
    }

    /// Returns the features of the host processor.
    pub fn host_features() -> Message {
        // SAFETY: the string is owned.
        unsafe { Message::from_raw(LLVMGetHostCPUFeatures()) }
    }
}

impl fmt::Debug for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Target({})", self.name())
    }
}
