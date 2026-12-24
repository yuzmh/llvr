//! Reading.

use std::{fmt, marker::PhantomData};

use llvm_sys::remarks::*;
use llvr_core::{Error, Result, raw::ctext};

use crate::Remark;

/// Returns the version of the interface to remarks.
pub fn version() -> u32 {
    // Only libRemarks has the function that returns it.
    REMARKS_API_VERSION
}

/// Reads remarks that LLVM has serialized.
pub struct Parser<'b> {
    raw: LLVMRemarkParserRef,
    life: PhantomData<&'b [u8]>,
}

impl<'b> Parser<'b> {
    /// Reads YAML.
    pub fn yaml(bytes: &'b [u8]) -> Self {
        // SAFETY: the bytes outlive the parser.
        let raw = unsafe { LLVMRemarkParserCreateYAML(bytes.as_ptr().cast(), bytes.len() as u64) };

        Self {
            raw,
            life: PhantomData,
        }
    }

    /// Reads the bitstream format.
    pub fn bitstream(bytes: &'b [u8]) -> Self {
        // SAFETY: the bytes outlive the parser.
        let raw =
            unsafe { LLVMRemarkParserCreateBitstream(bytes.as_ptr().cast(), bytes.len() as u64) };

        Self {
            raw,
            life: PhantomData,
        }
    }

    /// Returns the raw parser.
    pub fn as_raw(&self) -> LLVMRemarkParserRef {
        self.raw
    }

    /// Reads the remaining remarks, up to and including the first error.
    pub fn remarks(&self) -> impl Iterator<Item = Result<Remark<'_>>> {
        std::iter::from_fn(move || {
            // SAFETY: the parser is valid, and the message is copied.
            unsafe {
                if LLVMRemarkParserHasError(self.raw) != 0 {
                    return None;
                }

                let raw = LLVMRemarkParserGetNext(self.raw);

                if LLVMRemarkParserHasError(self.raw) != 0 {
                    let msg = ctext(LLVMRemarkParserGetErrorMessage(self.raw));
                    return Some(Err(Error::new(msg)));
                }

                (!raw.is_null()).then_some(Ok(Remark::from_raw(raw)))
            }
        })
    }
}

impl Drop for Parser<'_> {
    fn drop(&mut self) {
        // SAFETY: the parser is owned.
        unsafe { LLVMRemarkParserDispose(self.raw) }
    }
}

impl fmt::Debug for Parser<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Parser({:p})", self.raw)
    }
}
