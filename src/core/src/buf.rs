//! Memory buffers.

use std::{fmt, ops::Deref, path::Path};

use llvm_sys::{core::*, prelude::*};

use crate::error::{Result, fail, with_cstr};

/// An immutable byte buffer owned by LLVM.
///
/// Creating one copies its contents, except with the unsafe [`Buffer::borrow`].
pub struct Buffer {
    raw: LLVMMemoryBufferRef,
}

// SAFETY: the buffer owns immutable bytes and has no thread affinity.
unsafe impl Send for Buffer {}
// SAFETY: every shared access only reads immutable bytes.
unsafe impl Sync for Buffer {}

impl Buffer {
    /// Copies bytes into a named buffer. Parsers report the name in errors.
    pub fn new(bytes: impl AsRef<[u8]>, name: &str) -> Self {
        let bytes = bytes.as_ref();

        // SAFETY: the pointer and length describe `bytes`, which LLVM copies
        // along with a terminating NUL.
        with_cstr(name, |p| unsafe {
            Self::from_raw(LLVMCreateMemoryBufferWithMemoryRangeCopy(
                bytes.as_ptr().cast(),
                bytes.len(),
                p,
            ))
        })
    }

    /// Wraps bytes without copying them.
    ///
    /// # Safety
    ///
    /// The bytes must not change or move while the buffer exists. If LLVM
    /// parses text from it, a NUL must follow the last byte.
    pub unsafe fn borrow(bytes: &[u8], name: &str) -> Self {
        // SAFETY: the caller keeps the bytes valid. LLVM copies the name.
        with_cstr(name, |p| unsafe {
            Self::from_raw(LLVMCreateMemoryBufferWithMemoryRange(
                bytes.as_ptr().cast(),
                bytes.len(),
                p,
                0,
            ))
        })
    }

    /// Reads a file, which LLVM may map instead of copying.
    ///
    /// # Safety
    ///
    /// The file must not change while the buffer exists.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be read.
    pub unsafe fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_string_lossy();
        let (mut raw, mut msg) = (std::ptr::null_mut(), std::ptr::null_mut());

        // SAFETY: the out-parameters are valid; the message is owned on failure.
        with_cstr(&path, |p| unsafe {
            if LLVMCreateMemoryBufferWithContentsOfFile(p, &mut raw, &mut msg) != 0 {
                return Err(fail(msg));
            }

            Ok(Self::from_raw(raw))
        })
    }

    /// Reads standard input until its end.
    ///
    /// # Errors
    ///
    /// Fails if standard input cannot be read.
    pub fn stdin() -> Result<Self> {
        let (mut raw, mut msg) = (std::ptr::null_mut(), std::ptr::null_mut());

        // SAFETY: the out-parameters are valid; the message is owned on failure.
        unsafe {
            if LLVMCreateMemoryBufferWithSTDIN(&mut raw, &mut msg) != 0 {
                return Err(fail(msg));
            }

            Ok(Self::from_raw(raw))
        }
    }

    /// Takes ownership of a raw buffer.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid buffer that nothing else disposes, and its
    /// contents must not change.
    pub unsafe fn from_raw(raw: LLVMMemoryBufferRef) -> Self {
        Self { raw }
    }

    /// Releases ownership of the raw buffer.
    pub fn into_raw(self) -> LLVMMemoryBufferRef {
        let raw = self.raw;
        std::mem::forget(self);

        raw
    }

    /// Returns the raw buffer.
    pub fn as_raw(&self) -> LLVMMemoryBufferRef {
        self.raw
    }
}

impl Deref for Buffer {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        // SAFETY: the buffer owns `len` initialized bytes at a non-null address.
        unsafe {
            std::slice::from_raw_parts(
                LLVMGetBufferStart(self.raw).cast(),
                LLVMGetBufferSize(self.raw),
            )
        }
    }
}

impl AsRef<[u8]> for Buffer {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: the buffer is owned.
        unsafe { LLVMDisposeMemoryBuffer(self.raw) }
    }
}

impl fmt::Debug for Buffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Buffer({} bytes)", self.len())
    }
}
