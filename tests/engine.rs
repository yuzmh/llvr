//! MCJIT and the interpreter, with real execution.

use std::alloc::Layout;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use ollvm::engine::{Engine, EngineOpts, Generic, MemoryManager};
use ollvm::{Context, Error, Module, Result};

const CODE: &str = "@count = global i32 5
@llvm.global_ctors = appending global [1 x { i32, ptr, ptr }] [{ i32, ptr, ptr } { i32 1, ptr @init, ptr null }]

define internal void @init() {
  store i32 6, ptr @count
  ret void
}

define i32 @add(i32 %x, i32 %y) {
  %z = add i32 %x, %y
  ret i32 %z
}

define double @half(double %x) {
  %y = fmul double %x, 5.0e-1
  ret double %y
}

define i32 @seven() {
  ret i32 7
}

define i32 @main(i32 %argc, ptr %argv) {
  ret i32 %argc
}
";

fn module(ctx: &Context) -> Module<'_> {
    Module::parse_str(ctx, CODE).unwrap()
}

#[test]
fn compiles() {
    let ctx = Context::new();
    let engine = Engine::jit(module(&ctx), &EngineOpts::default()).unwrap();

    // SAFETY: the types match, and the code has no undefined behavior.
    unsafe {
        let add = engine.get::<extern "C" fn(i32, i32) -> i32>("add").unwrap();
        assert_eq!(add(20, 22), 42);

        let seven = engine.run("seven", &[]).unwrap();
        assert_eq!(seven.to_int(true), 7);
        assert_eq!(engine.run_main("main", &["a", "b", "c"], &["X=1"]), Ok(3));

        engine.run_constructors();
        let count = engine.get::<*const i32>("count").unwrap();
        assert_eq!(**count, 6);
        engine.run_destructors();

        assert!(engine.run("absent", &[]).is_err());
    }

    assert!(engine.address("absent").is_none());
    assert!(
        engine.machine().unwrap().triple().starts_with("x86_64")
            || cfg!(not(target_arch = "x86_64"))
    );
    assert_eq!(engine.take_error(), None);
}

#[test]
fn interprets() {
    let ctx = Context::new();
    let engine = Engine::interpreter(module(&ctx)).unwrap();
    let (i32, f64) = (ctx.i32(), ctx.f64());
    let (x, y) = (
        Generic::int(i32, 5, false),
        Generic::int(i32, -3i64 as u64, true),
    );

    // SAFETY: the arguments match, and the code has no undefined behavior.
    unsafe {
        let z = engine.run("add", &[&x, &y]).unwrap();
        assert_eq!((z.width(), z.to_int(true)), (32, 2));
        assert!(engine.run("add", &[&x]).is_err());

        let half = engine.run("half", &[&Generic::float(f64, 3.0)]).unwrap();
        assert_eq!(half.to_float(f64), 1.5);

        let count = engine.get::<*const i32>("count").unwrap();
        assert_eq!(**count, 5);
    }

    assert!(engine.machine().is_none());
    assert!(engine.address("add").is_none());

    let mut n = 1;
    let p = Generic::ptr((&raw mut n).cast());
    assert_eq!(p.to_ptr(), (&raw mut n).cast());
}

extern "C" fn host() -> i32 {
    11
}

#[test]
fn moves_modules() {
    let ctx = Context::new();
    let engine = Engine::jit(module(&ctx), &EngineOpts::default()).unwrap();
    let ir = "declare i32 @host()\ndefine i32 @f() {\n  %x = call i32 @host()\n  ret i32 %x\n}\n";
    let mut second = Module::parse_str(&ctx, ir).unwrap();
    second.set_name("second");
    engine.add_module(second).unwrap();
    engine.map("host", host as *const () as u64).unwrap();
    assert!(engine.map("absent", host as *const () as u64).is_err());

    // SAFETY: the type matches.
    let f = unsafe { engine.get::<extern "C" fn() -> i32>("f") }.unwrap();
    assert_eq!(f(), 11);

    let second = engine.remove_module("second").unwrap();
    assert!(second.func("f").is_some());
    assert!(engine.remove_module("second").is_err());
    assert_eq!(f(), 11);

    let other = "target datalayout = \"E\"\n";
    let other = Module::parse_str(&ctx, other).unwrap();
    assert!(engine.add_module(other).is_err());
}

/// Allocates every section from pages that are writable and executable.
struct Pages {
    list: Vec<(*mut u8, Layout)>,
    dropped: Arc<AtomicU32>,
    fail: bool,
}

// SAFETY: the allocations are owned.
unsafe impl Send for Pages {}

impl Pages {
    fn alloc(&mut self, size: usize, align: u32) -> *mut u8 {
        let layout = Layout::from_size_align(size.max(1), align.max(1) as usize).unwrap();

        // SAFETY: the size is not zero.
        let p = unsafe { std::alloc::alloc(layout) };
        self.list.push((p, layout));

        p
    }
}

// SAFETY: allocations are aligned, separate, and released on drop.
unsafe impl MemoryManager for Pages {
    fn code(&mut self, size: usize, align: u32, _: u32, name: &str) -> *mut u8 {
        assert!(!name.is_empty(), "{name}");
        self.alloc(size, align)
    }

    fn data(&mut self, size: usize, align: u32, _: u32, _: &str, _: bool) -> *mut u8 {
        self.alloc(size, align)
    }

    fn finalize(&mut self) -> Result<()> {
        if self.fail {
            return Err(Error::new("cannot protect"));
        }

        Ok(())
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        for (p, layout) in self.list.drain(..) {
            // SAFETY: allocated with this layout.
            unsafe { std::alloc::dealloc(p, layout) };
        }

        self.dropped.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn uses_custom_memory() {
    let dropped = Arc::new(AtomicU32::new(0));
    let pages = |fail| Pages {
        list: Vec::new(),
        dropped: dropped.clone(),
        fail,
    };
    let ctx = Context::new();

    // The code is never run, because the memory is not executable.
    let engine = Engine::jit_with(module(&ctx), &EngineOpts::default(), pages(false)).unwrap();
    // SAFETY: the variable has this type.
    let count = unsafe { engine.get::<*const i32>("count") }.unwrap();
    // SAFETY: the engine keeps the variable.
    assert_eq!(unsafe { **count }, 5);
    drop(engine);
    assert_eq!(dropped.load(Ordering::Relaxed), 1);

    let shared = dropped.clone();
    let jit = ollvm::orc::Jit::builder()
        .layer(move |s, _| {
            let dropped = shared.clone();

            ollvm::orc::Layer::dyld_with(s, move || Pages {
                list: Vec::new(),
                dropped: dropped.clone(),
                fail: false,
            })
        })
        .build()
        .unwrap();
    let module = module(&ctx);
    jit.main()
        .add_module(ollvm::orc::SafeModule::copy(&module).unwrap())
        .unwrap();

    // SAFETY: as above.
    let count = unsafe { jit.get::<*const i32>("count") }.unwrap();
    // SAFETY: as above.
    assert_eq!(unsafe { **count }, 5);
    drop(jit);
    assert_eq!(dropped.load(Ordering::Relaxed), 2);
    drop(pages(true));
}
