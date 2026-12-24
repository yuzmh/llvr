//! Data layouts and code generation.

use llvr_core::Context;
use llvr_target::{ByteOrder, FileType, Layout, MachineOpts, Target, TargetMachine};

const SUM: &str = "define i32 @sum(ptr %data, i32 %len) {
entry:
  br label %body
body:
  %i = phi i32 [ 0, %entry ], [ %i.next, %body ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %body ]
  %addr = getelementptr inbounds i32, ptr %data, i32 %i
  %v = load i32, ptr %addr
  %acc.next = add i32 %acc, %v
  %i.next = add nuw i32 %i, 1
  %more = icmp ult i32 %i.next, %len
  br i1 %more, label %body, label %exit
exit:
  ret i32 %acc.next
}
";

#[test]
fn emits() {
    Target::init_all();

    let ctx = Context::new();
    let mut module = llvr_ir::parse(&ctx, SUM).unwrap();
    let machine = TargetMachine::new("x86_64-unknown-linux-gnu", &MachineOpts::default()).unwrap();

    module.set_triple(&machine.triple());
    machine.layout().apply(&mut module);

    let asm = machine.emit(&mut module.clone(), FileType::Asm).unwrap();
    let obj = machine.emit(&mut module.clone(), FileType::Object).unwrap();
    assert!(std::str::from_utf8(&asm).unwrap().contains("sum:"));
    assert_eq!(&obj[..4], b"\x7fELF");

    let path = std::env::temp_dir().join(format!("llvr-emit-{}.o", std::process::id()));
    machine
        .emit_file(&mut module, FileType::Object, &path)
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), *obj);
    std::fs::remove_file(&path).unwrap();
}

/// Links an object with the system compiler and runs the program.
#[test]
fn runs_executables() {
    let ctx = Context::new();
    let mut module = llvr_ir::parse(&ctx, "define i32 @main() {\n  ret i32 42\n}").unwrap();
    let machine = TargetMachine::host().unwrap();
    let dir = std::env::temp_dir().join(format!("llvr-exe-{}", std::process::id()));
    let obj = dir.join("main.o");
    let exe = dir
        .join("main")
        .with_extension(std::env::consts::EXE_EXTENSION);

    std::fs::create_dir_all(&dir).unwrap();
    machine
        .emit_file(&mut module, FileType::Object, &obj)
        .unwrap();
    // On Windows, `cc` is not a compiler of the system, and LLVM brings `clang`.
    let mut cc = std::process::Command::new(if cfg!(windows) { "clang" } else { "cc" });
    assert!(cc.arg(&obj).arg("-o").arg(&exe).status().unwrap().success());
    let status = std::process::Command::new(&exe).status().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();

    assert_eq!(status.code(), Some(42));
}

#[test]
fn lays_out_types() {
    let ctx = Context::new();
    let mut module = llvr_ir::parse(&ctx, "target datalayout = \"E-p:32:32-i64:64\"").unwrap();
    let layout = Layout::of(&module);
    let ty = ctx.struct_type(&[ctx.i8(), ctx.i64()], false);

    assert_eq!(
        (layout.byte_order(), layout.ptr_size(0)),
        (ByteOrder::Big, 4)
    );
    assert_eq!((layout.size(ty), layout.offset(ty, 1)), (16, 8));
    assert_eq!(layout.field_at(ty, 9), 1);
    assert_eq!(layout.int_ptr(&ctx, 0), ctx.i32());
    assert_eq!(layout.clone().to_string(), layout.to_string());

    TargetMachine::host().unwrap().layout().apply(&mut module);
    assert_ne!(module.layout(), layout.to_string());
}
