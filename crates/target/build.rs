//! Generates the list of targets from the configuration of the installed LLVM.

use std::{
    collections::BTreeMap,
    env,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));

    fs::write(out.join("targets.rs"), targets()).expect("OUT_DIR is writable");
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
