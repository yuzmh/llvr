//! The drivers of LLD.

use llvr_core::{Error, Result};

/// A driver of LLD, named after the files that it writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flavor {
    /// Linux, the BSDs and most other systems.
    Elf,
    /// Systems of Apple.
    MachO,
    /// Windows, with the options of Microsoft.
    Coff,
    /// Windows, with the options of GNU.
    MinGw,
    /// WebAssembly.
    Wasm,
}

impl Flavor {
    /// Returns the driver for a target triple.
    ///
    /// # Errors
    ///
    /// Fails if LLD cannot link for the target.
    pub fn from_triple(triple: &str) -> Result<Self> {
        let has = |names: &[&str]| {
            triple
                .split('-')
                .skip(1)
                .any(|part| names.iter().any(|name| part.starts_with(name)))
        };

        if triple.starts_with("wasm") {
            Ok(Self::Wasm)
        } else if has(&[
            "darwin",
            "macos",
            "ios",
            "tvos",
            "watchos",
            "xros",
            "driverkit",
        ]) {
            Ok(Self::MachO)
        } else if has(&["windows", "mingw", "win32", "uefi"]) {
            let gnu = has(&["gnu", "mingw", "cygnus"]);

            Ok(if gnu { Self::MinGw } else { Self::Coff })
        } else if has(&["aix", "zos"]) || !triple.contains('-') {
            Err(Error::new(format!("LLD cannot link for `{triple}`")))
        } else {
            Ok(Self::Elf)
        }
    }

    /// Returns the name of the command.
    pub fn command(self) -> &'static str {
        match self {
            Self::Elf | Self::MinGw => "ld.lld",
            Self::MachO => "ld64.lld",
            Self::Coff => "lld-link",
            Self::Wasm => "wasm-ld",
        }
    }
}
