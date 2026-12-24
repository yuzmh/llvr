//! Errors and LLVM-owned strings.

use std::{
    ffi::{CStr, c_char},
    fmt,
    mem::MaybeUninit,
    ops::Deref,
};

use llvm_sys::{
    core::{LLVMCreateMessage, LLVMDisposeMessage},
    error::{
        LLVMConsumeError, LLVMCreateStringError, LLVMDisposeErrorMessage, LLVMErrorRef,
        LLVMGetErrorMessage, LLVMGetErrorTypeId, LLVMGetStringErrorTypeId,
    },
};

/// The result of a fallible LLVM operation.
pub type Result<T> = std::result::Result<T, Error>;

/// An error reported by LLVM or by a checked precondition of this crate.
#[derive(Clone, PartialEq, Eq)]
pub struct Error {
    msg: Box<str>,
}

impl Error {
    /// Creates an error from a message.
    pub fn new(msg: impl Into<String>) -> Self {
        Self {
            msg: msg.into().into_boxed_str(),
        }
    }

    /// Returns the message.
    pub fn message(&self) -> &str {
        &self.msg
    }

    /// Consumes an `LLVMErrorRef`, turning null into success.
    ///
    /// # Safety
    ///
    /// `raw` must be null or an owned, unconsumed error.
    pub unsafe fn check(raw: LLVMErrorRef) -> Result<()> {
        if raw.is_null() {
            return Ok(());
        }

        // SAFETY: `raw` is owned. Taking the message consumes the error, and the
        // message is released with its dedicated function after being copied.
        unsafe {
            let msg = LLVMGetErrorMessage(raw);
            let text = CStr::from_ptr(msg).to_string_lossy().into_owned();
            LLVMDisposeErrorMessage(msg);

            Err(Self::new(text))
        }
    }

    /// Creates an owned `LLVMErrorRef`, for callbacks that report failures to LLVM.
    ///
    /// The caller must hand it to LLVM or release it with [`Error::discard`].
    pub fn into_raw(self) -> LLVMErrorRef {
        // SAFETY: LLVM copies the NUL-terminated message.
        with_cstr(&self.msg, |p| unsafe { LLVMCreateStringError(p) })
    }

    /// Releases an `LLVMErrorRef` without reading it.
    ///
    /// # Safety
    ///
    /// `raw` must be an owned, unconsumed error or null.
    pub unsafe fn discard(raw: LLVMErrorRef) {
        // SAFETY: guaranteed by the caller.
        unsafe { LLVMConsumeError(raw) }
    }

    /// Reports whether `raw` is a plain string error.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid, unconsumed error.
    pub unsafe fn is_string(raw: LLVMErrorRef) -> bool {
        // SAFETY: guaranteed by the caller; reading the type does not consume it.
        unsafe { LLVMGetErrorTypeId(raw) == LLVMGetStringErrorTypeId() }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.msg)
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Error({:?})", self.msg)
    }
}

impl std::error::Error for Error {}

/// A string allocated by LLVM and released on drop.
///
/// It avoids copying the often large results of IR printing.
pub struct Message {
    raw: *mut c_char,
}

impl Message {
    /// Copies `text` into an LLVM-owned string.
    pub fn new(text: &str) -> Self {
        // SAFETY: LLVM duplicates the NUL-terminated input.
        with_cstr(text, |p| unsafe {
            Self {
                raw: LLVMCreateMessage(p),
            }
        })
    }

    /// Takes ownership of a string that `LLVMDisposeMessage` releases.
    ///
    /// # Safety
    ///
    /// `raw` must be null or an owned, NUL-terminated LLVM message.
    pub unsafe fn from_raw(raw: *mut c_char) -> Self {
        Self { raw }
    }

    /// Returns the bytes, which LLVM does not guarantee to be UTF-8.
    pub fn as_bytes(&self) -> &[u8] {
        if self.raw.is_null() {
            return &[];
        }

        // SAFETY: non-null messages are NUL-terminated and live as long as `self`.
        unsafe { CStr::from_ptr(self.raw).to_bytes() }
    }
}

impl Deref for Message {
    type Target = str;

    /// Returns the text up to the first byte that is not UTF-8.
    fn deref(&self) -> &str {
        utf8(self.as_bytes())
    }
}

impl Drop for Message {
    fn drop(&mut self) {
        // SAFETY: `raw` is owned; LLVM accepts null.
        unsafe { LLVMDisposeMessage(self.raw) }
    }
}

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self)
    }
}

impl fmt::Debug for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

/// Converts an out-parameter message into an error.
///
/// # Safety
///
/// `msg` must be null or an owned LLVM message.
pub unsafe fn fail(msg: *mut c_char) -> Error {
    // SAFETY: guaranteed by the caller.
    let msg = unsafe { Message::from_raw(msg) };

    Error::new(&*msg)
}

/// Calls `f` with a NUL-terminated copy of `text`.
///
/// Short strings are copied to the stack, so naming values does not allocate.
/// An interior NUL ends the string early, as it would in C.
#[inline]
pub fn with_cstr<R>(text: &str, f: impl FnOnce(*const c_char) -> R) -> R {
    const INLINE: usize = 64;

    if text.is_empty() {
        return f(c"".as_ptr());
    }

    if text.len() < INLINE {
        let mut buf = [const { MaybeUninit::<u8>::uninit() }; INLINE];
        buf[..text.len()].write_copy_of_slice(text.as_bytes());
        buf[text.len()].write(0);

        return f(buf.as_ptr().cast());
    }

    let mut buf = Vec::with_capacity(text.len() + 1);
    buf.extend_from_slice(text.as_bytes());
    buf.push(0);

    f(buf.as_ptr().cast())
}

/// Borrows `len` bytes at `ptr` as text, stopping at the first invalid byte.
///
/// # Safety
///
/// `ptr` must be null or valid for `len` bytes during `'a`.
pub unsafe fn text<'a>(ptr: *const c_char, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        return "";
    }

    // SAFETY: guaranteed by the caller.
    utf8(unsafe { std::slice::from_raw_parts(ptr.cast(), len) })
}

/// Borrows a NUL-terminated string as text, stopping at the first invalid byte.
///
/// # Safety
///
/// `ptr` must be null or NUL-terminated and valid during `'a`.
pub unsafe fn ctext<'a>(ptr: *const c_char) -> &'a str {
    if ptr.is_null() {
        return "";
    }

    // SAFETY: guaranteed by the caller.
    utf8(unsafe { CStr::from_ptr(ptr).to_bytes() })
}

fn utf8(bytes: &[u8]) -> &str {
    match std::str::from_utf8(bytes) {
        Ok(text) => text,
        Err(err) => std::str::from_utf8(&bytes[..err.valid_up_to()]).unwrap_or(""),
    }
}
