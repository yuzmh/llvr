//! Functions.

use std::ffi::c_uint;

use llvm_sys::core::*;
use llvm_sys::prelude::*;

use crate::block::{Block, Blocks};
use crate::error::{Error, Result, ctext, with_cstr};
use crate::global::expect_module;
use crate::kind::ValueKind;
use crate::val::Value;

refine! {
    /// A function.
    Function, "function", |v| v.kind() == ValueKind::Function
}

list! {
    /// Iterates over the functions of a module.
    Functions -> Function, LLVMValueRef, LLVMGetNextFunction, LLVMGetPreviousFunction
}

/// The parameters of a function.
#[derive(Clone)]
pub struct Params<'m> {
    ends: Option<(LLVMValueRef, LLVMValueRef)>,
    life: std::marker::PhantomData<Value<'m>>,
}

impl<'m> Iterator for Params<'m> {
    type Item = Value<'m>;

    fn next(&mut self) -> Option<Value<'m>> {
        let (first, last) = self.ends?;

        // SAFETY: parameters form an array that lives as long as the function.
        unsafe {
            self.ends = (first != last).then(|| (LLVMGetNextParam(first), last));
            Some(Value::from_raw(first))
        }
    }
}

impl DoubleEndedIterator for Params<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        let (first, last) = self.ends?;

        // SAFETY: parameters form an array that lives as long as the function.
        unsafe {
            self.ends = (first != last).then(|| (first, LLVMGetPreviousParam(last)));
            Some(Value::from_raw(last))
        }
    }
}

impl std::iter::FusedIterator for Params<'_> {}

impl<'m> Function<'m> {
    /// Returns the number of parameters.
    pub fn param_count(self) -> u32 {
        // SAFETY: this is a function.
        unsafe { LLVMCountParams(self.as_raw()) }
    }

    /// Returns one parameter.
    ///
    /// # Errors
    ///
    /// Fails if the index is out of range.
    pub fn param(self, idx: u32) -> Result<Value<'m>> {
        if idx >= self.param_count() {
            return Err(Error::new(format!(
                "function `{}` has no parameter {idx}",
                self.name()
            )));
        }

