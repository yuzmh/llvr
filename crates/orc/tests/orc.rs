//! On-request compilation, with real execution.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc,
};

use llvr_core::{Buffer, Context, Error, Result};
use llvr_orc::{
    Dump, Generator, LLJIT, Layer, Lazy, LookupKind, MachineBuilder, Materializer, Name,
    Responsibility, SafeModule, SymbolFlags, Unit,
};
use llvr_pass::{PassOpts, Pipeline};
use llvr_target::{FileType, TargetMachine};

type Nullary = extern "C" fn() -> i32;

const PUBLIC: SymbolFlags = SymbolFlags::EXPORTED;

fn parse(ir: &str) -> SafeModule {
    SafeModule::new(Context::new(), |ctx| llvr_ir::parse(ctx, ir)).unwrap()
}

fn constant(name: &str, value: i32) -> SafeModule {
    parse(&format!("define i32 @{name}() {{\n  ret i32 {value}\n}}\n"))
}

fn object(ir: &str) -> Buffer {
    let ctx = Context::new();
    let mut module = llvr_ir::parse(&ctx, ir).unwrap();

    TargetMachine::host()
        .unwrap()
        .emit(&mut module, FileType::Object)
        .unwrap()
}

/// Calls a function that returns an integer.
fn call(jit: &LLJIT, name: &str) -> i32 {
    let f = jit.get::<Nullary>(name).unwrap();

    f()
}

#[test]
fn runs_code() {
    let jit = LLJIT::new().unwrap();
    jit.main().add_module(constant("one", 1)).unwrap();
    jit.main()
        .add_object(object("define i32 @two() {\n  ret i32 2\n}\n"))
        .unwrap();

    assert_eq!(call(&jit, "one"), 1);
    assert_eq!(call(&jit, "two"), 2);
    assert!(jit.lookup("three").unwrap_err().message().contains("three"));
    assert!(jit.main().add_module(constant("one", 3)).is_err());
    assert_eq!(jit.main().lookup("one"), jit.lookup("one"));
    assert!(!jit.triple().is_empty());
    assert!(jit.layout().starts_with('e'));

    jit.close().unwrap();
}

#[test]
fn separates_libraries() {
    let jit = LLJIT::new().unwrap();
    let lib = jit.add_dylib("lib").unwrap();
    lib.add_module(constant("one", 1)).unwrap();

    assert!(jit.add_dylib("lib").is_err());
    assert_eq!(jit.dylib("lib"), Some(lib));
    assert_eq!(jit.dylib("other"), None);
    assert!(jit.lookup("one").is_err());

    let one = lib.get::<Nullary>("one").unwrap();
    assert_eq!(one(), 1);
}

#[test]
fn tracks_code() {
    let jit = LLJIT::new().unwrap();
    let kept = jit.main().tracker();
    let gone = jit.main().tracker();
    kept.add_module(constant("one", 1)).unwrap();
    gone.add_module(constant("two", 2)).unwrap();
    assert_eq!(call(&jit, "two"), 2);

    gone.remove().unwrap();
    assert!(jit.lookup("two").is_err());

    let all = jit.main().default_tracker();
    kept.transfer(&all);
    assert_eq!(call(&jit, "one"), 1);

    all.remove().unwrap();
    assert!(jit.lookup("one").is_err());

    // The library replaces its default tracker, and dropping one keeps the code.
    jit.main().add_module(constant("one", 3)).unwrap();
    drop(jit.main().default_tracker());
    drop(jit.main().default_tracker());
    assert_eq!(call(&jit, "one"), 3);

    jit.main()
        .default_tracker()
        .add_module(constant("two", 4))
        .unwrap();
    assert_eq!(call(&jit, "one") + call(&jit, "two"), 7);

    jit.main().clear().unwrap();
    assert!(jit.lookup("one").is_err());
}

#[test]
fn looks_up_many() {
    let jit = LLJIT::new().unwrap();
    jit.main().add_module(constant("one", 1)).unwrap();
    let (send, recv) = mpsc::channel();
    let one = jit.mangle("one");
    let names = vec![
        (one.clone(), true),
        (one.clone(), true),
        (jit.mangle("absent"), false),
    ];

    jit.session().lookup(
        LookupKind::Static,
        &[(jit.main(), false)],
        names,
        move |found| {
            let found = found.unwrap();
            let list: Vec<_> = found
                .iter()
                .map(|f| (f.name.to_string(), f.addr != 0, f.flags))
                .collect();
            send.send(list).unwrap();
        },
    );

    let list = recv.recv().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].0, one.as_str());
    assert!(list[0].1 && list[0].2.has(PUBLIC | SymbolFlags::CALLABLE));

    jit.session().clear_names();
    assert_eq!(jit.session().intern(one.as_str()), one);
}

