//! Options of a pipeline run.

use std::ffi::CString;
use std::fmt;

use llvm_sys::transforms::pass_builder::*;

/// Options of a pipeline run.
pub struct PassOpts {
    raw: LLVMPassBuilderOptionsRef,
    aa: Option<CString>,
}

macro_rules! toggles {
    ($($(#[$doc:meta])* $name:ident = $f:ident;)*) => {
        $(
            $(#[$doc])*
            pub fn $name(self, on: bool) -> Self {
                // SAFETY: the options are owned.
                unsafe { $f(self.raw, on.into()) };
                self
            }
        )*
    };
}

impl PassOpts {
    /// Creates the default options.
    pub fn new() -> Self {
        // SAFETY: the result is owned.
        let raw = unsafe { LLVMCreatePassBuilderOptions() };

        Self { raw, aa: None }
    }

    toggles! {
        /// Verifies the module after every pass.
        verify_each = LLVMPassBuilderOptionsSetVerifyEach;
        /// Logs pass execution to stderr.
        debug = LLVMPassBuilderOptionsSetDebugLogging;
        /// Interleaves loops.
        interleave = LLVMPassBuilderOptionsSetLoopInterleaving;
        /// Vectorizes loops.
        vectorize = LLVMPassBuilderOptionsSetLoopVectorization;
        /// Vectorizes straight-line code.
        slp = LLVMPassBuilderOptionsSetSLPVectorization;
        /// Unrolls loops.
        unroll = LLVMPassBuilderOptionsSetLoopUnrolling;
        /// Forgets all scalar evolution when unrolling.
        forget_scev = LLVMPassBuilderOptionsSetForgetAllSCEVInLoopUnroll;
        /// Records call graph profiles.
        profile_calls = LLVMPassBuilderOptionsSetCallGraphProfile;
        /// Merges identical functions.
        merge_funcs = LLVMPassBuilderOptionsSetMergeFunctions;
    }

    /// Returns the raw options.
    pub fn as_raw(&self) -> LLVMPassBuilderOptionsRef {
        self.raw
    }

    /// Limits memory SSA optimization in LICM.
    pub fn licm_cap(self, cap: u32) -> Self {
        // SAFETY: the options are owned.
        unsafe { LLVMPassBuilderOptionsSetLicmMssaOptCap(self.raw, cap) };
        self
    }

    /// Limits promotion without accesses in LICM.
    pub fn licm_promotion_cap(self, cap: u32) -> Self {
        // SAFETY: the options are owned.
        unsafe { LLVMPassBuilderOptionsSetLicmMssaNoAccForPromotionCap(self.raw, cap) };
        self
    }

    /// Sets the inlining threshold.
    pub fn inline_threshold(self, threshold: i32) -> Self {
        // SAFETY: the options are owned.
        unsafe { LLVMPassBuilderOptionsSetInlinerThreshold(self.raw, threshold) };
        self
    }

    /// Selects the alias analysis pipeline.
    pub fn alias_analysis(mut self, pipeline: &str) -> Self {
        let text: Vec<u8> = pipeline.bytes().take_while(|&b| b != 0).collect();
        let text = CString::new(text).unwrap_or_default();

        // SAFETY: LLVM keeps the pointer, so the string is stored alongside the
        // options. Its heap address does not change when it moves.
        unsafe { LLVMPassBuilderOptionsSetAAPipeline(self.raw, text.as_ptr()) };
        self.aa = Some(text);

        self
    }
}

impl Default for PassOpts {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for PassOpts {
    fn drop(&mut self) {
        // SAFETY: the options are owned.
        unsafe { LLVMDisposePassBuilderOptions(self.raw) }
    }
}

impl fmt::Debug for PassOpts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PassOpts({:p}, aa: {:?})", self.raw, self.aa)
    }
}
