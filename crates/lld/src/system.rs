//! Startup code and libraries of the host.

use std::{
    env::consts::ARCH,
    path::{Path, PathBuf},
    process::Command,
};

use llvr_core::{Error, Result};

use crate::{Flavor, Linker};

impl Linker {
    /// Adds what a program needs to use the C library of the host: its startup
    /// code, the dynamic loader and the library itself.
    ///
    /// Call [`Linker::shared`] before this method.
    ///
    /// # Errors
    ///
    /// Fails if the target is not the host, or if the files are not installed.
    pub fn system(self) -> Result<Self> {
        let arch = self.triple.split('-').next().unwrap_or_default();
        let same = arch == ARCH || (arch, ARCH) == ("arm64", "aarch64");

        match self.flavor {
            Flavor::Elf if same && cfg!(target_os = "linux") => self.linux(),
            Flavor::MachO if same && cfg!(target_os = "macos") => self.macos(),
            // The driver finds the installed Visual Studio by itself.
            Flavor::Coff if same && cfg!(windows) => Ok(self.args([
                "/defaultlib:msvcrt",
                "/defaultlib:ucrt",
                "/defaultlib:vcruntime",
                "/defaultlib:kernel32",
            ])),
            _ => Err(Error::new(format!(
                "the system files for `{}` are unknown",
                self.triple
            ))),
        }
    }

    fn linux(mut self) -> Result<Self> {
        let loader = match (ARCH, self.triple.contains("musl")) {
            (_, true) => format!("/lib/ld-musl-{ARCH}.so.1"),
            ("x86_64", _) => "/lib64/ld-linux-x86-64.so.2".into(),
            ("aarch64", _) => "/lib/ld-linux-aarch64.so.1".into(),
            ("riscv64", _) => "/lib/ld-linux-riscv64-lp64d.so.1".into(),
            _ => return Err(Error::new(format!("the loader for {ARCH} is unknown"))),
        };
        let multiarch = format!("/usr/lib/{ARCH}-linux-gnu");
        let dirs: Vec<_> = [&*multiarch, "/usr/lib64", "/usr/lib", "/lib64", "/lib"]
            .iter()
            .map(PathBuf::from)
            .filter(|dir| dir.is_dir())
            .collect();
        let find = |name: &str| {
            let path = dirs.iter().map(|dir| dir.join(name)).find(|p| p.exists());

            path.ok_or_else(|| Error::new(format!("the C library lacks `{name}`")))
        };
        let (start, first, last) = (find("Scrt1.o")?, find("crti.o")?, find("crtn.o")?);

        self = self.arg("--eh-frame-hdr");

        if !self.shared {
            self = self.args(["-pie", "-dynamic-linker", &loader]).input(start);
        }

        for dir in &dirs {
            self = self.lib_dir(dir);
        }

        self = self.input(first);
        self.last = vec!["-lc".into(), last.to_string_lossy().into()];

        Ok(self)
    }

    fn macos(self) -> Result<Self> {
        let ask = |what: &str| {
            let out = Command::new("xcrun").arg(what).output();
            let out = out.map_err(|e| Error::new(format!("cannot run `xcrun`: {e}")))?;
            let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();

            if text.is_empty() {
                return Err(Error::new("the command line tools of Xcode are missing"));
            }

            Ok(text)
        };
        let arch = if ARCH == "aarch64" { "arm64" } else { ARCH };
        let (sdk, version) = (ask("--show-sdk-path")?, ask("--show-sdk-version")?);

        Ok(self
            .args([
                "-arch",
                arch,
                "-platform_version",
                "macos",
                "11.0",
                &version,
            ])
            .args(["-syslibroot", &sdk])
            .lib_dir(Path::new("/usr/lib"))
            .lib("System"))
    }
}
