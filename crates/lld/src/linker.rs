//! Collection of inputs and options.

use std::{ffi::OsStr, path::Path, process::Command};

use llvm_sys::target_machine::LLVMGetDefaultTargetTriple;
use llvr_core::{Error, Message, Result};

use crate::Flavor;

/// A call of LLD.
///
/// LLD is only a linker: unlike a C compiler, it adds no library and no startup
/// code of the platform. [`Linker::system`] does that for the host.
#[derive(Clone, Debug)]
pub struct Linker {
    pub(crate) flavor: Flavor,
    pub(crate) triple: String,
    pub(crate) shared: bool,
    pub(crate) args: Vec<String>,
    /// Arguments that must follow every input.
    pub(crate) last: Vec<String>,
    program: Option<String>,
}

impl Linker {
    /// Creates a linker for a target triple.
    ///
    /// # Errors
    ///
    /// Fails if LLD cannot link for the target.
    pub fn new(triple: &str) -> Result<Self> {
        let flavor = Flavor::from_triple(triple)?;

        let args = match flavor {
            // The driver for ELF becomes the one for MinGW by its emulation.
            Flavor::MinGw => {
                let arch = triple.split('-').next().unwrap_or_default();
                let emulation = match arch {
                    "x86_64" => "i386pep",
                    "aarch64" => "arm64pe",
                    "arm64ec" => "arm64ecpe",
                    "armv7" | "thumbv7" | "thumbv7a" => "thumb2pe",
                    _ if arch.starts_with('i') => "i386pe",
                    _ => {
                        let message = format!("LLD has no MinGW emulation for `{arch}`");
                        return Err(Error::new(message));
                    }
                };

                vec!["-m".into(), emulation.into()]
            }
            _ => Vec::new(),
        };

        Ok(Self {
            flavor,
            triple: triple.into(),
            shared: false,
            args,
            last: Vec::new(),
            program: None,
        })
    }

    /// Creates a linker for the default target of LLVM, which is the host unless
    /// LLVM was built otherwise.
    ///
    /// # Errors
    ///
    /// Fails if LLD cannot link for the target.
    pub fn host() -> Result<Self> {
        // SAFETY: the caller owns the message.
        Self::new(&unsafe { Message::from_raw(LLVMGetDefaultTargetTriple()) })
    }

    /// Returns the driver.
    pub fn flavor(&self) -> Flavor {
        self.flavor
    }

    /// Adds an option with a value, joined to it only as Microsoft spells it.
    fn opt(self, microsoft: &str, other: &str, value: &str) -> Self {
        if self.flavor == Flavor::Coff {
            self.arg(format!("{microsoft}{value}"))
        } else {
            self.args([other, value])
        }
    }

    /// Adds an argument as the driver spells it.
    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    /// Adds arguments as the driver spells them.
    pub fn args<S: Into<String>>(mut self, args: impl IntoIterator<Item = S>) -> Self {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    /// Adds an object, archive, shared library or bitcode file.
    pub fn input(self, path: impl AsRef<Path>) -> Self {
        self.arg(path.as_ref().to_string_lossy())
    }

    /// Sets the file to write.
    pub fn output(self, path: impl AsRef<Path>) -> Self {
        self.opt("/out:", "-o", &path.as_ref().to_string_lossy())
    }

    /// Adds a library by its name, such as `"m"`.
    pub fn lib(self, name: &str) -> Self {
        if self.flavor == Flavor::Coff {
            self.arg(format!("{name}.lib"))
        } else {
            self.arg(format!("-l{name}"))
        }
    }

    /// Adds a directory that holds libraries.
    pub fn lib_dir(self, dir: impl AsRef<Path>) -> Self {
        let dir = dir.as_ref().to_string_lossy();

        if self.flavor == Flavor::Coff {
            self.arg(format!("/libpath:{dir}"))
        } else {
            self.arg(format!("-L{dir}"))
        }
    }

    /// Sets the symbol where the program starts.
    pub fn entry(self, symbol: &str) -> Self {
        self.opt("/entry:", "-e", symbol)
    }

    /// Writes a shared library instead of a program.
    pub fn shared(mut self) -> Self {
        self.shared = true;

        let arg = match self.flavor {
            Flavor::Coff => "/dll",
            Flavor::MachO => "-dylib",
            _ => "-shared",
        };

        self.arg(arg)
    }

    /// Replaces the command that [`Linker::run`] starts, which is otherwise
    /// searched in `PATH`.
    pub fn program(mut self, path: impl AsRef<Path>) -> Self {
        self.program = Some(path.as_ref().to_string_lossy().into());
        self
    }

    /// Returns the arguments in the order that LLD receives them.
    pub fn as_args(&self) -> impl Iterator<Item = &str> {
        self.args.iter().chain(&self.last).map(String::as_str)
    }

    /// Runs the command of LLD, and returns what it prints, such as warnings.
    ///
    /// # Errors
    ///
    /// Fails with the messages of LLD, or if the command cannot be started.
    pub fn run(&self) -> Result<String> {
        let program = self.program.as_deref().unwrap_or(self.flavor.command());
        let out = Command::new(program)
            .args(self.as_args().map(OsStr::new))
            .output()
            .map_err(|e| Error::new(format!("cannot run `{program}`: {e}")))?;
        let text = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();

        if out.status.success() {
            Ok(text)
        } else if text.is_empty() {
            Err(Error::new(format!("`{program}` failed: {}", out.status)))
        } else {
            Err(Error::new(text))
        }
    }
}
