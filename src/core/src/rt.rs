//! Process-wide state of LLVM.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr::NonNull;
use std::sync::RwLock;

use llvm_sys::core::{LLVMGetVersion, LLVMIsMultithreaded, LLVMShutdown};
use llvm_sys::error_handling::*;
use llvm_sys::support::*;

use crate::error::{Error, Result, with_cstr};

type Handler = Box<dyn Fn(&str) + Send + Sync>;

static HANDLER: RwLock<Option<Handler>> = RwLock::new(None);

/// Returns the major, minor and patch version of the linked LLVM.
pub fn version() -> (u32, u32, u32) {
    let (mut major, mut minor, mut patch) = (0, 0, 0);

    // SAFETY: the out-parameters are valid.
    unsafe { LLVMGetVersion(&mut major, &mut minor, &mut patch) };

    (major, minor, patch)
}

/// Reports whether LLVM was built with support for threads.
pub fn is_multithreaded() -> bool {
    // SAFETY: always valid.
    unsafe { LLVMIsMultithreaded() != 0 }
}

/// Releases the global state of LLVM.
///
/// # Safety
///
/// No LLVM object may exist, and LLVM must not be used afterwards.
pub unsafe fn shutdown() {
    // SAFETY: guaranteed by the caller.
    unsafe { LLVMShutdown() }
}

/// Installs a function to call before a fatal error exits the process.
///
/// A fatal error always terminates the process: the handler can report it but
/// not recover. A panic in the handler aborts, and so may another call of this
/// function from the handler.
pub fn on_fatal(f: impl Fn(&str) + Send + Sync + 'static) {
    extern "C" fn call(reason: *const c_char) {
        // SAFETY: LLVM passes a NUL-terminated string.
        let reason = unsafe { CStr::from_ptr(reason) }.to_string_lossy();

        if let Ok(guard) = HANDLER.read()
            && let Some(f) = &*guard
        {
            f(&reason);
        }
    }

    let mut guard = HANDLER.write().unwrap_or_else(|e| e.into_inner());
    let first = guard.is_none();
    *guard = Some(Box::new(f));

    if first {
        // SAFETY: LLVM must not have a handler already, so an unknown one is
        // removed first. The lock serializes both calls.
        unsafe {
            LLVMResetFatalErrorHandler();
            LLVMInstallFatalErrorHandler(Some(call));
        }
    }
}

/// Removes the fatal error handler.
pub fn clear_fatal() {
    let mut guard = HANDLER.write().unwrap_or_else(|e| e.into_inner());
    *guard = None;

    // SAFETY: always valid; the lock serializes access.
    unsafe { LLVMResetFatalErrorHandler() }
}

/// Prints a stack trace when the process crashes.
pub fn enable_stack_trace() {
    // SAFETY: always valid.
    unsafe { LLVMEnablePrettyStackTrace() }
}

/// Parses LLVM command line options. The first argument is the program name.
///
/// # Safety
///
/// Options are global and unsynchronized: no other thread may use LLVM during
/// the call. An invalid option terminates the process.
pub unsafe fn parse_options(args: &[&str], overview: &str) {
    let args: Vec<CString> = args
        .iter()
        .map(|a| CString::new(a.replace('\0', "")).unwrap_or_default())
        .collect();
    let ptrs: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();

    // SAFETY: the array has `argc` valid strings, which LLVM copies.
    with_cstr(overview, |p| unsafe {
        LLVMParseCommandLineOptions(ptrs.len() as c_int, ptrs.as_ptr(), p)
    })
}

/// Loads a dynamic library for the rest of the process.
///
/// # Safety
///
/// Loading runs the initializers of the library.
///
/// # Errors
///
/// Fails if the library cannot be loaded.
pub unsafe fn load_library(path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref().to_string_lossy();

    // SAFETY: guaranteed by the caller.
    if with_cstr(&path, |p| unsafe { LLVMLoadLibraryPermanently(p) }) != 0 {
        return Err(Error::new(format!("cannot load `{path}`")));
    }

    Ok(())
}

/// Looks up a symbol of the process, its libraries, or [`add_symbol`].
pub fn find_symbol(name: &str) -> Option<NonNull<c_void>> {
    // SAFETY: the result is null if there is no such symbol.
    NonNull::new(with_cstr(name, |p| unsafe {
        LLVMSearchForAddressOfSymbol(p)
    }))
}

/// Defines a symbol for code compiled in this process.
///
/// # Safety
///
/// The address must stay valid, and have the type that its users expect.
pub unsafe fn add_symbol(name: &str, addr: *mut c_void) {
    // SAFETY: guaranteed by the caller.
    with_cstr(name, |p| unsafe { LLVMAddSymbol(p, addr) })
}
