//! Listeners, which report compiled code to debuggers and profilers.

use llvm_sys::execution_engine::*;
use llvm_sys::prelude::LLVMJITEventListenerRef;

/// Reports compiled code to a debugger or profiler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JitListener(LLVMJITEventListenerRef);

// SAFETY: every listener is a global object that locks itself.
unsafe impl Send for JitListener {}
// SAFETY: as above.
unsafe impl Sync for JitListener {}

macro_rules! listeners {
    ($($(#[$doc:meta])* $name:ident = $f:ident;)*) => {
        $(
            $(#[$doc])*
            ///
            /// Returns nothing if LLVM was built without it.
            pub fn $name() -> Option<Self> {
                // SAFETY: always valid; the result is null or a global object.
                let raw = unsafe { $f() };

                (!raw.is_null()).then_some(Self(raw))
            }
        )*
    };
}

impl JitListener {
    listeners! {
        /// Registers code with GDB and LLDB.
        gdb = LLVMCreateGDBRegistrationListener;
        /// Registers code with Intel VTune.
        intel = LLVMCreateIntelJITEventListener;
        /// Registers code with OProfile.
        oprofile = LLVMCreateOProfileJITEventListener;
        /// Registers code with Linux perf.
        perf = LLVMCreatePerfJITEventListener;
    }

    /// Returns the raw listener.
    pub fn as_raw(self) -> LLVMJITEventListenerRef {
        self.0
    }
}
