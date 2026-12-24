//! Pipelines.

use llvr_ana::Verify;
use llvr_core::Context;
use llvr_pass::legacy::{FuncPassManager, PassManager};
use llvr_pass::{Level, PassOpts, Pipeline};
use llvr_target::TargetMachine;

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
fn runs() {
    let ctx = Context::new();
    let mut module = llvr_ir::parse(&ctx, SUM).unwrap();
    let opts = PassOpts::new().verify_each(true);

    Pipeline::new()
        .default(Level::O2)
        .run(&mut module, None, &opts)
        .unwrap();
    module.verify().unwrap();

    let error = Pipeline::from("no-such-pass").run(&mut module, None, &opts);
    assert!(error.unwrap_err().message().contains("no-such-pass"));
}

#[test]
fn runs_on_one_function() {
    let ctx = Context::new();
    let code = "define i32 @a() {
  %x = alloca i32
  store i32 1, ptr %x
  %y = load i32, ptr %x
  ret i32 %y
}
";
    let mut module = llvr_ir::parse(&ctx, &(code.to_owned() + &code.replace("@a", "@b"))).unwrap();
    let pipe = Pipeline::from("sroa");
    let machine = TargetMachine::host().unwrap();

    pipe.run_on(&mut module, "a", Some(&machine), &PassOpts::new())
        .unwrap();
    let len = |name| module.func(name).unwrap().entry().unwrap().insts().count();
    assert_eq!((len("a"), len("b")), (1, 4));
    assert!(
        pipe.run_on(&mut module, "c", None, &PassOpts::new())
            .is_err()
    );
}

#[test]
fn runs_legacy_managers() {
    let ctx = Context::new();
    let mut module = llvr_ir::parse(&ctx, SUM).unwrap();
    let machine = TargetMachine::host().unwrap();

    let mut passes = PassManager::new();
    passes.add_analysis(&machine);
    passes.run(&mut module);

    let mut passes = FuncPassManager::new(&mut module);
    passes.add_analysis(&machine);
    passes.init();
    assert_eq!(passes.run("sum"), Ok(false));
    assert!(passes.run("absent").is_err());
    passes.finish();
    drop(passes);
    module.verify().unwrap();
}
