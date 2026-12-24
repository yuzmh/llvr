//! Generates the intrinsic catalogue and the list of targets.
//!
//! The catalogue comes from `src/intrinsic/table.txt`, the targets from the
//! configuration of the installed LLVM.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

const TABLE: &str = "src/intrinsic/table.txt";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={TABLE}");

    if env::var_os("CARGO_FEATURE_LTO").is_some() {
        println!("cargo::rustc-link-lib=dylib=LTO");
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));

    intrinsics(&out);
    fs::write(out.join("targets.rs"), targets()).expect("OUT_DIR is writable");
}

fn intrinsics(out: &Path) {
    let table = fs::read_to_string(TABLE).expect("the intrinsic table is readable");
    let mut mods: BTreeMap<&str, String> = BTreeMap::new();
    let mut overloads = String::new();

    for line in table.lines() {
        let [target, name, types] = line
            .split(' ')
            .collect::<Vec<_>>()
            .try_into()
            .expect("a line has three fields");

        let code = mods.entry(target).or_default();
        writeln!(
            code,
            "/// `{name}`{}\npub const {}: &str = {name:?};",
            describe(types),
            ident(target, name)
        )
        .expect("writing to a string succeeds");

        if types != "-" {
            writeln!(overloads, "{name} {types}").expect("writing to a string succeeds");
        }
    }

    let mut code = mods.remove("-").unwrap_or_default();

    for (target, items) in mods {
        write!(
            code,
            "/// Intrinsics of the `{target}` target.\npub mod {target} {{\n{items}}}\n"
        )
        .expect("writing to a string succeeds");
    }

    fs::write(out.join("intrinsics.rs"), code).expect("OUT_DIR is writable");
    fs::write(out.join("overloads.txt"), overloads).expect("OUT_DIR is writable");
}

/// `llvm.nvvm.fma.rn.f` becomes `FMA_RN_F` in the module `nvvm`.
fn ident(target: &str, name: &str) -> String {
    let name = name.trim_start_matches("llvm.");
    let name = name
        .strip_prefix(target)
        .and_then(|n| n.strip_prefix('.'))
        .unwrap_or(name);
    // VE marks variants for 512-bit masks by an upper case letter only.
    let wide = target == "ve" && name.contains('M');
    let name = name.replace(['.', '-'], "_").to_uppercase() + if wide { "_512" } else { "" };

    if name.starts_with(|c: char| c.is_ascii_digit()) {
        format!("_{name}")
    } else {
        name
    }
}

/// Lists the overloaded types for the documentation.
fn describe(types: &str) -> String {
    if types == "-" {
        return ".".into();
    }

    let list: Vec<_> = types
        .split(',')
        .map(|slot| {
            let kind = match slot.as_bytes()[0] {
                b'i' => "integer",
                b'f' => "float",
                b'p' => "pointer",
                _ => "type",
            };

            match slot.as_bytes().get(1) {
                Some(b'v') => format!("{kind} vector"),
                Some(b's') => format!("scalar {kind}"),
                _ => kind.into(),
            }
        })
        .collect();

    format!(", overloaded by: {}.", list.join(", "))
}

/// Lists each target with the functions that register its parts.
///
/// LLVM may be built without some targets, and some targets lack a part, so
/// only its configuration tells which functions exist.
fn targets() -> String {
    let parts = [
        ("Targets", &["TargetInfo", "Target", "TargetMC"][..]),
        ("AsmPrinters", &["AsmPrinter"]),
        ("AsmParsers", &["AsmParser"]),
        ("Disassemblers", &["Disassembler"]),
    ];
    let mut decls = String::new();
    let mut list: BTreeMap<String, Vec<String>> = BTreeMap::new();

    // llvm-sys reports no path if it was built without LLVM, as docs.rs does.
    if let Some(config) = env::var_os("DEP_LLVM_23_CONFIG_PATH") {
        let output = Command::new(config)
            .arg("--includedir")
            .output()
            .expect("llvm-config runs");
        let dir = String::from_utf8(output.stdout).expect("the path is UTF-8");
        let dir = Path::new(dir.trim()).join("llvm/Config");

        for (file, suffixes) in parts {
            let path = dir.join(file).with_extension("def");
            println!("cargo::rerun-if-changed={}", path.display());

            let text = fs::read_to_string(&path).expect("LLVM installs its configuration");
            let names = text
                .lines()
                .filter(|l| l.starts_with("LLVM_"))
                .filter_map(|l| l.split_once('(')?.1.strip_suffix(')'));

            for (name, suffix) in names.flat_map(|n| suffixes.iter().map(move |s| (n, s))) {
                let func = format!("LLVMInitialize{name}{suffix}");
                writeln!(decls, "    fn {func}();").expect("writing to a string succeeds");
                list.entry(name.into()).or_default().push(func);
            }
        }
    }

    let mut code = format!("unsafe extern \"C\" {{\n{decls}}}\n\n");
    code += "const TARGETS: &[(&str, &[unsafe extern \"C\" fn()])] = &[\n";

    for (name, funcs) in list {
        writeln!(code, "    ({name:?}, &[{}]),", funcs.join(", "))
            .expect("writing to a string succeeds");
    }

    code + "];\n"
}
