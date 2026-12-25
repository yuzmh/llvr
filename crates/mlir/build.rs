//! Finds and links MLIR.

use std::{
    collections::{HashMap, HashSet},
    env, fs,
    path::Path,
    process::Command,
};

/// The features with the archives of their C interface, then those that only a static
/// MLIR needs: what `setup.rs` registers, and the C interface does not mention.
const FEATURES: [(&str, &[&str], &[&str]); 16] = [
    (
        "TRANSFORM",
        &["TransformDialect"],
        &["RegisterAllExtensions"],
    ),
    (
        "BUFFERIZATION",
        &["Bufferization"],
        &["BufferizationTransforms"],
    ),
    ("LINALG", &["Linalg"], &["LinalgTransforms"]),
    ("AFFINE", &["Affine"], &["AffineAnalysis"]),
    ("SCF", &["SCF"], &["SCFTransforms"]),
    (
        "TENSOR",
        &["Tensor"],
        &[
            "TensorAllExtensions",
            "TensorInferTypeOpInterfaceImpl",
            "TensorTransforms",
        ],
    ),
    ("VECTOR", &["Vector"], &["VectorTransforms"]),
    ("MEMREF", &["MemRef"], &["MemRefTransforms"]),
    (
        "ARITH",
        &["Arith"],
        &["ArithTransforms", "ArithValueBoundsOpInterfaceImpl"],
    ),
    ("MATH", &["Math"], &[]),
    ("CF", &["ControlFlow"], &["ControlFlowTransforms"]),
    ("FUNC", &["Func"], &["FuncInlinerExtension"]),
    (
        "GPU",
        &["GPU"],
        &["GPUToLLVMIRTranslation", "GPUTransforms"],
    ),
    (
        "ROCDL",
        &["ROCDL"],
        &["ROCDLTarget", "ROCDLToLLVMIRTranslation"],
    ),
    (
        "NVVM",
        &["NVVM"],
        &["NVVMTarget", "NVVMToLLVMIRTranslation"],
    ),
    (
        "LLVM",
        &["LLVM", "Target"],
        &["BuiltinToLLVMIRTranslation", "LLVMToLLVMIRTranslation"],
    ),
];

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=MLIR_SYS_230_PREFIX");
    println!("cargo::rerun-if-env-changed=LLVR_MLIR_LINK");

    // llvm-sys reports no path if it was built without LLVM, as docs.rs does.
    let Some(config) = env::var_os("DEP_LLVM_23_CONFIG_PATH") else {
        return;
    };
    let ask = |arg: &str| {
        let output = Command::new(&config).arg(arg).output();
        let output = output.expect("llvm-config runs").stdout;

        String::from_utf8(output).expect("llvm-config prints UTF-8")
    };

    let dir = match env::var("MLIR_SYS_230_PREFIX") {
        Ok(prefix) => format!("{prefix}/lib"),
        Err(_) => ask("--libdir").trim().into(),
    };
    let dir = Path::new(&dir);

    let first = archive("MLIRCAPIIR");
    assert!(
        dir.join(&first).exists(),
        "no `{first}` in {}: install the development files of MLIR 23, or set \
         `MLIR_SYS_230_PREFIX`",
        dir.display()
    );

    let shared = ["so", "dylib"]
        .iter()
        .any(|ext| dir.join("libMLIR").with_extension(ext).exists());
    let shared = match env::var("LLVR_MLIR_LINK").as_deref() {
        Ok("shared") => true,
        Ok("static") => false,
        Ok(other) => panic!("`LLVR_MLIR_LINK` is `{other}`, not `shared` or `static`"),
        Err(_) => shared,
    };

    let on = |name: &str| env::var_os(format!("CARGO_FEATURE_{name}")).is_some();
    let mut capi: Vec<String> = Vec::new();
    let mut rest = Vec::new();

    for (_, c, other) in FEATURES.iter().filter(|f| on(f.0)) {
        capi.extend(c.iter().map(|n| format!("MLIRCAPI{n}")));
        rest.extend(other.iter().map(|n| format!("MLIR{n}")));
    }

    capi.extend(["Conversion", "Transforms", "IR"].map(|n| format!("MLIRCAPI{n}")));
    println!("cargo::rustc-link-search=native={}", dir.display());

    if shared {
        for name in capi {
            println!("cargo::rustc-link-lib=static={name}");
        }

        println!("cargo::rustc-link-lib=dylib=MLIR");
    } else {
        // Archives of hundreds of megabytes stay out of the library of this crate.
        for name in closure(dir, capi.into_iter().chain(rest)) {
            println!("cargo::rustc-link-lib=static:-bundle={name}");
        }
    }

    if env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        println!("cargo::rustc-link-lib=c++");
    } else if !is_msvc() {
        println!("cargo::rustc-link-lib=stdc++");
    }
}

fn is_msvc() -> bool {
    env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
}

/// Returns the name of the file of an archive.
fn archive(name: &str) -> String {
    if is_msvc() {
        format!("{name}.lib")
    } else {
        format!("lib{name}.a")
    }
}

/// Lists the archives that `roots` need, each before those that it needs itself, as
/// some linkers read them only once.
fn closure(dir: &Path, roots: impl Iterator<Item = String>) -> Vec<String> {
    let path = dir.join("cmake/mlir/MLIRTargets.cmake");
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut needs = HashMap::new();

    for part in text.split("set_target_properties(").skip(1) {
        let name = part.split_whitespace().next().unwrap_or_default();

        if let Some((_, list)) = part.split_once("INTERFACE_LINK_LIBRARIES \"")
            && let Some((list, _)) = list.split_once('"')
        {
            needs.entry(name).or_insert_with(|| {
                list.split(';')
                    .map(|l| l.trim_start_matches("\\$<LINK_ONLY:").trim_end_matches('>'))
                    .filter(|l| l.starts_with("MLIR"))
                    .collect::<Vec<_>>()
            });
        }
    }

    let (mut seen, mut out) = (HashSet::new(), Vec::new());

    for root in roots {
        visit(&root, &needs, &mut seen, &mut out);
    }

    // Some targets are only headers.
    out.retain(|name| dir.join(archive(name)).exists());
    out.reverse();

    out
}

/// Appends `name` after everything that it needs.
fn visit(
    name: &str,
    needs: &HashMap<&str, Vec<&str>>,
    seen: &mut HashSet<String>,
    out: &mut Vec<String>,
) {
    if !seen.insert(name.into()) {
        return;
    }

    for need in needs.get(name).into_iter().flatten() {
        visit(need, needs, seen, out);
    }

    out.push(name.into());
}