extern "C" fn host() -> i32 {
    40
}

#[test]
fn defines_absolute_symbols() {
    let jit = LLJIT::new().unwrap();
    let addr = host as Nullary as usize as u64;
    let unit = Unit::absolute(&jit, vec![(jit.mangle("host"), addr, PUBLIC)]);
    jit.main().define(unit).unwrap();

    let again = Unit::absolute(&jit, vec![(jit.mangle("host"), addr, PUBLIC)]);
    assert!(jit.main().define(again).is_err());

    jit.main()
        .add_module(parse(
            "declare i32 @host()\n\
             define i32 @f() {\n  %x = call i32 @host()\n  %y = add i32 %x, 2\n  ret i32 %y\n}\n",
        ))
        .unwrap();
    assert_eq!(call(&jit, "f"), 42);
}

#[test]
#[should_panic(expected = "belongs to another JIT")]
fn rejects_names_of_another_jit() {
    let (a, b) = (LLJIT::new().unwrap(), LLJIT::new().unwrap());
    Unit::absolute(&a, vec![(b.mangle("f"), 1, PUBLIC)]);
}

struct Weak(Arc<AtomicU32>);

impl Materializer for Weak {
    fn materialize(self: Box<Self>, resp: Responsibility<'_>) {
        resp.fail();
    }

    fn discard(&mut self, name: &Name<'_>) {
        assert!(name.as_str().ends_with("weak"));
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for Weak {
    fn drop(&mut self) {
        self.0.fetch_add(10, Ordering::Relaxed);
    }
}

#[test]
fn materializes_on_demand() {
    let jit = LLJIT::new().unwrap();
    let ran = Arc::new(AtomicBool::new(false));
    let flag = ran.clone();
    let unit = Unit::new(
        &jit,
        "unit",
        vec![(jit.mangle("a"), PUBLIC), (jit.mangle("b"), PUBLIC)],
        None,
        move |mut resp: Responsibility<'_>| {
            flag.store(true, Ordering::Relaxed);
            let requested = resp.requested();
            assert_eq!(requested.len(), 1);
            assert_eq!(resp.symbols().len(), 2);
            assert_eq!(resp.initializer(), None);

            let mut part = resp.delegate(requested.clone()).unwrap();
            let addr = host as Nullary as usize as u64;
            part.resolve(&[(&requested[0], addr)]).unwrap();
            part.emit().unwrap();

            // The other symbol is left to an object.
            resp.emit_object(object("define i32 @b() {\n  ret i32 7\n}\n"));
        },
    );
    jit.main().define(unit).unwrap();

    assert!(!ran.load(Ordering::Relaxed));
    assert_eq!(call(&jit, "a"), 40);
    assert_eq!(call(&jit, "b"), 7);
    assert!(ran.load(Ordering::Relaxed));
}

#[test]
fn releases_materializers() {
    let count = Arc::new(AtomicU32::new(0));
    let jit = LLJIT::new().unwrap();
    let unit = |run| {
        let weak = vec![(jit.mangle("weak"), PUBLIC | SymbolFlags::WEAK)];
        Unit::new(&jit, "weak", weak, None, run)
    };

    drop(unit(Weak(count.clone())));
    assert_eq!(count.load(Ordering::Relaxed), 10);

    jit.main().define(unit(Weak(count.clone()))).unwrap();
    jit.main().add_module(constant("weak", 5)).unwrap();
    assert_eq!(call(&jit, "weak"), 5);
    drop(jit);
    assert_eq!(count.load(Ordering::Relaxed), 21);
}

#[test]
fn reports_failed_materialization() {
    let errors = Arc::new(Mutex::new(Vec::new()));
    let list = errors.clone();
    let mut jit = LLJIT::new().unwrap();
    jit.on_error(move |e| list.lock().unwrap().push(e));

    let unit = Unit::new(
        &jit,
        "bad",
        vec![(jit.mangle("bad"), PUBLIC)],
        None,
        |resp: Responsibility<'_>| {
            let unit = |resp: &Responsibility<'_>| {
                let lib = resp.dylib();
                lib.add_module(constant("extra", 1))
            };
            unit(&resp).unwrap();
        },
    );
    jit.main().define(unit).unwrap();

    assert!(jit.lookup("bad").unwrap_err().message().contains("bad"));
    assert_eq!(call(&jit, "extra"), 1);

    jit.on_module(|_, _| Err(Error::new("no thanks")));
    jit.main().add_module(constant("one", 1)).unwrap();
    assert!(jit.lookup("one").is_err());
    assert!(
        errors
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.message() == "no thanks")
    );
}

