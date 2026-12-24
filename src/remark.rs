//! Optimization remarks.

use std::fmt;
use std::marker::PhantomData;

use llvm_sys::remarks::*;

use crate::err::{Error, Result, ctext, text};

mirror! {
    /// What a remark reports.
    RemarkKind = LLVMRemarkType {
        Unknown = LLVMRemarkTypeUnknown,
        Passed = LLVMRemarkTypePassed,
        Missed = LLVMRemarkTypeMissed,
        Analysis = LLVMRemarkTypeAnalysis,
        AnalysisFpCommute = LLVMRemarkTypeAnalysisFPCommute,
        AnalysisAliasing = LLVMRemarkTypeAnalysisAliasing,
        Failure = LLVMRemarkTypeFailure,
    }
}

/// Reads remarks that LLVM has serialized.
pub struct RemarkParser<'b> {
    raw: LLVMRemarkParserRef,
    life: PhantomData<&'b [u8]>,
}

impl<'b> RemarkParser<'b> {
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

                (!raw.is_null()).then_some(Ok(Remark {
                    raw,
                    life: PhantomData,
                }))
            }
        })
    }
}

impl Drop for RemarkParser<'_> {
    fn drop(&mut self) {
        // SAFETY: the parser is owned.
        unsafe { LLVMRemarkParserDispose(self.raw) }
    }
}

impl fmt::Debug for RemarkParser<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RemarkParser({:p})", self.raw)
    }
}

/// The source position of a remark or one of its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemarkLoc<'p> {
    /// The file.
    pub file: &'p str,
    /// The line.
    pub line: u32,
    /// The column.
    pub col: u32,
}

/// An argument of a remark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemarkArg<'p> {
    /// The name.
    pub key: &'p str,
    /// The value.
    pub value: &'p str,
    /// The source position.
    pub loc: Option<RemarkLoc<'p>>,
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

unsafe fn loc<'p>(raw: LLVMRemarkDebugLocRef) -> Option<RemarkLoc<'p>> {
    // SAFETY: guaranteed by the caller.
    (!raw.is_null()).then(|| unsafe {
        RemarkLoc {
            file: string(LLVMRemarkDebugLocGetSourceFilePath(raw)),
            line: LLVMRemarkDebugLocGetSourceLine(raw),
            col: LLVMRemarkDebugLocGetSourceColumn(raw),
        }
    })
}

impl<'p> Remark<'p> {
    /// Returns the raw remark.
    pub fn as_raw(&self) -> LLVMRemarkEntryRef {
        self.raw
    }

    /// Returns the kind.
    pub fn kind(&self) -> RemarkKind {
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
    pub fn loc(&self) -> Option<RemarkLoc<'p>> {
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
    pub fn args(&self) -> impl Iterator<Item = RemarkArg<'p>> + '_ {
        // SAFETY: the result is null if there are no arguments.
        let mut next = unsafe { LLVMRemarkEntryGetFirstArg(self.raw) };

        std::iter::from_fn(move || {
            // SAFETY: the argument is valid if it is not null.
            (!next.is_null()).then(|| unsafe {
                let arg = RemarkArg {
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
