//! Linking of programs with LLD.
//!
//! A [`Linker`] collects the inputs and options, and writes them as the driver
//! of the platform expects. It runs LLD in one of two ways:
//!
//! - [`Linker::run`] starts the installed command, such as `ld.lld`.
//! - `Linker::run_embedded` calls the library of LLD in this process. It needs
//!   the feature `embed`, a C++ compiler and the headers of LLD.
//!
//! ```no_run
//! # use llvr_lld::Linker;
//! let out = Linker::host()?.input("main.o").system()?.output("main").run()?;
//! print!("{out}");
//! # Ok::<_, llvr_core::Error>(())
//! ```

#[cfg(feature = "embed")]
mod embed;
mod flavor;
mod linker;
mod system;

pub use flavor::Flavor;
pub use linker::Linker;
