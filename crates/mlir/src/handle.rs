//! What all handles have in common.

use std::{
    ffi::c_void,
    fmt::{Formatter, Result, Write},
};

use llvr_core::raw::text;

use crate::sys::{MlirStringCallback, MlirStringRef};

/// Defines a copied pointer that borrows its owner.
macro_rules! handle {
    ($(#[$doc:meta])* $name:ident, $raw:ident) => {
        $(#[$doc])*
        #[repr(transparent)]
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name<'c> {
            raw: crate::sys::$raw,
            life: std::marker::PhantomData<&'c crate::Context>,
        }

        impl<'c> $name<'c> {
            /// Wraps a raw handle.
            ///
            /// # Contract
            ///
            /// `raw` must be valid, and its owner must outlive the inferred lifetime.
            #[inline]
            pub fn from_raw(raw: crate::sys::$raw) -> Self {
                debug_assert!(!raw.ptr.is_null());

                Self {
                    raw,
                    life: std::marker::PhantomData,
                }
            }

            /// Returns the raw handle.
            #[inline]
            pub fn as_raw(self) -> crate::sys::$raw {
                self.raw
            }

            /// Wraps a raw handle that may be null.
            #[inline]
            #[allow(dead_code, reason = "some handles are never null")]
            pub(crate) fn wrap(raw: crate::sys::$raw) -> Option<Self> {
                (!raw.ptr.is_null()).then(|| Self::from_raw(raw))
            }
        }
    };
}

/// Implements `Display` and `Debug` with the printer of MLIR.
macro_rules! print {
    ($name:ident, $f:ident) => {
        impl std::fmt::Display for $name<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                // SAFETY: the handle is valid.
                crate::handle::print(f, |call, data| unsafe {
                    crate::sys::$f(self.raw, call, data)
                })
            }
        }

        impl std::fmt::Debug for $name<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::fmt::Display::fmt(self, f)
            }
        }
    };
}

/// Defines functions for operations whose only result has the type of the operands.
#[allow(unused_macros, reason = "it is for the dialects")]
macro_rules! ops {
    ($args:tt $($(#[$doc:meta])* $name:ident = $op:literal;)*) => {
        $(ops! { @one $args $(#[$doc])* $name = $op })*
    };

    (@one ($first:ident $(, $more:ident)*) $(#[$doc:meta])* $name:ident = $op:literal) => {
        $(#[$doc])*
        pub fn $name<'m>(
            b: &crate::Builder<'m>,
            $first: crate::Value<'m>,
            $($more: crate::Value<'m>,)*
        ) -> crate::Value<'m> {
            b.op($op)
                .operands(&[$first $(, $more)*])
                .results(&[$first.ty()])
                .build()
                .result(0)
        }
    };
}

/// Lets MLIR print into a formatter, without a string between them.
pub fn print(f: &mut Formatter<'_>, run: impl FnOnce(MlirStringCallback, *mut c_void)) -> Result {
    extern "C" fn write(part: MlirStringRef, data: *mut c_void) {
        // SAFETY: `data` is the sink below, which `print` keeps for the whole call.
        let (f, out) = unsafe { &mut *data.cast::<(&mut Formatter<'_>, Result)>() };

        if out.is_ok() {
            *out = f.write_str(text(part.data, part.length));
        }
    }

    let mut sink = (f, Ok(()));
    run(write, (&raw mut sink).cast());

    sink.1
}

impl MlirStringRef {
    /// Borrows text for a call.
    pub(crate) fn new(text: &str) -> Self {
        Self {
            data: text.as_ptr().cast(),
            length: text.len(),
        }
    }

    /// Returns text that lives as long as its context.
    pub(crate) fn text<'c>(self) -> &'c str {
        text(self.data, self.length)
    }
}
