//! Compares LLVR and llvm-sys with the headers of the installed LLVM.
//!
//! `cargo test -p llvr --test coverage -- --nocapture` prints the numbers.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
};

#[path = "coverage/parse.rs"]
mod parse;
#[path = "coverage/table.rs"]
mod table;

use parse::{Api, files, foreign, headers, mentions};
use table::{ACCEPTED, Reason, UNUSED};

/// Runs a program and returns what it prints.
fn output(program: &str, args: &[&str]) -> String {
    let out = Command::new(program).args(args).output();
    let out = out.unwrap_or_else(|e| panic!("{program}: {e}"));
    assert!(out.status.success(), "{program} failed");

    String::from_utf8(out.stdout).unwrap()
}

fn llvm_headers() -> Api {
    headers(&include().join("llvm-c"), ".h")
}

/// The folder with the headers of LLVM.
fn include() -> PathBuf {
    let config = option_env!("LLVM_SYS_231_PREFIX")
        .map_or("llvm-config".into(), |p| format!("{p}/bin/llvm-config"));

    output(&config, &["--includedir"]).trim().into()
}

/// Finds the sources of llvm-sys, which Cargo has already downloaded.
fn llvm_sys() -> Api {
    let host = output("rustc", &["--version", "--verbose"]);
    let host = host.lines().find_map(|l| l.strip_prefix("host: ")).unwrap();
    // Dependencies of other platforms may be missing.
    let text = output(
        env!("CARGO"),
        &[
            "metadata",
            "--format-version=1",
            "--offline",
            "--filter-platform",
            host,
        ],
    );
    let path = text
        .split('"')
        .find(|s| s.contains("llvm-sys-") && s.ends_with("Cargo.toml"))
        .expect("Cargo knows llvm-sys");

    foreign(&files(&Path::new(path).with_file_name("src"), ".rs"))
}

/// Lists the sources of every crate, without tests and build scripts.
fn sources() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();

    std::fs::read_dir(root)
        .unwrap()
        .flat_map(|dir| files(&dir.unwrap().path().join("src"), ".rs"))
        .collect()
}

/// llvm-sys must declare what the headers do, except for what `fix.rs` corrects.
#[test]
fn bindings_match_the_headers() {
    let (c, sys) = (llvm_headers(), llvm_sys());
    let fixes: Vec<_> = sources()
        .into_iter()
        .filter(|p| p.ends_with("fix.rs"))
        .collect();
    let fixed = foreign(&fixes);
    let mut wrong = Vec::new();

    for name in c.funcs.keys() {
        let (want, have) = (c.signature(name), sys.signature(name));

        if ACCEPTED.iter().any(|(accepted, _)| accepted == name) {
            continue;
        }

        // Functions that the headers define are not in the library.
        if want
            .as_ref()
            .and_then(|w| w.last())
            .is_some_and(|r| r == "static")
        {
            continue;
        }

        match fixed.signature(name) {
            Some(_) if want == have => wrong.push(format!("{name} needs no correction")),
            Some(fix) if Some(&fix) != want.as_ref() => {
                wrong.push(format!(
                    "{name} is corrected to {fix:?} instead of {want:?}"
                ));
            }
            None if want != have => wrong.push(format!("{name}: {want:?} in C, but {have:?}")),
            _ => {}
        }
    }

    assert!(c.funcs.len() > 1000, "the headers are incomplete");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The declarations of MLIR must agree with its headers, and each must have a use. That
/// those without a header exist is for the linker to tell.
#[cfg(feature = "mlir")]
#[test]
fn bindings_match_the_headers_of_mlir() {
    let dir =
        option_env!("MLIR_SYS_230_PREFIX").map_or_else(include, |p| Path::new(p).join("include"));
    let c = headers(&dir.join("mlir-c"), ".h");
    // TableGen writes the functions that register passes.
    let passes = headers(&dir.join("mlir"), ".capi.h.inc");

    let (own, rest): (Vec<_>, Vec<_>) = sources()
        .into_iter()
        .partition(|p| p.ends_with("mlir/src/sys.rs"));
    let sys = foreign(&own);
    let used = mentions(&rest);
    let mut wrong = Vec::new();

    for name in sys.funcs.keys() {
        let want = c.signature(name).or_else(|| passes.signature(name));
        let have = sys.signature(name);

        // A macro declares the handles of dialects.
        if want != have && !name.starts_with("mlirGetDialectHandle__") {
            wrong.push(format!("{name}: {want:?} in C, but {have:?}"));
        }

        if used.binary_search(name).is_err() {
            wrong.push(format!("{name} has no use"));
        }
    }

    assert!(sys.funcs.len() > 200, "the declarations are incomplete");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Every function is called, or the table gives a reason why it is not.
#[test]
fn every_function_is_covered() {
    let c = llvm_headers();
    let used = mentions(&sources());
    let unused: BTreeMap<_, _> = UNUSED
        .iter()
        .flat_map(|(reason, list)| list.iter().map(move |(name, _)| (*name, *reason)))
        .collect();
    let mut wrong = Vec::new();
    let mut counts: BTreeMap<&str, (usize, usize)> = BTreeMap::new();

    for (name, file) in &c.files {
        let used = used.binary_search(name).is_ok();
        let count = counts.entry(file).or_default();
        count.0 += usize::from(used);
        count.1 += 1;

        match (used, unused.contains_key(name.as_str())) {
            (true, true) => wrong.push(format!("{name} is used, but listed")),
            (false, false) => wrong.push(format!("{name} of {file} is neither used nor listed")),
            _ => {}
        }
    }

    for name in unused.keys() {
        if !c.funcs.contains_key(*name) {
            wrong.push(format!("{name} is listed, but not declared"));
        }
    }

    println!("called / declared");

    for (file, (used, all)) in &counts {
        println!("{used:>5} / {all:<5} {file}");
    }

    let used: usize = counts.values().map(|c| c.0).sum();
    println!("{used:>5} / {:<5} in total", c.funcs.len());

    for reason in Reason::ALL {
        let count = unused.values().filter(|r| **r == reason).count();
        println!("{count:>5} {}", reason.text());
    }

    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
