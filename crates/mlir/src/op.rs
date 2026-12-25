//! Operations.

use std::ffi::c_void;

use llvr_core::Result;

use crate::{Attr, Block, Loc, Region, Value, diag::catch, sys::*};

handle! {
    /// An operation of a dialect: an instruction, a loop, a function, or a module.
    ///
    /// Its name tells the dialect and the kind, as in `arith.addf`. It has operands,
    /// results, attributes, regions with more operations, and successors, which are the
    /// blocks where it may continue.
    Op, MlirOperation
}
print!(Op, mlirOperationPrint);

/// How a walk goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Walk {
    /// Into the regions of the operation, and then to the next one.
    On,
    /// To the next operation, without the regions of this one.
    Skip,
    /// Not at all.
    Stop,
}

/// Parts.
impl<'m> Op<'m> {
    /// Returns the raw context.
    pub fn raw_ctx(self) -> MlirContext {
        // SAFETY: the operation is valid.
        unsafe { mlirOperationGetContext(self.raw) }
    }

    /// Returns the full name, such as `"arith.addf"`.
    pub fn name(self) -> &'m str {
        // SAFETY: the context owns the name.
        unsafe { mlirIdentifierStr(mlirOperationGetName(self.raw)).text() }
    }

    /// Returns the location.
    pub fn loc(self) -> Loc<'m> {
        // SAFETY: the operation is valid.
        unsafe { Loc::from_raw(mlirOperationGetLocation(self.raw)) }
    }

    /// Changes the location.
    pub fn set_loc(self, loc: Loc<'m>) {
        // SAFETY: the handles are valid.
        unsafe { mlirOperationSetLocation(self.raw, loc.as_raw()) }
    }

    /// Returns the block that contains the operation. A module has none.
    pub fn block(self) -> Option<Block<'m>> {
        // SAFETY: the operation is valid.
        unsafe { Block::wrap(mlirOperationGetBlock(self.raw)) }
    }

    /// Returns the operation around this one.
    pub fn parent(self) -> Option<Op<'m>> {
        // SAFETY: the operation is valid.
        unsafe { Self::wrap(mlirOperationGetParentOperation(self.raw)) }
    }

    /// Returns the next operation of the block.
    pub fn next(self) -> Option<Op<'m>> {
        self.block()?;

        // SAFETY: the operation belongs to a block.
        unsafe { Self::wrap(mlirOperationGetNextInBlock(self.raw)) }
    }

    /// Returns an operand.
    ///
    /// # Panics
    ///
    /// Panics if there is no such operand.
    #[track_caller]
    pub fn operand(self, pos: usize) -> Value<'m> {
        self.expect_operand(pos);

        // SAFETY: the position is checked.
        unsafe { Value::from_raw(mlirOperationGetOperand(self.raw, pos as isize)) }
    }

    /// Changes an operand.
    ///
    /// # Panics
    ///
    /// Panics if there is no such operand.
    #[track_caller]
    pub fn set_operand(self, pos: usize, value: Value<'m>) {
        self.expect_operand(pos);

        // SAFETY: the position is checked.
        unsafe { mlirOperationSetOperand(self.raw, pos as isize, value.as_raw()) }
    }

    #[track_caller]
    fn expect_operand(self, pos: usize) {
        let count = self.operands().len();
        assert!(pos < count, "operand {pos} of {count}");
    }

    /// Iterates over the operands.
    pub fn operands(self) -> impl ExactSizeIterator<Item = Value<'m>> {
        // SAFETY: the operation is valid.
        let count = unsafe { mlirOperationGetNumOperands(self.raw) };

        // SAFETY: the position is below the number of operands.
        (0..count as usize)
            .map(move |k| Value::from_raw(unsafe { mlirOperationGetOperand(self.raw, k as isize) }))
    }

    /// Returns a result.
    ///
    /// # Panics
    ///
    /// Panics if there is no such result.
    #[inline]
    #[track_caller]
    pub fn result(self, pos: usize) -> Value<'m> {
        // SAFETY: the operation is valid.
        let count = unsafe { mlirOperationGetNumResults(self.raw) } as usize;
        assert!(pos < count, "result {pos} of {count}");

        // SAFETY: the position is checked.
        unsafe { Value::from_raw(mlirOperationGetResult(self.raw, pos as isize)) }
    }

    /// Iterates over the results.
    pub fn results(self) -> impl ExactSizeIterator<Item = Value<'m>> {
        // SAFETY: the operation is valid.
        let count = unsafe { mlirOperationGetNumResults(self.raw) };

        // SAFETY: the position is below the number of results.
        (0..count as usize)
            .map(move |k| Value::from_raw(unsafe { mlirOperationGetResult(self.raw, k as isize) }))
    }

    /// Returns a region.
    ///
    /// # Panics
    ///
    /// Panics if there is no such region.
    #[track_caller]
    pub fn region(self, pos: usize) -> Region<'m> {
        let count = self.regions().len();
        assert!(pos < count, "region {pos} of {count}");

        // SAFETY: the position is checked.
        unsafe { Region::from_raw(mlirOperationGetRegion(self.raw, pos as isize)) }
    }

    /// Iterates over the regions.
    pub fn regions(self) -> impl ExactSizeIterator<Item = Region<'m>> {
        // SAFETY: the operation is valid.
        let count = unsafe { mlirOperationGetNumRegions(self.raw) };

        // SAFETY: the position is below the number of regions.
        (0..count as usize)
            .map(move |k| Region::from_raw(unsafe { mlirOperationGetRegion(self.raw, k as isize) }))
    }

    /// Returns the first block of the first region, such as the body of a loop or the
    /// entry of a function.
    ///
    /// # Panics
    ///
    /// Panics if there is no such block, as in a declaration.
    #[track_caller]
    pub fn body(self) -> Block<'m> {
        let Some(block) = self.region(0).first() else {
            panic!("`{}` has no body", self.name());
        };

        block
    }

    /// Iterates over the successors.
    pub fn succs(self) -> impl ExactSizeIterator<Item = Block<'m>> {
        // SAFETY: the operation is valid.
        let count = unsafe { mlirOperationGetNumSuccessors(self.raw) };

        // SAFETY: the position is below the number of successors.
        (0..count as usize).map(move |k| {
            Block::from_raw(unsafe { mlirOperationGetSuccessor(self.raw, k as isize) })
        })
    }

    /// Returns an attribute.
    pub fn attr(self, name: &str) -> Option<Attr<'m>> {
        // SAFETY: the result is null if there is no such attribute.
        unsafe {
            let name = MlirStringRef::new(name);
            Attr::wrap(mlirOperationGetAttributeByName(self.raw, name))
        }
    }

    /// Sets an attribute.
    pub fn set_attr(self, name: &str, attr: Attr<'m>) {
        // SAFETY: MLIR copies the name into its context.
        unsafe {
            let name = MlirStringRef::new(name);
            mlirOperationSetAttributeByName(self.raw, name, attr.as_raw());
        }
    }

    /// Removes an attribute, and reports whether it was there.
    pub fn remove_attr(self, name: &str) -> bool {
        // SAFETY: the operation is valid.
        unsafe { mlirOperationRemoveAttributeByName(self.raw, MlirStringRef::new(name)) }
    }

    /// Iterates over the attributes with their names.
    pub fn attrs(self) -> impl ExactSizeIterator<Item = (&'m str, Attr<'m>)> {
        // SAFETY: the operation is valid.
        let count = unsafe { mlirOperationGetNumAttributes(self.raw) };

        // SAFETY: the position is below the number of attributes, and the context owns
        // the names.
        (0..count as usize).map(move |k| unsafe {
            let named = mlirOperationGetAttribute(self.raw, k as isize);

            (
                mlirIdentifierStr(named.name).text(),
                Attr::from_raw(named.attribute),
            )
        })
    }
}

