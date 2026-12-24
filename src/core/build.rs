//! Generates the intrinsic catalogue from `src/intrinsic/table.txt`.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{env, fs};

const TABLE: &str = "src/intrinsic/table.txt";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={TABLE}");

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));

    intrinsics(&out);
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
