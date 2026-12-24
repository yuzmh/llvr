//! Serialized calls of libLTO, which reads and writes global state.

use std::ffi::{CString, c_char, c_int};
use std::sync::{Mutex, PoisonError};

use llvm_sys::lto::{lto_bool_t, lto_get_error_message};
use llvr_core::raw::ctext;
use llvr_core::{Error, Result};

static LOCK: Mutex<()> = Mutex::new(());

/// Uses libLTO, which reads and writes global state.
pub fn locked<R>(f: impl FnOnce() -> R) -> R {
    let _lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);

    f()
}

/// Returns the last error. The caller must hold the lock.
fn last_error() -> Error {
    // SAFETY: the string is null or valid until the next error.
    let msg = unsafe { ctext(lto_get_error_message()) };

    Error::new(if msg.is_empty() { "libLTO failed" } else { msg })
}

/// Runs a function that returns true on failure.
pub fn checked(f: impl FnOnce() -> lto_bool_t) -> Result<()> {
    locked(|| if f() == 0 { Ok(()) } else { Err(last_error()) })
}

/// Runs a function that returns null on failure.
pub fn created<T>(f: impl FnOnce() -> *mut T) -> Result<*mut T> {
    locked(|| {
        let raw = f();

        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(raw)
        }
    })
}

/// Copies a name or path that libLTO refers to for longer than the call.
pub fn owned(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// Passes strings as an array, which LLVM only reads during the call.
pub fn with_strs<R>(list: &[&str], f: impl FnOnce(*const *const c_char, c_int) -> R) -> R {
    let list: Vec<_> = list.iter().map(|s| owned(s)).collect();
    let ptrs: Vec<_> = list.iter().map(|s| s.as_ptr()).collect();

    f(ptrs.as_ptr(), ptrs.len() as c_int)
}