#[test]
fn replaces_units() {
    let mut jit = LLJIT::new().unwrap();
    // LLVM only supports debuggers with JITLink, and uses RuntimeDyld on Windows.
    assert_eq!(jit.enable_debug().is_err(), cfg!(windows));
    let unit = Unit::new(
        &jit,
        "outer",
        vec![(jit.mangle("f"), PUBLIC | SymbolFlags::CALLABLE)],
        None,
        |resp: Responsibility<'_>| resp.emit_module(constant("f", 9)),
    );
    jit.main().define(unit).unwrap();

    assert_eq!(call(&jit, "f"), 9);
}

#[test]
fn generates_missing_symbols() {
    let jit = LLJIT::new().unwrap();
    let prefix = jit.global_prefix();
    let generator = Generator::new(&jit, move |request| {
        assert!(request.names.iter().all(|(_, required)| *required));

        for (name, _) in &request.names {
            let name = name.as_str();
            let name = prefix.map_or(name, |p| name.strip_prefix(p).unwrap());

            if let Some(n) = name.strip_prefix('n').and_then(|n| n.parse().ok()) {
                request.dylib.add_module(constant(name, n))?;
            } else if name == "error" {
                return Err(Error::new("refused"));
            }
        }

        Ok(())
    });
    jit.main().attach(generator);

    assert_eq!(call(&jit, "n12"), 12);
    assert!(jit.lookup("other").is_err());
    assert_eq!(jit.lookup("error").unwrap_err().message(), "refused");
}

#[test]
fn suspends_lookups() {
    let jit = LLJIT::new().unwrap();
    let (send, recv) = mpsc::channel();
    jit.main().attach(Generator::new(&jit, move |request| {
        send.send(request.suspend()).unwrap();

        Ok(())
    }));

    std::thread::scope(|s| {
        let jit = &jit;
        s.spawn(move || {
            let first = recv.recv().unwrap();
            jit.main().add_module(constant("late", 3)).unwrap();
            first.resume(Ok(()));
            drop(recv.recv().unwrap());
        });

        assert_eq!(call(jit, "late"), 3);
        assert_eq!(
            jit.lookup("never").unwrap_err().message(),
            "the lookup was abandoned"
        );
    });
}

#[test]
fn searches_the_process() {
    let jit = LLJIT::new().unwrap();
    let abs = jit.mangle("abs").to_string();
    let lib = Generator::process(&jit, move |name| name.as_str() == abs).unwrap();
    jit.main().attach(lib);

    let abs = jit.get::<extern "C" fn(i32) -> i32>("abs").unwrap();
    assert_eq!(abs(-4), 4);
    assert!(jit.lookup("labs").is_err());
    assert!(Generator::archive(&jit, "/nonexistent.a").is_err());

    assert!(Generator::library(&jit, "/nonexistent.so", |_| true).is_err());
}

#[test]
fn compiles_lazily() {
    let mut jit = LLJIT::new().unwrap();
    let count = Arc::new(AtomicU32::new(0));
    let seen = count.clone();
    jit.on_module(move |module, resp| {
        assert_eq!(resp.symbols().len(), 1);
        seen.fetch_add(1, Ordering::Relaxed);

        Ok(module)
    });

    let impls = jit.add_dylib("impls").unwrap();
    impls.add_module(constant("slow", 8)).unwrap();
    let lazy = Lazy::new(&jit, None).unwrap();
    let alias = (jit.mangle("fast"), jit.mangle("slow"), PUBLIC);
    jit.main()
        .define(lazy.reexport(impls, vec![alias]))
        .unwrap();

    let fast = jit.get::<Nullary>("fast").unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 0);
    assert_eq!(fast(), 8);
    assert_eq!(fast(), 8);
    assert_eq!(count.load(Ordering::Relaxed), 1);
}

#[test]
fn transforms_modules_and_objects() {
    let mut jit = LLJIT::new().unwrap();
    let sizes = Arc::new(AtomicU32::new(0));
    let sum = sizes.clone();
    jit.on_module(|module, _| {
        module.with(|m| {
            m.run(&Pipeline::from("default<O2>"), None, &PassOpts::default())?;
            assert!(!m.to_string().contains("alloca"));

            Ok(())
        })?;

        Ok(module)
    });
    jit.on_object(move |obj| {
        sum.fetch_add(obj.len() as u32, Ordering::Relaxed);

        Ok(obj)
    });
    jit.main()
        .add_module(parse(
            "define i32 @f() {\n  %p = alloca i32\n  store i32 6, ptr %p\n  \
             %x = load i32, ptr %p\n  ret i32 %x\n}\n",
        ))
        .unwrap();

    assert_eq!(call(&jit, "f"), 6);
    assert!(sizes.load(Ordering::Relaxed) > 0);
}