        // SAFETY: the index is in range.
        Ok(unsafe { Value::from_raw(LLVMGetParam(self.as_raw(), idx)) })
    }

    /// Iterates over the parameters.
    pub fn params(self) -> Params<'m> {
        // SAFETY: both ends are null if there are no parameters.
        let (first, last) = unsafe {
            (
                LLVMGetFirstParam(self.as_raw()),
                LLVMGetLastParam(self.as_raw()),
            )
        };

        Params {
            ends: (!first.is_null()).then_some((first, last)),
            life: std::marker::PhantomData,
        }
    }

    /// Writes every parameter to `out`, which must have the matching length.
    #[track_caller]
    pub fn copy_params(self, out: &mut [Value<'m>]) {
        assert!(
            out.len() == self.param_count() as usize,
            "the buffer length must match the parameter count"
        );

        // SAFETY: the buffer has the length LLVM writes.
        unsafe { LLVMGetParams(self.as_raw(), out.as_mut_ptr().cast()) }
    }

    /// Sets the alignment attribute of one parameter.
    #[track_caller]
    pub fn set_param_align(self, idx: u32, bytes: u32) {
        assert!(bytes.is_power_of_two(), "invalid alignment {bytes}");
        assert!(idx < self.param_count(), "parameter {idx} is out of range");

        // SAFETY: the index and alignment are valid.
        unsafe { LLVMSetParamAlignment(LLVMGetParam(self.as_raw(), idx), bytes) }
    }

    /// Returns the number of blocks.
    pub fn block_count(self) -> u32 {
        // SAFETY: this is a function.
        unsafe { LLVMCountBasicBlocks(self.as_raw()) }
    }

    /// Returns the entry block, unless this is a declaration.
    pub fn entry(self) -> Option<Block<'m>> {
        // SAFETY: LLVM requires at least one block.
        (self.block_count() > 0)
            .then(|| unsafe { Block::from_raw(LLVMGetEntryBasicBlock(self.as_raw())) })
    }

    /// Iterates over the blocks.
    pub fn blocks(self) -> Blocks<'m> {
        // SAFETY: both ends are null if there are no blocks.
        unsafe {
            Blocks::new(
                LLVMGetFirstBasicBlock(self.as_raw()),
                LLVMGetLastBasicBlock(self.as_raw()),
            )
        }
    }

    /// Writes every block to `out`, which must have the matching length.
    #[track_caller]
    pub fn copy_blocks(self, out: &mut [Block<'m>]) {
        assert!(
            out.len() == self.block_count() as usize,
            "the buffer length must match the block count"
        );

        // SAFETY: the buffer has the length LLVM writes.
        unsafe { LLVMGetBasicBlocks(self.as_raw(), out.as_mut_ptr().cast()) }
    }

    /// Appends an empty block.
    pub fn append_block(self, name: &str) -> Block<'m> {
        // SAFETY: the function and its context are valid.
        with_cstr(name, |p| unsafe {
            Block::from_raw(LLVMAppendBasicBlockInContext(
                self.raw_ctx(),
                self.as_raw(),
                p,
            ))
        })
    }

    /// Appends a detached block.
    ///
    /// # Safety
    ///
    /// `block` must be detached and belong to the context of the function.
    pub unsafe fn attach_block(self, block: Block<'m>) {
        // SAFETY: guaranteed by the caller.
        unsafe { LLVMAppendExistingBasicBlock(self.as_raw(), block.as_raw()) }
    }

    /// Returns the calling convention.
    pub fn call_conv(self) -> u32 {
        // SAFETY: this is a function.
        unsafe { LLVMGetFunctionCallConv(self.as_raw()) }
    }

    /// Sets the calling convention, such as `LLVMCallConv::LLVMFastCallConv as u32`.
    #[track_caller]
    pub fn set_call_conv(self, cc: u32) {
        assert!(cc < 1024, "invalid calling convention {cc}");

        // SAFETY: the convention is in range.
        unsafe { LLVMSetFunctionCallConv(self.as_raw(), cc as c_uint) }
    }

    /// Copies the name of the garbage collector.
    pub fn gc(self) -> Option<String> {
        // SAFETY: the name is null, or copied before anything can change it.
        unsafe {
            let name = LLVMGetGC(self.as_raw());
            (!name.is_null()).then(|| ctext(name).to_owned())
        }
    }

    /// Sets the name of the garbage collector.
    pub fn set_gc(self, name: &str) {
        // SAFETY: LLVM copies the name.
        with_cstr(name, |p| unsafe { LLVMSetGC(self.as_raw(), p) })
    }

    /// Returns the exception handling personality function.
    pub fn personality(self) -> Option<Value<'m>> {
        // SAFETY: the presence is checked first.
        unsafe {
            (LLVMHasPersonalityFn(self.as_raw()) != 0)
                .then(|| Value::from_raw(LLVMGetPersonalityFn(self.as_raw())))
        }
    }

    /// Sets the exception handling personality function.
    #[track_caller]
    pub fn set_personality(self, func: Function<'m>) {
        expect_module(*func, self.raw_module());

        // SAFETY: both functions belong to one module.
        unsafe { LLVMSetPersonalityFn(self.as_raw(), func.as_raw()) }
    }

    /// Returns the data placed before the function.
    pub fn prefix(self) -> Option<Value<'m>> {
        // SAFETY: the presence is checked first.
        unsafe {
            (LLVMHasPrefixData(self.as_raw()) != 0)
                .then(|| Value::from_raw(LLVMGetPrefixData(self.as_raw())))
        }
    }

    /// Places constant data before the function.
    #[track_caller]
    pub fn set_prefix(self, data: Value<'m>) {
        expect_module(data, self.raw_module());

        // SAFETY: the data is a constant usable in this module.
        unsafe { LLVMSetPrefixData(self.as_raw(), data.as_raw()) }
    }

    /// Returns the data placed at the start of the function body.
    pub fn prologue(self) -> Option<Value<'m>> {
        // SAFETY: the presence is checked first.
        unsafe {
            (LLVMHasPrologueData(self.as_raw()) != 0)
                .then(|| Value::from_raw(LLVMGetPrologueData(self.as_raw())))
        }
    }

    /// Places constant data at the start of the function body.
    #[track_caller]
    pub fn set_prologue(self, data: Value<'m>) {
        expect_module(data, self.raw_module());

        // SAFETY: the data is a constant usable in this module.
        unsafe { LLVMSetPrologueData(self.as_raw(), data.as_raw()) }
    }

    /// Returns the address of a block for indirect branches.
    #[track_caller]
    pub fn block_address(self, block: Block<'m>) -> Value<'m> {
        assert!(block.func() == Some(self), "the block belongs elsewhere");

        // SAFETY: the block belongs to this function.
        unsafe { Value::from_raw(LLVMBlockAddress(self.as_raw(), block.as_raw())) }
    }

    /// Deletes the function.
    ///
    /// # Safety
    ///
    /// The function must have no remaining uses, and no handle to it or to
    /// anything it contains may be used afterwards.
    pub unsafe fn delete(self) {
        crate::builder::invalidate();

        // SAFETY: guaranteed by the caller.
        unsafe { LLVMDeleteFunction(self.as_raw()) }
    }
}
