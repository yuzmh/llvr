//! Basic blocks.

use std::{fmt, marker::PhantomData};

use llvm_sys::{core::*, prelude::*};

use crate::{
    ctx::Context,
    error::{ctext, with_cstr},
    func::Function,
    inst::{Instruction, Instructions},
    val::Value,
};

/// A basic block: instructions that run in order, with one terminator at the end.
///
/// [`Function::append_block`] creates one, and [`Builder::at_end`](crate::Builder::at_end)
/// fills it.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Block<'m> {
    raw: LLVMBasicBlockRef,
    life: PhantomData<Value<'m>>,
}

list! {
    /// Iterates over the blocks of a function.
    Blocks -> Block, LLVMBasicBlockRef, LLVMGetNextBasicBlock, LLVMGetPreviousBasicBlock
}

impl<'m> Block<'m> {
    /// Wraps a raw block.
    ///
    /// # Contract
    ///
    /// `raw` must be a valid block that outlives the inferred lifetime.
    pub fn from_raw(raw: LLVMBasicBlockRef) -> Self {
        debug_assert!(!raw.is_null());

        Self {
            raw,
            life: PhantomData,
        }
    }

    /// Creates a block that belongs to no function.
    ///
    /// It leaks unless it is attached with [`Function::attach_block`] or deleted.
    pub fn detached(ctx: &'m Context, name: &str) -> Self {
        // SAFETY: the context is valid.
        with_cstr(name, |p| unsafe {
            Self::from_raw(LLVMCreateBasicBlockInContext(ctx.as_raw(), p))
        })
    }

    /// Returns the raw block.
    pub fn as_raw(self) -> LLVMBasicBlockRef {
        self.raw
    }

    /// Returns the block as a value of label type.
    pub fn value(self) -> Value<'m> {
        // SAFETY: the block is valid.
        unsafe { Value::from_raw(LLVMBasicBlockAsValue(self.raw)) }
    }

    /// Copies the name, which is empty for unnamed blocks.
    pub fn name(self) -> String {
        // SAFETY: the name is copied before anything can change it.
        unsafe { ctext(LLVMGetBasicBlockName(self.raw)).to_owned() }
    }

    /// Returns the function that contains the block.
    pub fn func(self) -> Option<Function<'m>> {
        // SAFETY: the block is valid.
        unsafe { Function::wrap(LLVMGetBasicBlockParent(self.raw)) }
    }

    /// Returns the next block of the function.
    pub fn next(self) -> Option<Block<'m>> {
        self.func()?;

        // SAFETY: the block belongs to a function.
        let raw = unsafe { LLVMGetNextBasicBlock(self.raw) };

        (!raw.is_null()).then_some(Self {
            raw,
            life: PhantomData,
        })
    }

    /// Returns the terminator, if the block is complete.
    pub fn terminator(self) -> Option<Instruction<'m>> {
        // SAFETY: the block is valid.
        unsafe { Instruction::wrap(LLVMGetBasicBlockTerminator(self.raw)) }
    }

    /// Returns the first instruction.
    pub fn first(self) -> Option<Instruction<'m>> {
        // SAFETY: the block is valid.
        unsafe { Instruction::wrap(LLVMGetFirstInstruction(self.raw)) }
    }

    /// Iterates over the instructions.
    pub fn insts(self) -> Instructions<'m> {
        // SAFETY: both ends are null if the block is empty.
        unsafe {
            Instructions::new(
                LLVMGetFirstInstruction(self.raw),
                LLVMGetLastInstruction(self.raw),
            )
        }
    }

    /// Inserts an empty block before this one.
    #[track_caller]
    pub fn insert_before(self, name: &str) -> Block<'m> {
        self.expect_attached();

        // SAFETY: the block belongs to a function.
        with_cstr(name, |p| unsafe {
            Self::from_raw(LLVMInsertBasicBlockInContext(
                self.value().raw_ctx(),
                self.raw,
                p,
            ))
        })
    }

    #[track_caller]
    fn expect_attached(self) {
        assert!(self.func().is_some(), "the block belongs to no function");
    }

    #[track_caller]
    fn expect_sibling(self, other: Block<'m>) {
        self.expect_attached();
        assert!(
            self.func() == other.func() && self != other,
            "expected another block of the same function"
        );
    }

    /// Moves the block before another one of the same function.
    #[track_caller]
    pub fn move_before(self, other: Block<'m>) {
        self.expect_sibling(other);

        // SAFETY: both blocks belong to one function.
        unsafe { LLVMMoveBasicBlockBefore(self.raw, other.raw) }
    }

    /// Moves the block after another one of the same function.
    #[track_caller]
    pub fn move_after(self, other: Block<'m>) {
        self.expect_sibling(other);

        // SAFETY: both blocks belong to one function.
        unsafe { LLVMMoveBasicBlockAfter(self.raw, other.raw) }
    }

    /// Detaches the block from its function without deleting it.
    ///
    /// # Contract
    ///
    /// The block must be attached or deleted again before the module is
    /// dropped, and nothing that remains may refer to its instructions.
    #[track_caller]
    pub fn detach(self) {
        self.expect_attached();

        // SAFETY: the block is attached; the caller guarantees the rest.
        unsafe { LLVMRemoveBasicBlockFromParent(self.raw) }
    }

    /// Deletes the block and its instructions.
    ///
    /// # Contract
    ///
    /// Nothing may refer to the block or its instructions, and no handle to
    /// them may be used afterwards.
    pub fn delete(self) {
        // SAFETY: guaranteed by the caller.
        unsafe { LLVMDeleteBasicBlock(self.raw) }
    }
}

impl fmt::Display for Block<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.value(), f)
    }
}

impl fmt::Debug for Block<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Block({:?})", self.name())
    }
}
