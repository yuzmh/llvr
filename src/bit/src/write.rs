//! Writing.

#[cfg(unix)]
use std::os::fd::{AsFd, AsRawFd};
use std::path::Path;

#[cfg(unix)]
use llvm_sys::bit_writer::LLVMWriteBitcodeToFD;
use llvm_sys::bit_writer::{LLVMWriteBitcodeToFile, LLVMWriteBitcodeToMemoryBuffer};
use llvr_core::raw::with_cstr;
use llvr_core::{Buffer, Error, Module, Result};

/// Encodes a module as bitcode.
pub fn write(module: &Module<'_>) -> Buffer {
    // SAFETY: the module is valid and the buffer is owned.
    unsafe { Buffer::from_raw(LLVMWriteBitcodeToMemoryBuffer(module.as_raw())) }
}

/// Writes bitcode to a file.
///
/// # Errors
///
/// Fails if the file cannot be written.
pub fn write_file(module: &Module<'_>, path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref().to_string_lossy();

    // SAFETY: the module is valid.
    if with_cstr(&path, |p| unsafe {
        LLVMWriteBitcodeToFile(module.as_raw(), p)
    }) != 0
    {
        return Err(Error::new(format!("cannot write `{path}`")));
    }

    Ok(())
}

/// Writes bitcode to an open file, pipe or socket, which stays open.
///
/// LLVM terminates the process if writing fails.
#[cfg(unix)]
pub fn write_fd(module: &Module<'_>, fd: impl AsFd) {
    // SAFETY: the module is valid, and the descriptor is open during the call.
    // The result is always zero.
    unsafe { LLVMWriteBitcodeToFD(module.as_raw(), fd.as_fd().as_raw_fd(), 0, 0) };
}
