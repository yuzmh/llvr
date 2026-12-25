//! Regions and blocks.

use crate::{Loc, Op, Type, Value, sys::*};

handle! {
    /// A part of an operation that holds blocks, such as the body of a loop.
    Region, MlirRegion
}

handle! {
    /// Operations that run in order. Its arguments are the values that enter it.
    Block, MlirBlock
}
print!(Block, mlirBlockPrint);

impl<'m> Region<'m> {
    /// Appends a block with arguments of the types.
    pub fn add_block(self, args: &[Type<'m>], loc: Loc<'m>) -> Block<'m> {
        // SAFETY: the region takes the new block, which has no arguments yet.
        let block = unsafe {
            let raw = mlirBlockCreate(0, std::ptr::null(), std::ptr::null());
            mlirRegionAppendOwnedBlock(self.raw, raw);

            Block::from_raw(raw)
        };

        for ty in args {
            block.add_arg(*ty, loc);
        }

        block
    }

    /// Returns the first block, where the region is entered.
    pub fn first(self) -> Option<Block<'m>> {
        // SAFETY: the region is valid.
        unsafe { Block::wrap(mlirRegionGetFirstBlock(self.raw)) }
    }

    /// Iterates over the blocks.
    pub fn blocks(self) -> impl Iterator<Item = Block<'m>> {
        std::iter::successors(self.first(), |b| b.next())
    }
}

impl<'m> Block<'m> {
    /// Appends an argument.
    pub fn add_arg(self, ty: Type<'m>, loc: Loc<'m>) -> Value<'m> {
        // SAFETY: the handles are valid.
        unsafe { Value::from_raw(mlirBlockAddArgument(self.raw, ty.as_raw(), loc.as_raw())) }
    }

    /// Returns an argument.
    ///
    /// # Panics
    ///
    /// Panics if there is no such argument.
    #[track_caller]
    pub fn arg(self, pos: usize) -> Value<'m> {
        let count = self.args().len();
        assert!(pos < count, "argument {pos} of {count}");

        // SAFETY: the position is checked.
        unsafe { Value::from_raw(mlirBlockGetArgument(self.raw, pos as isize)) }
    }

    /// Iterates over the arguments.
    pub fn args(self) -> impl ExactSizeIterator<Item = Value<'m>> {
        // SAFETY: the block is valid.
        let count = unsafe { mlirBlockGetNumArguments(self.raw) };

        // SAFETY: the position is below the number of arguments.
        (0..count as usize)
            .map(move |k| Value::from_raw(unsafe { mlirBlockGetArgument(self.raw, k as isize) }))
    }

    /// Returns the first operation.
    pub fn first(self) -> Option<Op<'m>> {
        // SAFETY: the block is valid.
        unsafe { Op::wrap(mlirBlockGetFirstOperation(self.raw)) }
    }

    /// Returns the last operation, if it ends the block.
    pub fn terminator(self) -> Option<Op<'m>> {
        // SAFETY: the block is valid.
        unsafe { Op::wrap(mlirBlockGetTerminator(self.raw)) }
    }

    /// Iterates over the operations, without those inside of them.
    pub fn ops(self) -> impl Iterator<Item = Op<'m>> {
        std::iter::successors(self.first(), |op| op.next())
    }

    /// Returns the next block of the region.
    pub fn next(self) -> Option<Block<'m>> {
        // SAFETY: the block belongs to a region, as nothing makes others.
        unsafe { Block::wrap(mlirBlockGetNextInRegion(self.raw)) }
    }

    /// Returns the operation around the block.
    pub fn parent(self) -> Option<Op<'m>> {
        // SAFETY: the block is valid.
        unsafe { Op::wrap(mlirBlockGetParentOperation(self.raw)) }
    }

    /// Returns the region that contains the block.
    pub fn region(self) -> Region<'m> {
        // SAFETY: as for `next`.
        unsafe { Region::from_raw(mlirBlockGetParentRegion(self.raw)) }
    }
}

impl std::fmt::Debug for Region<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.blocks()).finish()
    }
}
