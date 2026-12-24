//! Dumping of objects.

use std::fmt;

use llvm_sys::orc2::*;
use llvr_core::raw::with_cstr;
use llvr_core::{Buffer, Error, Result};

/// Writes objects to files with unique names.
pub struct Dump(LLVMOrcDumpObjectsRef);

// SAFETY: the object only holds paths.
unsafe impl Send for Dump {}

impl Dump {
    /// Writes to a directory. An empty stem uses the identifier of each object.
    pub fn new(dir: &str, stem: &str) -> Self {
        // SAFETY: LLVM copies both strings.
        with_cstr(dir, |d| {
            with_cstr(stem, |s| unsafe { Self(LLVMOrcCreateDumpObjects(d, s)) })
        })
    }

    /// Writes an object and returns it.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be written.
    pub fn write(&mut self, obj: Buffer) -> Result<Buffer> {
        let mut raw = obj.into_raw();

        // SAFETY: LLVM borrows the buffer, or sets it to null on failure.
        unsafe {
            let out = Error::check(LLVMOrcDumpObjects_CallOperator(self.0, &mut raw));

            if raw.is_null() {
                return Err(out.err().unwrap_or_else(|| Error::new("no object")));
            }

            let obj = Buffer::from_raw(raw);
            out.map(|()| obj)
        }
    }
}

impl Drop for Dump {
    fn drop(&mut self) {
        // SAFETY: the object is owned.
        unsafe { LLVMOrcDisposeDumpObjects(self.0) }
    }
}

impl fmt::Debug for Dump {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Dump({:p})", self.0)
    }
}
