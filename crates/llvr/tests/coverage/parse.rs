//! Function declarations of C headers and of llvm-sys.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// The parameters and the result of a function, as names of types.
pub type Signature = Vec<String>;

/// A set of functions and the names of types that stand for others.
#[derive(Default)]
pub struct Api {
    pub funcs: BTreeMap<String, Signature>,
    /// The file that declares each function.
    pub files: BTreeMap<String, String>,
    alias: BTreeMap<String, String>,
}

impl Api {
    /// Replaces the names that stand for primitive types.
    pub fn signature(&self, name: &str) -> Option<Signature> {
        let resolve = |ty: &String| {
            let base = ty.trim_start_matches('*');
            let mut target = base;

            if let Some((_, same)) = SAME.iter().find(|(name, _)| *name == base) {
                return ty.replace(base, same);
            }

            while !is_handle(target)
                && let Some(next) = self.alias.get(target)
            {
                target = next;
            }

            ty.replace(base, target)
        };

        Some(self.funcs.get(name)?.iter().map(resolve).collect())
    }
}

/// Lists the files below a directory whose names have an ending.
pub fn files(dir: &Path, end: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();

    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();

        if path.is_dir() {
            out.extend(files(&path, end));
        } else if path.to_str().is_some_and(|p| p.ends_with(end)) {
            out.push(path);
        }
    }

    out.sort();
    out
}

/// Removes comments. Neither language has quotes with `//` where it matters.
pub fn strip(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;

    while let Some(at) = rest.find('/') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];

        let len = if tail.starts_with("//") {
            tail.find('\n').unwrap_or(tail.len())
        } else if tail.starts_with("/*") {
            tail.find("*/").map_or(tail.len(), |end| end + 2)
        } else {
            out.push('/');
            1
        };

        rest = &tail[len..];
    }

    out + rest
}

/// Splits code into names, strings and single characters.
fn tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();

    while let Some(c) = rest.chars().next() {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let len = if word(c) {
            rest.find(|c| !word(c)).unwrap_or(rest.len())
        } else if c == '"' {
            rest[1..].find('"').map_or(rest.len(), |end| end + 2)
        } else {
            c.len_utf8()
        };

        out.push(&rest[..len]);
        rest = rest[len..].trim_start();
    }

    out
}

/// Splits the tokens before the closing parenthesis at the commas between them.
fn args<'a>(tokens: &[&'a str]) -> Vec<Vec<&'a str>> {
    let mut out = vec![Vec::new()];
    let mut depth = 0;
    let mut last = "";

    for t in tokens {
        match *t {
            ")" if depth == 0 => break,
            "," if depth == 0 => out.push(Vec::new()),
            _ => {
                depth += i32::from(matches!(*t, "(" | "[" | "<"));
                // The arrow of a result is not a bracket.
                depth -= i32::from(matches!(*t, ")" | "]") || *t == ">" && last != "-");
                out.last_mut().unwrap().push(*t);
            }
        }

        last = t;
    }

    out.retain(|arg| !arg.is_empty());
    out
}

/// Types that one side spells as an integer and the other as an enumeration.
const SAME: [(&str, &str); 5] = [
    ("LLVMBool", "i32"),
    ("lto_bool_t", "bool"),
    ("LLVMDIFlags", "i32"),
    ("LLVMMetadataKind", "u32"),
    ("LLVMDWARFTypeEncoding", "u32"),
];

/// Tells whether a name is a handle, which stands for itself.
fn is_handle(name: &str) -> bool {
    name.ends_with("Ref")
        || name.ends_with("Entry")
        || name.starts_with("lto_") && name != "lto_bool_t"
        || name.starts_with("thinlto_")
}

fn is_func(name: &str) -> bool {
    (name.starts_with("LLVM") && !name.starts_with("LLVM_"))
        || ["lto_", "thinlto_", "llvm_blake3_", "mlir"]
            .iter()
            .any(|p| name.starts_with(p))
}

/// Names a C type. `arg` tells whether a name may follow it.
fn c_type(tokens: &[&str], arg: bool) -> String {
    if tokens.contains(&"(") {
        return "fn".into();
    }

    let words: Vec<_> = tokens
        .iter()
        .filter(|t| t.chars().all(|c| c.is_alphanumeric() || c == '_'))
        .filter(|t| {
            !matches!(**t, "const" | "struct" | "enum" | "extern")
                && !t.starts_with("LLVM_")
                && !t.starts_with("MLIR_")
        })
        .collect();
    let stars =
        tokens.iter().filter(|t| **t == "*").count() + usize::from(arg && tokens.contains(&"["));
    let primitive = |w: &&&&str| {
        matches!(
            ***w,
            "unsigned" | "signed" | "long" | "short" | "int" | "char"
        )
    };
    let mut base = words
        .iter()
        .take_while(primitive)
        .map(|w| **w)
        .collect::<Vec<_>>()
        .join(" ");

    if base.is_empty() {
        base = (*words[0]).into();
    }

    let base = match base.as_str() {
        "unsigned" | "unsigned int" | "uint32_t" => "u32",
        "unsigned long long" | "uint64_t" => "u64",
        "long long" | "int64_t" | "off_t" => "i64",
        "int" | "int32_t" => "i32",
        "unsigned short" | "uint16_t" => "u16",
        "uint8_t" | "unsigned char" => "u8",
        "size_t" | "uintptr_t" => "usize",
        "intptr_t" => "isize",
        "double" => "f64",
        "_Bool" => "bool",
        other => other,
    };

    "*".repeat(stars) + base
}

