//! Linking of programs.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{self, Command},
};

use llvr_core::Context;
use llvr_lld::{Flavor, Linker};
use llvr_target::{FileType, TargetMachine};

/// A directory with the object of a program, removed at the end.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str, code: &str) -> Self {
        let dir = env::temp_dir().join(format!("llvr-lld-{name}-{}", process::id()));
        fs::create_dir_all(&dir).unwrap();

        let ctx = Context::new();
        let mut module = llvr_ir::parse(&ctx, code).unwrap();
        let machine = TargetMachine::host().unwrap();
        machine
            .emit_file(&mut module, FileType::Object, dir.join("a.o"))
            .unwrap();

        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

const HELLO: &str = r#"
@text = constant [6 x i8] c"hello\00"
declare i32 @puts(ptr)
define i32 @main() {
  %x = call i32 @puts(ptr @text)
  ret i32 7
}
"#;

fn expect_hello(path: &Path) {
    let out = Command::new(path).output().unwrap();
    assert_eq!(
        (out.status.code(), &*out.stdout),
        (Some(7), &b"hello\n"[..])
    );
}

fn hello(dir: &Dir) -> Linker {
    let linker = Linker::host().unwrap().input(dir.path("a.o"));

    linker.system().unwrap().output(dir.path("a"))
}

#[cfg(target_os = "linux")]
#[test]
fn runs_the_command() {
    let dir = Dir::new("command", HELLO);
    hello(&dir).run().unwrap();
    expect_hello(&dir.path("a"));

    // Without the C library, the symbol is missing.
    let linker = Linker::host().unwrap().input(dir.path("a.o"));
    let error = linker.output(dir.path("b")).entry("main").run();
    assert!(
        error
            .unwrap_err()
            .message()
            .contains("undefined symbol: puts")
    );

    let error = hello(&dir).program("/nonexistent/lld").run();
    assert!(error.unwrap_err().message().contains("cannot run"));
}

#[cfg(target_os = "linux")]
#[test]
fn links_shared_libraries() {
    let dir = Dir::new("shared", "define i32 @f() {\n  ret i32 1\n}");
    let linker = Linker::host().unwrap().shared().input(dir.path("a.o"));

    linker.output(dir.path("liba.so")).run().unwrap();
    let bytes = fs::read(dir.path("liba.so")).unwrap();
    // The type of the file follows its identification.
    assert_eq!((&bytes[..4], bytes[16]), (&b"\x7fELF"[..], 3));
}

#[cfg(all(feature = "embed", target_os = "linux"))]
#[test]
fn runs_the_library() {
    // Other tests use LLVM on their threads, so a process of its own does this.
    const CHILD: &str = "LLVR_LLD_CHILD";

    if env::var_os(CHILD).is_none() {
        let mut child = Command::new(env::current_exe().unwrap());
        let child = child.env(CHILD, "1").args(["--exact", "runs_the_library"]);
        let out = child.output().unwrap();
        assert!(out.status.success(), "{out:?}");
        return;
    }

    let dir = Dir::new("library", HELLO);

    // LLD may run again, also after an error.
    for _ in 0..2 {
        let missing = Linker::host().unwrap().input("/nonexistent/a.o");
        // SAFETY: this process has no other thread that uses LLVM.
        let (error, out) = unsafe { (missing.run_embedded(), hello(&dir).run_embedded()) };
        assert!(error.unwrap_err().message().contains("/nonexistent/a.o"));
        out.unwrap();
        expect_hello(&dir.path("a"));
        fs::remove_file(dir.path("a")).unwrap();
    }
}

#[test]
fn picks_drivers() {
    for (triple, flavor) in [
        ("x86_64-unknown-linux-gnu", Flavor::Elf),
        ("aarch64-unknown-freebsd", Flavor::Elf),
        ("arm64-apple-macosx14.0", Flavor::MachO),
        ("x86_64-pc-windows-msvc", Flavor::Coff),
        ("x86_64-w64-windows-gnu", Flavor::MinGw),
        ("wasm32-unknown-unknown", Flavor::Wasm),
    ] {
        assert_eq!(Flavor::from_triple(triple).unwrap(), flavor, "{triple}");
    }

    assert!(Linker::new("powerpc64-ibm-aix").is_err());
}

#[test]
fn spells_options() {
    let args = |triple| {
        let linker = Linker::new(triple).unwrap().shared().input("a.o");
        let linker = linker.output("out").lib("m").lib_dir("dir").entry("f");

        linker
            .as_args()
            .map(str::to_owned)
            .collect::<Vec<_>>()
            .join(" ")
    };

    assert_eq!(
        args("x86_64-unknown-linux-gnu"),
        "-shared a.o -o out -lm -Ldir -e f"
    );
    assert_eq!(
        args("arm64-apple-darwin"),
        "-dylib a.o -o out -lm -Ldir -e f"
    );
    assert_eq!(
        args("x86_64-pc-windows-msvc"),
        "/dll a.o /out:out m.lib /libpath:dir /entry:f"
    );
    assert_eq!(
        args("x86_64-w64-windows-gnu"),
        "-m i386pep -shared a.o -o out -lm -Ldir -e f"
    );
}
