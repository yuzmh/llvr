//! Diagnostics, and errors made of them.

use std::{
    ffi::c_void,
    fmt::{self, Write},
    marker::PhantomData,
};

use llvr_core::{Error, Result, Severity};

use crate::{Loc, sys::*};

/// A diagnostic, valid only while its handler runs.
///
/// `Display` writes the place, if it is known, the message and the notes.
pub struct Diagnostic<'a> {
    raw: MlirDiagnostic,
    life: PhantomData<&'a ()>,
}

impl<'a> Diagnostic<'a> {
    pub(crate) fn from_raw(raw: MlirDiagnostic) -> Self {
        Self {
            raw,
            life: PhantomData,
        }
    }

    /// Returns the severity.
    pub fn severity(&self) -> Severity {
        // SAFETY: the diagnostic is valid.
        match unsafe { mlirDiagnosticGetSeverity(self.raw) } {
            MlirDiagnosticSeverity::MlirDiagnosticError => Severity::Error,
            MlirDiagnosticSeverity::MlirDiagnosticWarning => Severity::Warning,
            MlirDiagnosticSeverity::MlirDiagnosticNote => Severity::Note,
            MlirDiagnosticSeverity::MlirDiagnosticRemark => Severity::Remark,
        }
    }

    /// Returns the place that the diagnostic is about.
    pub fn loc(&self) -> Loc<'a> {
        // SAFETY: the diagnostic is valid.
        unsafe { Loc::from_raw(mlirDiagnosticGetLocation(self.raw)) }
    }

    /// Iterates over the notes that explain it.
    pub fn notes(&self) -> impl ExactSizeIterator<Item = Diagnostic<'a>> {
        let raw = self.raw;
        // SAFETY: the diagnostic is valid.
        let count = unsafe { mlirDiagnosticGetNumNotes(raw) };

        // SAFETY: the position is below the number of notes.
        (0..count as usize)
            .map(move |k| Self::from_raw(unsafe { mlirDiagnosticGetNote(raw, k as isize) }))
    }
}

impl fmt::Display for Diagnostic<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let loc = self.loc();

        if !loc.is_unknown() {
            write!(f, "{loc}: ")?;
        }

        // SAFETY: the diagnostic is valid.
        crate::handle::print(f, |call, data| unsafe {
            mlirDiagnosticPrint(self.raw, call, data)
        })?;

        for note in self.notes() {
            write!(f, "\nnote: {note}")?;
        }

        Ok(())
    }
}

/// Runs `f`, and makes one error of those that MLIR reports if there is no result.
pub fn catch<T>(ctx: MlirContext, f: impl FnOnce() -> Option<T>) -> Result<T> {
    extern "C" fn collect(raw: MlirDiagnostic, data: *mut c_void) -> MlirLogicalResult {
        let diag = Diagnostic::from_raw(raw);

        // The handler of the user takes the others.
        if diag.severity() != Severity::Error {
            return MlirLogicalResult { value: 0 };
        }

        // SAFETY: `data` is the string below. MLIR reports one diagnostic at a time.
        let text = unsafe { &mut *data.cast::<String>() };
        let line = if text.is_empty() { "" } else { "\n" };
        write!(text, "{line}{diag}").expect("writing to a string succeeds");

        MlirLogicalResult { value: 1 }
    }

    let mut text = String::new();

    // SAFETY: the string outlives the handler, and only the handler uses it meanwhile.
    let out = unsafe {
        let id = mlirContextAttachDiagnosticHandler(ctx, collect, (&raw mut text).cast(), None);
        let out = f();
        mlirContextDetachDiagnosticHandler(ctx, id);

        out
    };

    out.ok_or_else(|| {
        if text.is_empty() {
            text.push_str("MLIR gives no reason");
        }

        Error::new(text)
    })
}
