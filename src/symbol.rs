//! Typed addresses of compiled code.

use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;

use crate::err::{Error, Result};

/// A function or variable that borrows the JIT with its code.
///
/// It dereferences to `T`, so a function can be called directly. Copying `T`
/// out of it gives up the lifetime.
#[derive(Clone, Copy)]
pub struct Symbol<'j, T> {
    ptr: T,
    life: PhantomData<&'j ()>,
}

impl<T: Copy> Symbol<'_, T> {
    /// Gives a type to an address.
    ///
    /// # Safety
    ///
    /// `T` must be a function pointer or raw pointer that matches the code or
    /// data at the address, which must stay valid during the inferred lifetime.
    ///
    /// # Errors
    ///
    /// Fails if the address is null.
    pub unsafe fn new(addr: u64) -> Result<Self> {
        const {
            assert!(
                size_of::<T>() == size_of::<usize>(),
                "a symbol must have the size of a pointer"
            );
        }

        let addr = usize::try_from(addr)
            .ok()
            .filter(|a| *a != 0)
            .ok_or_else(|| Error::new("the symbol has no address"))?;
        let ptr = std::ptr::with_exposed_provenance::<()>(addr);

        // SAFETY: the sizes match, and the caller chose a type for the address.
        let ptr = unsafe { std::mem::transmute_copy(&ptr) };

        Ok(Self {
            ptr,
            life: PhantomData,
        })
    }
}

impl<T> Deref for Symbol<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.ptr
    }
}

impl<T: fmt::Debug> fmt::Debug for Symbol<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Symbol({:?})", self.ptr)
    }
}
