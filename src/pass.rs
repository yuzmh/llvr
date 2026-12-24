//! Optimization pipelines.

use std::fmt;

use llvm_sys::transforms::pass_builder::*;

use crate::err::{Error, Result, with_cstr};
use crate::func::Func;
use crate::module::Module;
use crate::target::Machine;

/// An optimization level of a default pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    /// No optimization.
    O0,
    /// Fast compilation.
    O1,
    /// Balanced optimization.
    O2,
    /// Aggressive optimization.
    O3,
    /// Small code.
    Os,
    /// Smallest code.
    Oz,
}

/// A pass pipeline in LLVM's textual format, built from typed parts.
///
/// ```
/// use ollvm::{Level, Pipeline};
///
/// let pipe = Pipeline::new()
///     .func(["sroa", "instcombine"])
///     .cgscc(["inline"])
///     .default(Level::O2);
///
/// assert_eq!(
///     pipe.as_str(),
///     "function(sroa,instcombine),cgscc(inline),default<O2>"
/// );
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pipeline {
    text: String,
}

impl Pipeline {
    /// Creates an empty pipeline.
    pub fn new() -> Self {
        Self {
            text: String::new(),
        }
    }

    /// Appends a module pass or any other pipeline text.
    pub fn pass(mut self, text: impl AsRef<str>) -> Self {
        if !self.text.is_empty() {
            self.text.push(',');
        }

        self.text.push_str(text.as_ref());
        self
    }

    fn nest<S: AsRef<str>>(self, kind: &str, passes: impl IntoIterator<Item = S>) -> Self {
        let mut text = String::from(kind);

        for (i, pass) in passes.into_iter().enumerate() {
            text.push(if i == 0 { '(' } else { ',' });
            text.push_str(pass.as_ref());
        }

        assert!(text.len() > kind.len(), "a nested pipeline needs a pass");
        text.push(')');

        self.pass(text)
    }

    /// Appends function passes.
    pub fn func<S: AsRef<str>>(self, passes: impl IntoIterator<Item = S>) -> Self {
        self.nest("function", passes)
    }

    /// Appends call graph passes.
    pub fn cgscc<S: AsRef<str>>(self, passes: impl IntoIterator<Item = S>) -> Self {
        self.nest("cgscc", passes)
    }

    /// Appends loop passes, run by function passes.
    pub fn looped<S: AsRef<str>>(self, passes: impl IntoIterator<Item = S>) -> Self {
        let inner = Self::new().nest("loop", passes);

        self.nest("function", [inner.text])
    }

    /// Appends the default pipeline of a level.
    pub fn default(self, level: Level) -> Self {
        self.pass(format!("default<{level:?}>"))
    }

    /// Appends the pre-link LTO pipeline of a level.
    pub fn lto_pre_link(self, level: Level) -> Self {
        self.pass(format!("lto-pre-link<{level:?}>"))
    }

    /// Appends the link-time LTO pipeline of a level.
    pub fn lto(self, level: Level) -> Self {
        self.pass(format!("lto<{level:?}>"))
    }

    /// Returns the textual pipeline.
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl AsRef<str> for Pipeline {
    fn as_ref(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for Pipeline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// Options of a pipeline run.
pub struct PassOpts {
    raw: LLVMPassBuilderOptionsRef,
    aa: Option<std::ffi::CString>,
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
        let text = std::ffi::CString::new(text).unwrap_or_default();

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

impl Module<'_> {
    /// Runs a pass pipeline, such as `"default<O2>"` or a [`Pipeline`].
    ///
    /// Passes delete and replace IR, so this ends every borrow of the module.
    /// The target machine enables target-specific cost models.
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
        let machine = machine.map_or(std::ptr::null_mut(), Machine::as_raw);

        // SAFETY: the module, machine and options are valid, and no handle to
        // the contents exists.
        with_cstr(passes.as_ref(), |p| unsafe {
            Error::check(LLVMRunPasses(self.as_raw(), p, machine, opts.raw))
        })
    }

    /// Runs a function pass pipeline on the function with a name.
    ///
    /// # Errors
    ///
    /// Fails if there is no such definition or the pipeline is invalid.
    pub fn run_on(
        &mut self,
        func: &str,
        passes: impl AsRef<str>,
        machine: Option<&Machine>,
        opts: &PassOpts,
    ) -> Result<()> {
        let raw = self
            .func(func)
            .filter(|f: &Func<'_>| !f.is_decl())
            .ok_or_else(|| Error::new(format!("no definition of `{func}`")))?
            .as_raw();
        let machine = machine.map_or(std::ptr::null_mut(), Machine::as_raw);

        // SAFETY: as for `run`; the function belongs to the module.
        with_cstr(passes.as_ref(), |p| unsafe {
            Error::check(LLVMRunPassesOnFunction(raw, p, machine, opts.raw))
        })
    }
}
