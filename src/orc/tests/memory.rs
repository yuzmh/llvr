//! Memory managers of a layer.

use std::{
    alloc::Layout,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use llvr_core::{Context, Result};
use llvr_exec::MemoryManager;
use llvr_orc::{LLJIT, SafeModule};

/// Allocates every section from pages that are writable and executable.
struct Pages {
    list: Vec<(*mut u8, Layout)>,
    dropped: Arc<AtomicU32>,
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
    let shared = dropped.clone();
    let jit = LLJIT::builder()
        .layer(move |s, _| {
            let dropped = shared.clone();

            llvr_orc::Layer::dyld_with(s, move || Pages {
                list: Vec::new(),
                dropped: dropped.clone(),
            })
        })
        .build()
        .unwrap();
    let ctx = Context::new();
    let module = llvr_ir::parse(&ctx, "@count = global i32 5").unwrap();
    jit.main()
        .add_module(SafeModule::copy(&module).unwrap())
        .unwrap();

    // SAFETY: the variable has this type.
    let count = unsafe { jit.get::<*const i32>("count") }.unwrap();
    // SAFETY: the JIT keeps the variable.
    assert_eq!(unsafe { **count }, 5);
    drop(jit);
    assert_eq!(dropped.load(Ordering::Relaxed), 1);
}
