//! Values.

use crate::{Block, Loc, Op, Type, sys::*};

handle! {
    /// The result of an operation, or an argument of a block.
    Value, MlirValue
}
print!(Value, mlirValuePrint);

impl<'m> Value<'m> {
    /// Returns the type.
    #[inline]
    pub fn ty(self) -> Type<'m> {
        // SAFETY: the value is valid.
        unsafe { Type::from_raw(mlirValueGetType(self.raw)) }
    }

    /// Changes the type.
    ///
    /// # Contract
    ///
    /// The operations that define and use the value must allow the type, which only
    /// [`Op::verify`] checks.
    pub fn set_ty(self, ty: Type<'m>) {
        // SAFETY: the handles are valid.
        unsafe { mlirValueSetType(self.raw, ty.as_raw()) }
    }

    /// Returns the location.
    pub fn loc(self) -> Loc<'m> {
        // SAFETY: the value is valid.
        unsafe { Loc::from_raw(mlirValueGetLocation(self.raw)) }
    }

    /// Returns the operation that defines the value, unless it is an argument.
    pub fn def(self) -> Option<Op<'m>> {
        // SAFETY: the kind is checked before.
        unsafe {
            mlirValueIsAOpResult(self.raw).then(|| Op::from_raw(mlirOpResultGetOwner(self.raw)))
        }
    }

    /// Returns the block that has the value as an argument.
    pub fn block(self) -> Option<Block<'m>> {
        // SAFETY: the kind is checked before.
        unsafe {
            mlirValueIsABlockArgument(self.raw)
                .then(|| Block::from_raw(mlirBlockArgumentGetOwner(self.raw)))
        }
    }

    /// Returns the position among the results or arguments.
    pub fn pos(self) -> usize {
        // SAFETY: a value that is no result is an argument.
        let pos = unsafe {
            if mlirValueIsAOpResult(self.raw) {
                mlirOpResultGetResultNumber(self.raw)
            } else {
                mlirBlockArgumentGetArgNumber(self.raw)
            }
        };

        pos as usize
    }

    /// Iterates over the operations that use the value, with the position of the
    /// operand.
    pub fn uses(self) -> impl Iterator<Item = (Op<'m>, usize)> {
        // SAFETY: the value is valid.
        let first = unsafe { mlirValueGetFirstUse(self.raw) };
        let some = |raw: MlirOpOperand| (!raw.ptr.is_null()).then_some(raw);

        // SAFETY: each use is valid, and has an owner.
        std::iter::successors(some(first), move |raw| {
            some(unsafe { mlirOpOperandGetNextUse(*raw) })
        })
        .map(|raw| unsafe {
            let op = Op::from_raw(mlirOpOperandGetOwner(raw));

            (op, mlirOpOperandGetOperandNumber(raw) as usize)
        })
    }

    /// Makes every use of the value use another one.
    ///
    /// # Panics
    ///
    /// Panics if the types differ.
    #[track_caller]
    pub fn replace(self, with: Value<'m>) {
        assert!(self.ty() == with.ty(), "`{with}` has another type");

        // SAFETY: both values are valid.
        unsafe { mlirValueReplaceAllUsesOfWith(self.raw, with.raw) }
    }
}
