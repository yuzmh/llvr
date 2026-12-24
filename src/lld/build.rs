//! Compiles the bridge to the C++ library of LLD.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");

    #[cfg(feature = "embed")]
    embed::build();
}

#[cfg(feature = "embed")]
mod embed {
    use std::{env, fs, path::Path, process::Command};

    /// The drivers, then what they share.
    const LIBS: [&str; 6] = [
        "lldCOFF",
        "lldELF",
        "lldMachO",
        "lldMinGW",
        "lldWasm",
        "lldCommon",
    ];

    pub fn build() {
        println!("cargo::rerun-if-changed=src/bridge.cpp");

        // llvm-sys reports no path if it was built without LLVM, as docs.rs does.
        let Some(config) = env::var_os("DEP_LLVM_23_CONFIG_PATH") else {
            return;
        };
        let ask = |arg: &str| {
            let output = Command::new(&config).arg(arg).output();
            let output = output.expect("llvm-config runs").stdout;

            String::from_utf8(output).expect("llvm-config prints UTF-8")
        };
        let (include, lib) = (ask("--includedir"), ask("--libdir"));
        let (include, lib) = (Path::new(include.trim()), Path::new(lib.trim()));

        assert!(
            include.join("lld/Common/Driver.h").exists(),
            "the feature `lld-embed` needs the headers of LLD in {}",
            include.display()
        );

        let mut bridge = cc::Build::new();
        bridge
            .cpp(true)
            .file("src/bridge.cpp")
            .include(include)
            .warnings(false);

        // The language version, and definitions that change the layout of types.
        for flag in ask("--cxxflags").split_whitespace() {
            if ["-std", "/std", "-D", "/D", "-fno-exceptions"]
                .iter()
                .any(|p| flag.starts_with(p))
            {
                bridge.flag_if_supported(flag);
            }
        }

        bridge.compile("llvr_lld");
        println!("cargo::rustc-link-search=native={}", lib.display());

        let fixed = lib.join("liblldELF.a").exists() || lib.join("lldELF.lib").exists();
        let shared = ["so", "dylib"]
            .iter()
            .any(|ext| lib.join("liblldELF").with_extension(ext).exists());
        let kind = if fixed && !shared { "static" } else { "dylib" };

        for name in LIBS {
            println!("cargo::rustc-link-lib={kind}={name}");
        }

        // LLD compresses sections itself. A shared library brings what it needs.
        if kind == "static" {
            let config = include.join("llvm/Config/llvm-config.h");
            let config = fs::read_to_string(config).expect("LLVM installs its configuration");

            for (option, name) in [("ZLIB", "z"), ("ZSTD", "zstd")] {
                if config.contains(&format!("#define LLVM_ENABLE_{option} 1")) {
                    println!("cargo::rustc-link-lib={name}");
                }
            }
        }
    }
}