#[test]
fn dumps_objects() {
    let dir = std::env::temp_dir().join(format!("llvr-orc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.to_str().unwrap();

    let mut jit = LLJIT::new().unwrap();
    jit.dump_objects(path);
    let module = SafeModule::new(Context::new(), |ctx| {
        let mut module = llvr_ir::parse(ctx, "define i32 @one() {\n  ret i32 1\n}\n")?;
        // The file has this name, and Windows does not allow `<string>`.
        module.set_name("one");

        Ok(module)
    });
    jit.main().add_module(module.unwrap()).unwrap();
    assert_eq!(call(&jit, "one"), 1);

    let obj = object("define void @f() {\n  ret void\n}\n");
    let len = obj.len();
    let obj = Dump::new(path, "named").write(obj).unwrap();
    assert_eq!(obj.len(), len);
    assert!(dir.join("named.o").exists());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn selects_layers() {
    fn run(jit: Result<LLJIT>) {
        let jit = jit.unwrap();
        jit.main().add_module(constant("one", 1)).unwrap();
        assert_eq!(call(&jit, "one"), 1);
        jit.close().unwrap();
    }

    let link = LLJIT::builder().layer(|s, _| Layer::link(s).unwrap());

    if cfg!(all(windows, target_arch = "aarch64")) {
        // JITLink rejects these objects.
        let jit = link.build().unwrap();
        jit.main().add_module(constant("one", 1)).unwrap();
        assert!(jit.lookup("one").is_err());
    } else {
        run(link.build());
    }

    run(LLJIT::builder().layer(|s, _| Layer::dyld(s, false)).build());
    run(LLJIT::builder()
        .layer(|s, triple| {
            assert!(!triple.is_empty());
            let mut layer = Layer::dyld(s, true);

            if let Some(gdb) = llvr_exec::JitListener::gdb() {
                layer.listen(gdb).unwrap();
            }

            layer
        })
        .build());

    let mut machine = MachineBuilder::host().unwrap();
    let triple = machine.triple().to_string();
    machine.set_triple(&triple);
    run(LLJIT::builder().machine(machine).build());
    run(LLJIT::builder()
        .machine(TargetMachine::host().unwrap())
        .build());
}

#[test]
fn shares_a_context() {
    let modules = SafeModule::group(Context::new(), |ctx| {
        (0..4)
            .map(|i| {
                let ir = format!("define i32 @f{i}() {{\n  ret i32 {i}\n}}\n");
                llvr_ir::parse(ctx, &ir)
            })
            .collect()
    })
    .unwrap();

    let jit = LLJIT::new().unwrap();
    std::thread::scope(|s| {
        for module in modules {
            let jit = &jit;
            s.spawn(move || {
                let func = module
                    .with(|m| Ok(m.funcs().next().unwrap().name().to_owned()))
                    .unwrap();
                jit.main().add_module(module).unwrap();
                assert_eq!(format!("f{}", call(jit, &func)), func);
            });
        }
    });

    let ctx = Context::new();
    let module = llvr_ir::parse(&ctx, "define i32 @g() {\n  ret i32 5\n}\n").unwrap();
    jit.main()
        .add_module(SafeModule::copy(&module).unwrap())
        .unwrap();
    assert_eq!(call(&jit, "g"), 5);
}

#[test]
fn links_without_transforming() {
    let mut jit = LLJIT::new().unwrap();
    jit.on_object(|_| Err(Error::new("transformed")));
    let lib = jit.add_bare_dylib("bare").unwrap();
    assert!(jit.add_bare_dylib("bare").is_err());

    let tracker = lib.tracker();
    lib.link_object(object("define i32 @one() {\n  ret i32 1\n}\n"))
        .unwrap();
    tracker
        .link_object(object("define i32 @two() {\n  ret i32 2\n}\n"))
        .unwrap();
    lib.add_object(object("define i32 @three() {\n  ret i32 3\n}\n"))
        .unwrap();

    assert_eq!(lib.get::<Nullary>("one").unwrap()(), 1);
    assert_eq!(lib.get::<Nullary>("two").unwrap()(), 2);
    assert!(lib.get::<Nullary>("three").is_err());
    tracker.remove().unwrap();

    assert!(lib.lookup("two").is_err());
}

#[test]
#[should_panic(expected = "cannot be transferred")]
fn keeps_the_default_tracker() {
    let jit = LLJIT::new().unwrap();
    let to = jit.main().tracker();
    jit.main().default_tracker().transfer(&to);
}
