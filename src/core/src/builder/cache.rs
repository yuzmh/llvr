//! Memory of the operands that a builder has checked.

use std::cell::Cell;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};

use llvm_sys::prelude::*;

/// Counts the deletions of values in this process.
///
/// LLVM reuses the address of a deleted value, so a deletion invalidates every
/// cache. It is global because a builder may move between threads.
static EPOCH: AtomicU32 = AtomicU32::new(0);

/// Records that a value was deleted or moved out of its function.
pub fn invalidate() {
    EPOCH.fetch_add(1, Ordering::Relaxed);
}

/// Slots of the cache. `benches/build.rs` compares sizes: fewer than 64 miss often.
const LEN: usize = 256;

type Slot = Cell<(LLVMValueRef, LLVMTypeRef)>;

/// Maps values that a function may use to their types, by address.
///
/// Asking LLVM who owns an operand takes three calls. Most operands were made or
/// used a few instructions before, so a small direct-mapped cache answers instead.
pub struct Cache {
    epoch: Cell<u32>,
    slots: [Slot; LEN],
}

impl Cache {
    pub fn new() -> Self {
        Self {
            epoch: Cell::new(EPOCH.load(Ordering::Relaxed)),
            slots: [const { Cell::new((null_mut(), null_mut())) }; LEN],
        }
    }

    fn slot(&self, v: LLVMValueRef) -> &Slot {
        // Values are aligned to at least eight bytes, and usually larger.
        &self.slots[(v.addr() >> 4 ^ v.addr() >> 11) % LEN]
    }

    /// Returns the type of a remembered value.
    #[inline]
    pub fn get(&self, v: LLVMValueRef) -> Option<LLVMTypeRef> {
        if self.epoch.get() != EPOCH.load(Ordering::Relaxed) {
            self.clear();
        }

        let (key, ty) = self.slot(v).get();
        (key == v).then_some(ty)
    }

    #[inline]
    pub fn set(&self, v: LLVMValueRef, ty: LLVMTypeRef) {
        self.slot(v).set((v, ty));
    }

    /// Forgets every value.
    #[cold]
    pub fn clear(&self) {
        self.epoch.set(EPOCH.load(Ordering::Relaxed));

        for slot in &self.slots {
            slot.set((null_mut(), null_mut()));
        }
    }
}
