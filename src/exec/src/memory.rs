//! Memory for compiled code.

use std::ffi::{c_char, c_int, c_uint, c_void};

use llvm_sys::core::LLVMCreateMessage;
use llvm_sys::execution_engine::*;
use llvr_core::Result;
use llvr_core::raw::{ctext, with_cstr};

/// Allocates the sections of compiled code.
///
/// Everything is released by dropping the manager. A panic aborts the process.
///
/// # Safety
///
/// Allocations must have the requested size and alignment, must not overlap,
/// must be writable until [`MemoryManager::finalize`], and must stay valid until
/// the manager is dropped. A failed allocation returns null.
pub unsafe trait MemoryManager: Send + 'static {
    /// Allocates a section for code.
    fn code(&mut self, size: usize, align: u32, id: u32, name: &str) -> *mut u8;

    /// Allocates a section for data.
    fn data(&mut self, size: usize, align: u32, id: u32, name: &str, read_only: bool) -> *mut u8;

    /// Makes the code executable and read-only data read-only.
    ///
    /// # Errors
    ///
    /// Fails if the memory cannot be protected.
    fn finalize(&mut self) -> Result<()>;
}

type State = Box<dyn MemoryManager>;

/// The functions through which LLVM calls a manager.
pub struct Callbacks {
    /// Allocates a section for code.
    pub code: LLVMMemoryManagerAllocateCodeSectionCallback,
    /// Allocates a section for data.
    pub data: LLVMMemoryManagerAllocateDataSectionCallback,
    /// Protects the memory.
    pub finalize: LLVMMemoryManagerFinalizeMemoryCallback,
    /// Releases the manager.
    pub destroy: extern "C" fn(*mut c_void),
}

/// Returns the functions that match the state of [`into_raw`].
///
/// # Safety
///
/// They may only be called with such a state, and not after destroying it.
pub unsafe fn callbacks() -> Callbacks {
    Callbacks {
        code,
        data,
        finalize,
        destroy,
    }
}

/// Moves a manager into the state that the callbacks below receive.
pub fn into_raw(m: impl MemoryManager) -> *mut c_void {
    Box::into_raw(Box::<State>::new(Box::new(m))).cast()
}

/// Borrows the manager of a callback.
///
/// # Safety
///
/// `state` must come from [`into_raw`] and not be destroyed yet. Nothing else may
/// use it during `'a`.
unsafe fn state<'a>(state: *mut c_void) -> &'a mut State {
    // SAFETY: guaranteed by the caller.
    unsafe { &mut *state.cast::<State>() }
}

/// Allocates a section for code.
extern "C" fn code(
    data: *mut c_void,
    size: usize,
    align: c_uint,
    id: c_uint,
    name: *const c_char,
) -> *mut u8 {
    // SAFETY: LLVM passes the registered state and a valid name.
    unsafe { state(data).code(size, align, id, ctext(name)) }
}

/// Allocates a section for data.
extern "C" fn data(
    data: *mut c_void,
    size: usize,
    align: c_uint,
    id: c_uint,
    name: *const c_char,
    read_only: c_int,
) -> *mut u8 {
    // SAFETY: as for `code`.
    unsafe { state(data).data(size, align, id, ctext(name), read_only != 0) }
}

/// Protects the memory.
extern "C" fn finalize(data: *mut c_void, msg: *mut *mut c_char) -> c_int {
    // SAFETY: LLVM passes the registered state, and releases the message with
    // `free`, as `LLVMDisposeMessage` does.
    unsafe {
        let Err(e) = state(data).finalize() else {
            return 0;
        };

        if !msg.is_null() {
            *msg = with_cstr(e.message(), |p| LLVMCreateMessage(p));
        }
    }

    1
}

/// Releases the manager.
extern "C" fn destroy(data: *mut c_void) {
    // SAFETY: LLVM passes ownership of the registered state.
    drop(unsafe { Box::from_raw(data.cast::<State>()) });
}
