//! Round trips of bitcode.

use llvr_core::{Buffer, Context};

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
fn round_trips() {
    let ctx = Context::new();
    let module = llvr_ir::parse(&ctx, SUM).unwrap();
    let path = std::env::temp_dir().join(format!("llvr-bit-{}.bc", std::process::id()));

    llvr_bit::write_file(&module, &path).unwrap();
    let file = Buffer::new(std::fs::read(&path).unwrap(), "file");
    std::fs::remove_file(&path).unwrap();
    assert!(llvr_bit::write_file(&module, "/nonexistent/x.bc").is_err());

    for other in [
        llvr_bit::read(&ctx, &file),
        llvr_bit::read(&ctx, &llvr_bit::write(&module)),
        llvr_bit::read_lazy(&ctx, llvr_bit::write(&module)),
    ] {
        let (a, b) = (module.func("sum"), other.as_ref().unwrap().func("sum"));
        assert_eq!(a.unwrap().value_type(), b.unwrap().value_type());
    }
}

#[test]
fn reports_errors() {
    let mut ctx = Context::new();
    ctx.on_diagnostic(|_| {});

    assert!(llvr_bit::read(&ctx, &Buffer::new("nonsense", "x")).is_err());
    assert!(llvr_bit::read_lazy(&ctx, Buffer::new("nonsense", "x")).is_err());
}

#[cfg(unix)]
#[test]
fn writes_to_open_files() {
    use std::io::{Read, Write};

    let ctx = Context::new();
    let module = llvr_ir::parse(&ctx, SUM).unwrap();
    let (mut read, mut write) = std::io::pipe().unwrap();

    llvr_bit::write_fd(&module, &write);
    // The descriptor is still open.
    write.write_all(b"end").unwrap();
    drop(write);

    let mut bytes = Vec::new();
    read.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes.strip_suffix(b"end"), Some(&*llvr_bit::write(&module)));
}
