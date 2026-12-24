//! Link-time optimization.

use std::cell::RefCell;
use std::io::Write;
use std::process::{Command, Stdio};
use std::rc::Rc;

use llvr_core::{Buffer, Context};
use llvr_lto::{
    self, Cache, CodeGen, Definition, LtoInput, LtoModule, Permissions, PicModel, Scope,
    ThinCodeGen,
};
use llvr_obj::Binary;
use llvr_obj::BinaryKind;
use llvr_target::{Target, TargetMachine};

const A: &str = "declare i32 @g()
@data = global i32 3
@weak = weak constant i32 4
define i32 @f() {
  %x = call i32 @g()
  ret i32 %x
}
define internal void @hidden() {
  ret void
}
";
const B: &str = "define i32 @g() {
  ret i32 1234
}
";

fn bitcode(ir: &str) -> Buffer {
    let ctx = Context::new();
    let mut module = llvr_ir::parse(&ctx, ir).unwrap();
    module.set_triple(&Target::default_triple());

    llvr_bit::write(&module)
}

/// Returns bitcode with a summary, which only `opt` can write.
fn thin(ir: &str) -> Buffer {
    let bin = option_env!("LLVM_SYS_231_PREFIX").map_or("opt".into(), |p| format!("{p}/bin/opt"));
    let ctx = Context::new();
    let mut module = llvr_ir::parse(&ctx, ir).unwrap();
    module.set_triple(&Target::default_triple());
    TargetMachine::host().unwrap().layout().apply(&mut module);

    let mut child = Command::new(bin)
        .args(["-passes=thinlto-pre-link<O2>", "-module-summary", "-o", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(&llvr_bit::write(&module)).unwrap();
    drop(stdin);

    Buffer::new(child.wait_with_output().unwrap().stdout, "thin")
}

fn is_object(bytes: &[u8]) -> bool {
    let buf = Buffer::new(bytes, "obj");
    let obj = Binary::new(&buf, None).unwrap();

    !matches!(obj.kind(), BinaryKind::Ir)
}

#[test]
fn describes_modules() {
    let (a, triple) = (bitcode(A), Target::default_triple());
    let module = LtoModule::new(&a, "a").unwrap();
    assert_eq!(module.triple(), &*triple);

    let find = |name| module.symbols().find(|(n, _)| *n == name).unwrap().1;
    let f = find("f");
    assert_eq!(f.permissions(), Some(Permissions::Code));
    assert_eq!(f.definition(), Some(Definition::Regular));
    assert_eq!(f.scope(), Some(Scope::Default));
    assert!(!f.is_comdat() && !f.is_alias());
    assert_eq!(find("g").definition(), Some(Definition::Undefined));
    assert_eq!(find("data").permissions(), Some(Permissions::Data));
    assert_eq!(find("weak").definition(), Some(Definition::Weak));
    assert_eq!(find("weak").permissions(), Some(Permissions::RoData));

    assert_eq!(module.asm_undefined().count(), 0);
    assert_eq!(module.linker_options(), "");
    assert!(!module.has_ctor_dtor() && !module.is_thin());
    assert!(module.macho_cpu().is_err() || triple.contains("apple"));

    assert!(LtoModule::new(b"nonsense", "bad").is_err());
    assert!(llvr_lto::is_bitcode(&a, None));
    assert!(llvr_lto::is_bitcode(&a, Some(&triple)));
    assert!(!llvr_lto::is_bitcode(&a, Some("nonsense")));
    assert!(!llvr_lto::is_bitcode(b"nonsense", None));
    assert!(!llvr_lto::is_bitcode_file("/nonexistent", None));
    assert!(!llvr_lto::has_objc_category(&a));
    assert!(llvr_lto::version().contains("LLVM"));
    assert_eq!(llvr_lto::api_version(), 30);
    assert!(llvr_lto::runtime_symbols().all(|s| !s.is_empty()));

    assert!(LtoInput::new(&a, "no layout").is_err());
    let a = thin(A);
    let input = LtoInput::new(&a, "a").unwrap();
    assert_eq!(input.libraries().count(), 0);
}

#[test]
fn merges_modules() {
    let (a, b) = (bitcode(A), bitcode(B));
    let mut cg = CodeGen::new().unwrap();
    cg.set_pic(PicModel::Dynamic).unwrap();
    cg.set_debug(true).unwrap();
    cg.set_cpu("");
    cg.set_internalize(true);
    cg.set_embed_use_lists(false);
    cg.set_module(cg.module(&a, "a").unwrap());
    cg.add(cg.module(&b, "b").unwrap()).unwrap();
    cg.preserve("f");
    cg.optimize().unwrap();

    let path = std::env::temp_dir().join(format!("llvr-merged-{}.bc", std::process::id()));
    cg.write_merged(path.to_str().unwrap()).unwrap();
    let ctx = Context::new();
    let merged =
        llvr_bit::read(&ctx, &Buffer::new(std::fs::read(&path).unwrap(), "merged")).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(merged.func("g").is_none(), "{merged}");
    assert!(merged.to_string().contains("ret i32 1234"));

    assert!(is_object(cg.compile_optimized().unwrap()));
}

#[test]
fn compiles_to_files() {
    let b = bitcode(B);
    let mut cg = CodeGen::new().unwrap();
    cg.add(cg.module(&b, "b").unwrap()).unwrap();
    cg.preserve("g");
    assert!(is_object(cg.compile().unwrap()));

    let mut cg = CodeGen::new().unwrap();
    cg.add(cg.module(&b, "b").unwrap()).unwrap();
    let path = cg.compile_file().unwrap();
    assert!(is_object(&std::fs::read(&path).unwrap()));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn reports_errors() {
    let b = bitcode(B);
    let list = Rc::new(RefCell::new(Vec::new()));
    let seen = list.clone();
    let mut cg = CodeGen::new().unwrap();
    cg.on_diagnostic(move |severity, msg| seen.borrow_mut().push((severity, msg.to_owned())));
    cg.add(cg.module(&b, "b").unwrap()).unwrap();
    assert!(cg.add(cg.module(&b, "b").unwrap()).is_err());
    assert_eq!(list.borrow()[0].0, llvr_core::Severity::Error);
    assert!(list.borrow()[0].1.contains('g'));
    assert!(cg.module(b"nonsense", "bad").is_err());
}

#[test]
#[should_panic(expected = "was not read by this code generator")]
fn rejects_foreign_modules() {
    let b = bitcode(B);
    let module = LtoModule::new(&b, "b").unwrap();
    let _ = CodeGen::new().unwrap().add(module);
}

#[test]
fn compiles_thinly() {
    let (a, b, plain) = (thin(A), thin(B), bitcode(B));
    let dir = std::env::temp_dir().join(format!("llvr-cache-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let configure = || {
        let mut cg = ThinCodeGen::new().unwrap();
        cg.set_pic(PicModel::Dynamic).unwrap();
        cg.add("a", &a).unwrap();
        cg.add("b", &b).unwrap();
        assert!(cg.add("a", &a).is_err());
        assert!(cg.add("c", b"nonsense").is_err());
        assert!(cg.add("c", &plain).is_err());
        cg.preserve("f");
        cg.cross_reference("g");

        cg
    };

    let mut cg = configure();
    let limits = Cache {
        interval: Some(0),
        percent: 50,
        megabytes: 1,
        ..Cache::default()
    };
    cg.set_cache(dir.to_str().unwrap(), limits);
    let out = cg.compile();
    assert_eq!(out.objects().filter(|o| is_object(o)).count(), 2);
    assert_eq!(out.files().count(), 0);
    assert!(std::fs::read_dir(&dir).unwrap().count() > 0);
    drop(out);

    let mut cg = configure();
    cg.set_objects_dir(dir.to_str().unwrap());
    let out = cg.compile();
    assert_eq!(
        out.files()
            .filter(|p| std::path::Path::new(p).exists())
            .count(),
        2
    );
    drop(out);

    let mut cg = configure();
    cg.set_bitcode_only(true);
    let out = cg.compile();
    assert!(out.objects().all(|o| llvr_lto::is_bitcode(o, None)));

    std::fs::remove_dir_all(&dir).unwrap();
}
