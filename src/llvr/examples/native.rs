//! Builds, optimizes, links and runs a program.

use std::{env, fs, process::Command};

use llvr::{
    Builder, Context, FileType, Level, Linker, Module, PassOpts, Pipeline, Result, TargetMachine,
    Verify,
};

fn build(ctx: &Context) -> Result<Module<'_>> {
    let module = Module::new(ctx, "hello");
    let mut b = Builder::new(&module);
    let (i32, ptr) = (ctx.i32(), ctx.ptr(0));

    let puts = module.add_func("puts", i32.func(&[ptr], false));
    let main = module.add_func("main", i32.func(&[], false));

    b.at_end(main.append_block("entry"));
    b.call(puts, &[b.global_str("Hello from LLVR!", "text")], "");
    b.ret(i32.val(0));
    drop(b);
    module.verify()?;

    Ok(module)
}

fn main() -> Result<()> {
    let ctx = Context::new();
    let mut module = build(&ctx)?;

    let machine = TargetMachine::host()?;
    module.set_triple(&machine.triple());
    machine.layout().apply(&mut module);

    let pipeline = Pipeline::new().default(Level::O2);
    pipeline.run(&mut module, Some(&machine), &PassOpts::new())?;
    println!("{module}");

    let dir = env::temp_dir().join(format!("llvr-native-{}", std::process::id()));
    let (object, program) = (dir.join("hello.o"), dir.join("hello"));

    fs::create_dir_all(&dir).expect("the directory is writable");
    machine.emit_file(&mut module, FileType::Object, &object)?;
    Linker::host()?
        .input(&object)
        .system()?
        .output(&program)
        .run()?;

    let status = Command::new(&program).status().expect("the program starts");
    fs::remove_dir_all(&dir).expect("the directory is writable");
    assert!(status.success());

    Ok(())
}