/// Reads the headers below a directory whose names have an ending.
pub fn headers(dir: &Path, end: &str) -> Api {
    let mut api = Api::default();

    for path in files(dir, end) {
        // Lines of the preprocessor may continue on the next one.
        let text = strip(&fs::read_to_string(&path).unwrap()).replace("\\\n", " ");
        let text: String = text
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .flat_map(|l| [l, "\n"])
            .collect();
        let file = path.strip_prefix(dir).unwrap().display().to_string();

        for statement in text.split(';') {
            let list = tokens(statement);
            // The macro surrounds the declaration, and adds a message.
            let start = list
                .iter()
                .position(|t| *t == "LLVM_ATTRIBUTE_C_DEPRECATED")
                .map_or(0, |at| at + 2);
            // Skip the bodies of inline functions and structures before it.
            let start = list
                .iter()
                .rposition(|t| *t == "}")
                .map_or(start, |at| start.max(at + 1));
            let list = &list[start..];

            if let Some(at) = list.iter().position(|t| *t == "typedef") {
                // `typedef result (*name)(parameters)`
                if let Some(star) = list.windows(2).position(|w| w == ["(", "*"]) {
                    api.alias.insert(list[star + 2].into(), "fn".into());
                } else if let [ty @ .., name] = &list[at + 1..]
                    && !ty.is_empty()
                    && !ty.contains(&"{")
                    && !ty.contains(&"struct")
                    && !ty.contains(&"enum")
                {
                    api.alias.insert((*name).into(), c_type(ty, false));
                }

                continue;
            }

            let Some(at) = list.windows(2).position(|w| is_func(w[0]) && w[1] == "(") else {
                continue;
            };
            let mut sig: Signature = args(&list[at + 2..])
                .iter()
                .filter(|a| **a != ["void"])
                .map(|a| c_type(a, true))
                .collect();
            sig.push(c_type(&list[..at], false));
            api.files.insert(list[at].into(), file.clone());
            api.funcs.insert(list[at].into(), sig);
        }
    }

    api
}

/// Names a Rust type as [`c_type`] does.
fn rust_type(tokens: &[&str]) -> String {
    if tokens.contains(&"fn") {
        return "fn".into();
    }

    let stars = tokens.iter().filter(|t| **t == "*").count();
    let base = tokens
        .iter()
        .take_while(|t| **t != ";")
        .filter(|t| t.chars().all(|c| c.is_alphanumeric() || c == '_'))
        .last()
        .map_or("void", |t| *t);
    let base = match base {
        "c_uint" => "u32",
        "c_int" => "i32",
        "c_ulonglong" => "u64",
        "c_longlong" | "off_t" => "i64",
        "c_ushort" => "u16",
        "c_uchar" => "u8",
        "c_char" => "char",
        "c_void" => "void",
        "size_t" | "uintptr_t" => "usize",
        "c_double" => "f64",
        other => other,
    };

    "*".repeat(stars) + base
}

/// Reads the foreign functions of Rust files.
pub fn foreign(paths: &[PathBuf]) -> Api {
    let mut api = Api::default();

    for path in paths {
        let text = strip(&fs::read_to_string(path).unwrap());

        for statement in text.split(';') {
            let list = tokens(statement);

            if let Some(at) = list.iter().rposition(|t| *t == "type")
                && let Some(eq) = list.iter().position(|t| *t == "=")
                && eq == at + 2
            {
                api.alias
                    .insert(list[at + 1].into(), rust_type(&list[eq + 1..]));
                continue;
            }

            let Some(at) = list
                .windows(3)
                .position(|w| w[0] == "fn" && is_func(w[1]) && w[2] == "(")
            else {
                continue;
            };
            let list = &list[at + 1..];
            let mut sig: Signature = args(&list[2..])
                .iter()
                .map(|a| rust_type(&a[a.iter().position(|t| *t == ":").unwrap() + 1..]))
                .collect();
            let result = list.iter().rposition(|t| *t == ")").unwrap() + 1;
            sig.push(rust_type(&list[result..]));
            api.files.insert(list[0].into(), path.display().to_string());
            api.funcs.insert(list[0].into(), sig);
        }
    }

    api
}

/// Lists the names of functions that code mentions outside of imports.
pub fn mentions(paths: &[PathBuf]) -> Vec<String> {
    let mut out = Vec::new();

    for path in paths {
        let text = strip(&fs::read_to_string(path).unwrap());

        for statement in text.split(';') {
            let list = tokens(statement);

            // Correcting a declaration or importing it does not call it.
            if !matches!(list.first(), Some(&"use")) && !path.ends_with("fix.rs") {
                out.extend(list.iter().filter(|t| is_func(t)).map(|t| (*t).to_owned()));
            }
        }
    }

    out.sort_unstable();
    out.dedup();
    out
}