/// The whole operation, with everything inside.
impl<'m> Op<'m> {
    /// Looks up the operation with a name, such as a function, in the first region.
    pub fn find(self, symbol: &str) -> Option<Op<'m>> {
        self.regions()
            .next()?
            .blocks()
            .flat_map(Block::ops)
            .find(|op| op.attr("sym_name").and_then(Attr::as_str) == Some(symbol))
    }

    /// Checks the rules of the dialects.
    ///
    /// # Errors
    ///
    /// Fails with every rule that is broken.
    pub fn verify(self) -> Result<()> {
        // SAFETY: the operation is valid.
        catch(self.raw_ctx(), || {
            unsafe { mlirOperationVerify(self.raw) }.then_some(())
        })
    }

    /// Visits the operation and those inside of it, each before its regions.
    ///
    /// # Contract
    ///
    /// `f` may erase only the operation that it receives, and must then answer with
    /// [`Walk::Skip`] or [`Walk::Stop`].
    pub fn walk(self, mut f: impl FnMut(Op<'m>) -> Walk) {
        extern "C" fn call<'m, F: FnMut(Op<'m>) -> Walk>(
            op: MlirOperation,
            data: *mut c_void,
        ) -> MlirWalkResult {
            // SAFETY: `data` is the closure below, and MLIR visits one at a time.
            let f = unsafe { &mut *data.cast::<F>() };

            match f(Op::from_raw(op)) {
                Walk::On => MlirWalkResult::MlirWalkResultAdvance,
                Walk::Skip => MlirWalkResult::MlirWalkResultSkip,
                Walk::Stop => MlirWalkResult::MlirWalkResultInterrupt,
            }
        }

        fn thunk<'m, F: FnMut(Op<'m>) -> Walk>(_: &F) -> MlirOperationWalkCallback {
            call::<'m, F>
        }

        let (call, data) = (thunk(&f), (&raw mut f).cast());

        // SAFETY: the closure outlives the walk.
        unsafe { mlirOperationWalk(self.raw, call, data, MlirWalkOrder::MlirWalkPreOrder) }
    }

    /// Moves the operation before another one.
    ///
    /// # Panics
    ///
    /// Panics if one of them is a module without a block around it.
    #[track_caller]
    pub fn move_before(self, other: Op<'m>) {
        self.expect_block();
        other.expect_block();

        // SAFETY: both operations belong to blocks.
        unsafe { mlirOperationMoveBefore(self.raw, other.raw) }
    }

    #[track_caller]
    fn expect_block(self) {
        assert!(self.block().is_some(), "the operation is in no block");
    }

    /// Deletes the operation and everything inside.
    ///
    /// # Contract
    ///
    /// No value of it may be used by what remains, and no handle to it or its contents
    /// may be used afterwards.
    #[track_caller]
    pub fn erase(self) {
        self.expect_block();

        // SAFETY: the caller guarantees that nothing refers to it.
        unsafe { mlirOperationDestroy(self.raw) }
    }

    /// Translates the operation, such as a module for a GPU, into a module of LLVM.
    ///
    /// # Errors
    ///
    /// Fails if it contains anything but functions and globals of `llvm`, or of a
    /// dialect with intrinsics.
    #[cfg(feature = "llvm")]
    pub fn to_llvm<'l>(self, ctx: &'l llvr_core::Context) -> Result<llvr_core::Module<'l>> {
        catch(self.raw_ctx(), || {
            // SAFETY: both contexts are valid, and the result is owned or null.
            let raw = unsafe { mlirTranslateModuleToLLVMIR(self.raw, ctx.as_raw()) };

            (!raw.is_null()).then(|| llvr_core::Module::from_raw(raw))
        })
    }
}
