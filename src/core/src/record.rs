//! Debug records.

use std::fmt;
use std::marker::PhantomData;

use llvm_sys::core::*;
use llvm_sys::prelude::*;

use crate::error::Message;
use crate::inst::Instruction;
use crate::kind::DbgKind;
use crate::meta::Metadata;
use crate::val::Value;

/// Debug information attached before an instruction.
///
/// Records replace the former debug intrinsics: they are not instructions.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Record<'m> {
    raw: LLVMDbgRecordRef,
    ctx: LLVMContextRef,
    life: PhantomData<Value<'m>>,
}

impl<'m> Record<'m> {
    /// Wraps a raw record.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid record of `ctx` that outlives the inferred
    /// lifetime.
    pub unsafe fn from_raw(raw: LLVMDbgRecordRef, ctx: LLVMContextRef) -> Self {
        Self {
            raw,
            ctx,
            life: PhantomData,
        }
    }

    /// Returns the raw record.
    pub fn as_raw(self) -> LLVMDbgRecordRef {
        self.raw
    }

    /// Returns the kind.
    pub fn kind(self) -> DbgKind {
        // SAFETY: the record is valid.
        unsafe { LLVMDbgRecordGetKind(self.raw).into() }
    }

    /// Returns the debug location.
    pub fn debug_loc(self) -> Option<Metadata<'m>> {
        // SAFETY: the result is null if there is no location.
        unsafe { Metadata::wrap(LLVMDbgRecordGetDebugLoc(self.raw), self.ctx) }
    }

    fn is_var(self) -> bool {
        self.kind() != DbgKind::Label
    }

    /// Returns the described variable.
    pub fn var(self) -> Option<Metadata<'m>> {
        // SAFETY: the kind is checked.
        self.is_var().then(|| unsafe {
            Metadata::wrap(LLVMDbgVariableRecordGetVariable(self.raw), self.ctx)
        })?
    }

    /// Returns the expression that computes the variable.
    pub fn expr(self) -> Option<Metadata<'m>> {
        // SAFETY: the kind is checked.
        self.is_var().then(|| unsafe {
            Metadata::wrap(LLVMDbgVariableRecordGetExpression(self.raw), self.ctx)
        })?
    }

    /// Returns one location operand of a variable.
    ///
    /// # Safety
    ///
    /// The record must have more than `idx` location operands. LLVM-C cannot
    /// count them; records made by [`DiBuilder`](crate::DiBuilder) have one.
    pub unsafe fn value(self, idx: u32) -> Option<Value<'m>> {
        // SAFETY: the kind is checked and the caller checked the index. The
        // result is null if the value was deleted.
        self.is_var()
            .then(|| unsafe { Value::wrap(LLVMDbgVariableRecordGetValue(self.raw, idx)) })?
    }
}

impl fmt::Display for Record<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // SAFETY: the record is valid and the string is owned.
        f.write_str(&unsafe { Message::from_raw(LLVMPrintDbgRecordToString(self.raw)) })
    }
}

impl fmt::Debug for Record<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Record({self})")
    }
}

/// Iterates over the debug records of an instruction.
#[derive(Clone)]
pub struct Records<'m> {
    ends: Option<(LLVMDbgRecordRef, LLVMDbgRecordRef)>,
    ctx: LLVMContextRef,
    life: PhantomData<Value<'m>>,
}

impl<'m> Iterator for Records<'m> {
    type Item = Record<'m>;

    fn next(&mut self) -> Option<Record<'m>> {
        let (first, last) = self.ends?;

        // SAFETY: `first` has a successor unless it is the last one.
        unsafe {
            self.ends = (first != last).then(|| (LLVMGetNextDbgRecord(first), last));
            Some(Record::from_raw(first, self.ctx))
        }
    }
}

impl DoubleEndedIterator for Records<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        let (first, last) = self.ends?;

        // SAFETY: `last` has a predecessor unless it is the first one.
        unsafe {
            self.ends = (first != last).then(|| (first, LLVMGetPreviousDbgRecord(last)));
            Some(Record::from_raw(last, self.ctx))
        }
    }
}

impl<'m> Instruction<'m> {
    /// Iterates over the debug records attached before the instruction.
    pub fn records(self) -> Records<'m> {
        // SAFETY: both ends are null if there are no records.
        let (first, last) = unsafe {
            (
                LLVMGetFirstDbgRecord(self.as_raw()),
                LLVMGetLastDbgRecord(self.as_raw()),
            )
        };

        Records {
            ends: (!first.is_null()).then_some((first, last)),
            ctx: self.raw_ctx(),
            life: PhantomData,
        }
    }
}
