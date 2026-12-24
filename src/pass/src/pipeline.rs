//! Optimization pipelines.

use std::fmt;

use llvm_sys::transforms::pass_builder::{LLVMRunPasses, LLVMRunPassesOnFunction};
use llvr_core::raw::with_cstr;
use llvr_core::{Error, Function, Module, Result};
use llvr_target::TargetMachine;

use crate::PassOpts;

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

/// A pass pipeline, built from typed parts or from LLVM's textual format.
///
/// ```
/// use llvr_pass::{Level, Pipeline};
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

    /// Runs the passes on a module.
    ///
    /// Passes delete and replace IR, so this ends every borrow of the module.
    /// The target machine enables target-specific cost models.
    ///
    /// # Errors
    ///
    /// Fails if the pipeline is invalid.
    pub fn run(
        &self,
        module: &mut Module<'_>,
        machine: Option<&TargetMachine>,
        opts: &PassOpts,
    ) -> Result<()> {
        let machine = machine.map_or(std::ptr::null_mut(), TargetMachine::as_raw);

        // SAFETY: the module, machine and options are valid, and no handle to
        // the contents exists.
        with_cstr(&self.text, |p| unsafe {
            Error::check(LLVMRunPasses(module.as_raw(), p, machine, opts.as_raw()))
        })
    }

    /// Runs function passes on the function with a name.
    ///
    /// # Errors
    ///
    /// Fails if there is no such definition or the pipeline is invalid.
    pub fn run_on(
        &self,
        module: &mut Module<'_>,
        func: &str,
        machine: Option<&TargetMachine>,
        opts: &PassOpts,
    ) -> Result<()> {
        let raw = definition(module, func)?.as_raw();
        let machine = machine.map_or(std::ptr::null_mut(), TargetMachine::as_raw);

        // SAFETY: as for `run`; the function belongs to the module.
        with_cstr(&self.text, |p| unsafe {
            Error::check(LLVMRunPassesOnFunction(raw, p, machine, opts.as_raw()))
        })
    }

    /// Returns the textual pipeline.
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

/// Looks up a function with a body.
pub fn definition<'m>(module: &'m Module<'_>, name: &str) -> Result<Function<'m>> {
    module
        .func(name)
        .filter(|f| !f.is_decl())
        .ok_or_else(|| Error::new(format!("no definition of `{name}`")))
}

impl From<&str> for Pipeline {
    /// Takes the textual format of LLVM, which is checked when it runs.
    fn from(text: &str) -> Self {
        Self { text: text.into() }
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
