//! Remarks.

use std::fmt;
use std::marker::PhantomData;

use llvm_sys::remarks::*;
use llvr_core::raw::text;

llvr_core::mirror! {
    /// What a remark reports.
    Kind = LLVMRemarkType {
        Unknown = LLVMRemarkTypeUnknown,
        Passed = LLVMRemarkTypePassed,
        Missed = LLVMRemarkTypeMissed,
        Analysis = LLVMRemarkTypeAnalysis,
        AnalysisFpCommute = LLVMRemarkTypeAnalysisFPCommute,
        AnalysisAliasing = LLVMRemarkTypeAnalysisAliasing,
        Failure = LLVMRemarkTypeFailure,
    }
}

/// The source position of a remark or one of its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loc<'p> {
    /// The file.
    pub file: &'p str,
    /// The line.
    pub line: u32,
    /// The column.
    pub col: u32,
}

/// An argument of a remark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arg<'p> {
    /// The name.
    pub key: &'p str,
    /// The value.
    pub value: &'p str,
    /// The source position.
    pub loc: Option<Loc<'p>>,
}

/// A remark that borrows the text of its parser.
pub struct Remark<'p> {
    raw: LLVMRemarkEntryRef,
    life: PhantomData<&'p ()>,
}

unsafe fn string<'p>(raw: LLVMRemarkStringRef) -> &'p str {
    // SAFETY: guaranteed by the caller.
    unsafe {
        text(
            LLVMRemarkStringGetData(raw),
            LLVMRemarkStringGetLen(raw) as usize,
        )
    }
}

unsafe fn loc<'p>(raw: LLVMRemarkDebugLocRef) -> Option<Loc<'p>> {
    // SAFETY: guaranteed by the caller.
    (!raw.is_null()).then(|| unsafe {
        Loc {
            file: string(LLVMRemarkDebugLocGetSourceFilePath(raw)),
            line: LLVMRemarkDebugLocGetSourceLine(raw),
            col: LLVMRemarkDebugLocGetSourceColumn(raw),
        }
    })
}

impl<'p> Remark<'p> {
    /// Takes ownership of a raw remark.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid remark that nothing else disposes, and its parser
    /// must outlive the inferred lifetime.
    pub unsafe fn from_raw(raw: LLVMRemarkEntryRef) -> Self {
        Self {
            raw,
            life: PhantomData,
        }
    }

    /// Returns the raw remark.
    pub fn as_raw(&self) -> LLVMRemarkEntryRef {
        self.raw
    }

    /// Returns the kind.
    pub fn kind(&self) -> Kind {
        // SAFETY: the remark is valid.
        unsafe { LLVMRemarkEntryGetType(self.raw).into() }
    }

    /// Returns the name of the pass.
    pub fn pass(&self) -> &'p str {
        // SAFETY: the remark is valid, and the parser owns the text.
        unsafe { string(LLVMRemarkEntryGetPassName(self.raw)) }
    }

    /// Returns the name of the remark.
    pub fn name(&self) -> &'p str {
        // SAFETY: the remark is valid, and the parser owns the text.
        unsafe { string(LLVMRemarkEntryGetRemarkName(self.raw)) }
    }

    /// Returns the name of the function.
    pub fn func(&self) -> &'p str {
        // SAFETY: the remark is valid, and the parser owns the text.
        unsafe { string(LLVMRemarkEntryGetFunctionName(self.raw)) }
    }

    /// Returns the source position.
    pub fn loc(&self) -> Option<Loc<'p>> {
        // SAFETY: the position is null or valid.
        unsafe { loc(LLVMRemarkEntryGetDebugLoc(self.raw)) }
    }

    /// Returns how often the code runs, or zero if unknown.
    pub fn hotness(&self) -> u64 {
        // SAFETY: the remark is valid.
        unsafe { LLVMRemarkEntryGetHotness(self.raw) }
    }

    /// Returns the number of arguments.
    pub fn arg_count(&self) -> u32 {
        // SAFETY: the remark is valid.
        unsafe { LLVMRemarkEntryGetNumArgs(self.raw) }
    }

    /// Iterates over the arguments.
    pub fn args(&self) -> impl Iterator<Item = Arg<'p>> + '_ {
        // SAFETY: the result is null if there are no arguments.
        let mut next = unsafe { LLVMRemarkEntryGetFirstArg(self.raw) };

        std::iter::from_fn(move || {
            // SAFETY: the argument is valid if it is not null.
            (!next.is_null()).then(|| unsafe {
                let arg = Arg {
                    key: string(LLVMRemarkArgGetKey(next)),
                    value: string(LLVMRemarkArgGetValue(next)),
                    loc: loc(LLVMRemarkArgGetDebugLoc(next)),
                };
                next = LLVMRemarkEntryGetNextArg(next, self.raw);

                arg
            })
        })
    }
}

impl Drop for Remark<'_> {
    fn drop(&mut self) {
        // SAFETY: the remark is owned.
        unsafe { LLVMRemarkEntryDispose(self.raw) }
    }
}

impl fmt::Debug for Remark<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Remark")
            .field("kind", &self.kind())
            .field("pass", &self.pass())
            .field("name", &self.name())
            .field("func", &self.func())
            .field("loc", &self.loc())
            .field("args", &self.args().collect::<Vec<_>>())
            .finish()
    }
}
