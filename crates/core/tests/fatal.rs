//! Fatal errors, which end the process and so run in a child.

use std::process::Command;

const CHILD: &str = "LLVR_FATAL_CHILD";

#[test]
fn handler_sees_the_reason() {
    if std::env::var_os(CHILD).is_some() {
        llvr_core::rt::on_fatal(|_| eprintln!("replaced"));
        llvr_core::rt::on_fatal(|reason| eprintln!("handler: {reason}"));
        // SAFETY: the string is valid; LLVM rejects it with a fatal error.
        unsafe { llvm_sys::target::LLVMCreateTargetData(c"bogus".as_ptr()) };
        return;
    }

    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "handler_sees_the_reason", "--nocapture"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr);

    assert!(!out.status.success());
    assert!(text.contains("handler: "), "{text}");
    assert!(!text.contains("replaced"), "{text}");
}
