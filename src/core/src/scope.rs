//! Synchronization scopes of atomic instructions.

use std::marker::PhantomData;

use llvm_sys::{core::LLVMGetSyncScopeID, prelude::*};

use crate::ctx::Context;

/// The threads that an atomic instruction synchronizes with.
///
/// Contexts number the scopes that targets define, so the handle also carries
/// the context.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SyncScope<'c> {
    id: u32,
    ctx: LLVMContextRef,
    life: PhantomData<&'c Context>,
}

impl<'c> SyncScope<'c> {
    /// Signal handlers of the same thread.
    pub const THREAD: Self = Self::fixed(0);
    /// Every thread of the system.
    pub const SYSTEM: Self = Self::fixed(1);

    const fn fixed(id: u32) -> Self {
        Self {
            id,
            ctx: std::ptr::null_mut(),
            life: PhantomData,
        }
    }

    /// Wraps an identifier.
    ///
    /// # Safety
    ///
    /// `ctx` must have registered the scope and outlive the inferred lifetime.
    pub unsafe fn from_raw(id: u32, ctx: LLVMContextRef) -> Self {
        // Every context has the first two scopes.
        if id < 2 {
            return Self::fixed(id);
        }

        Self {
            id,
            ctx,
            life: PhantomData,
        }
    }

    /// Returns the identifier.
    pub fn as_raw(self) -> u32 {
        self.id
    }

    /// Checks that a context has the scope and returns its identifier.
    #[track_caller]
    pub(crate) fn id_in(self, ctx: LLVMContextRef) -> u32 {
        assert!(
            self.ctx.is_null() || self.ctx == ctx,
            "the scope belongs to another context"
        );

        self.id
    }
}

impl Context {
    /// Returns a synchronization scope such as `"agent"`, registering it if
    /// needed.
    pub fn sync_scope(&self, name: &str) -> SyncScope<'_> {
        // SAFETY: the pointer and length describe `name`, and the identifier
        // belongs to this context.
        unsafe {
            let id = LLVMGetSyncScopeID(self.as_raw(), name.as_ptr().cast(), name.len());
            SyncScope::from_raw(id, self.as_raw())
        }
    }
}
