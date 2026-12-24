//! The BLAKE3 hash function of LLVM.

use std::fmt;
use std::mem::MaybeUninit;

use llvm_sys::blake3::*;

use crate::error::ctext;

/// The size of a hash in bytes.
pub const HASH_LEN: usize = LLVM_BLAKE3_OUT_LEN;

/// The size of a key in bytes.
pub const KEY_LEN: usize = LLVM_BLAKE3_KEY_LEN;

/// Computes a hash from parts of the input.
pub struct Blake3(llvm_blake3_hasher);

/// Returns the version of the implementation.
pub fn version() -> &'static str {
    // SAFETY: the string is static.
    unsafe { ctext(llvm_blake3_version()) }
}

/// Hashes bytes.
pub fn hash(bytes: impl AsRef<[u8]>) -> [u8; HASH_LEN] {
    let mut hasher = Blake3::new();
    hasher.update(bytes);

    hasher.finish()
}

impl Blake3 {
    fn init(f: impl FnOnce(*mut llvm_blake3_hasher)) -> Self {
        let mut raw = MaybeUninit::uninit();
        f(raw.as_mut_ptr());

        // SAFETY: every caller initializes the state.
        Self(unsafe { raw.assume_init() })
    }

    /// Starts an ordinary hash.
    pub fn new() -> Self {
        // SAFETY: the pointer is valid for writes.
        Self::init(|p| unsafe { llvm_blake3_hasher_init(p) })
    }

    /// Starts a keyed hash.
    pub fn keyed(key: &[u8; KEY_LEN]) -> Self {
        // SAFETY: LLVM reads exactly this number of bytes.
        Self::init(|p| unsafe { llvm_blake3_hasher_init_keyed(p, key.as_ptr()) })
    }

    /// Starts the derivation of a key for a context.
    pub fn derive(context: impl AsRef<[u8]>) -> Self {
        let context = context.as_ref();

        // SAFETY: the pointer and length describe the context.
        Self::init(|p| unsafe {
            llvm_blake3_hasher_init_derive_key_raw(p, context.as_ptr().cast(), context.len())
        })
    }

    /// Adds input.
    pub fn update(&mut self, bytes: impl AsRef<[u8]>) {
        let bytes = bytes.as_ref();

        // SAFETY: the pointer and length describe the input.
        unsafe { llvm_blake3_hasher_update(&mut self.0, bytes.as_ptr().cast(), bytes.len()) }
    }

    /// Returns the hash of the input so far.
    pub fn finish(&self) -> [u8; HASH_LEN] {
        let mut out = [0; HASH_LEN];

        // SAFETY: LLVM only reads the state, and fills the buffer.
        unsafe {
            llvm_blake3_hasher_finalize((&raw const self.0).cast_mut(), out.as_mut_ptr(), out.len())
        }

        out
    }

    /// Fills a buffer from the unlimited output, starting at an offset.
    pub fn fill(&self, offset: u64, out: &mut [u8]) {
        // SAFETY: as for `finish`.
        unsafe {
            llvm_blake3_hasher_finalize_seek(
                (&raw const self.0).cast_mut(),
                offset,
                out.as_mut_ptr(),
                out.len(),
            )
        }
    }

    /// Forgets the input, but not the key or context.
    pub fn reset(&mut self) {
        // SAFETY: the state is valid.
        unsafe { llvm_blake3_hasher_reset(&mut self.0) }
    }
}

impl Default for Blake3 {
    fn default() -> Self {
        Self::new()
    }
}

impl Clone for Blake3 {
    fn clone(&self) -> Self {
        // SAFETY: the state is plain data.
        Self(unsafe { std::ptr::read(&self.0) })
    }
}

impl fmt::Debug for Blake3 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Blake3")
    }
}
