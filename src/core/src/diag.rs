//! Diagnostics.

use std::fmt;
use std::marker::PhantomData;

use llvm_sys::core::{LLVMGetDiagInfoDescription, LLVMGetDiagInfoSeverity};
use llvm_sys::prelude::LLVMDiagnosticInfoRef;

use crate::error::Message;
use crate::kind::Severity;

/// A diagnostic, valid only while its handler runs.
pub struct Diagnostic<'a> {
    raw: LLVMDiagnosticInfoRef,
    life: PhantomData<&'a ()>,
}

impl Diagnostic<'_> {
    /// Borrows a raw diagnostic.
    ///
    /// # Safety
    ///
    /// `raw` must be valid during the inferred lifetime.
    pub unsafe fn from_raw(raw: LLVMDiagnosticInfoRef) -> Self {
        Self {
            raw,
            life: PhantomData,
        }
    }

    /// Returns the raw diagnostic.
    pub fn as_raw(&self) -> LLVMDiagnosticInfoRef {
        self.raw
    }

    /// Returns the severity.
    pub fn severity(&self) -> Severity {
        // SAFETY: the diagnostic is valid.
        unsafe { LLVMGetDiagInfoSeverity(self.raw).into() }
    }

    /// Returns the message.
    pub fn message(&self) -> Message {
        // SAFETY: the diagnostic is valid and the string is owned.
        unsafe { Message::from_raw(LLVMGetDiagInfoDescription(self.raw)) }
    }
}

impl fmt::Display for Diagnostic<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl fmt::Debug for Diagnostic<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.severity(), self.message())
    }
}
