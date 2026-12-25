//! Construction of operations.

use llvr_core::Result;

use crate::{Attr, Block, Context, Loc, Module, Op, Type, Value, attr::named, diag::catch, sys::*};

/// Inserts operations into blocks.
///
/// # Cost
///
/// A builder is a place and a location, and adds nothing to the calls of MLIR in a
/// release build.
///
/// # Checks
///
/// Debug builds check that a loaded dialect defines the operation, and that its
/// operands belong to the context. Whether the operands, types and attributes are right
/// is left to [`Op::verify`].
///
/// ```
/// use llvr_mlir::{Builder, Context, Module};
///
/// let ctx = Context::new();
/// let module = Module::new(&ctx);
/// let mut b = Builder::new(&module);
///
/// let inner = b.op("builtin.module").regions(1).build();
/// inner.set_attr("sym_name", ctx.str("inner"));
/// inner.region(0).add_block(&[], b.loc());
///
/// module.op().verify()?;
/// assert_eq!(module.op().find("inner"), Some(inner));
/// # Ok::<_, llvr_core::Error>(())
/// ```
pub struct Builder<'m> {
    ctx: &'m Context,
    loc: Loc<'m>,
    block: Block<'m>,
    /// The operation after the next one, or none at the end of the block.
    next: Option<Op<'m>>,
}

impl<'m> Builder<'m> {
    /// Creates a builder at the end of a module, for operations without a location.
    ///
    /// # Contract
    ///
    /// The operands of an operation must exist where it is built, and have the number
    /// that it expects. [`Op::verify`] has to accept it before anything else than
    /// building uses it.
    pub fn new(module: &'m Module<'_>) -> Self {
        let ctx = module.ctx();

        Self {
            ctx,
            loc: ctx.unknown(),
            block: module.body(),
            next: None,
        }
    }

    /// Returns the context, which makes types and attributes.
    #[inline]
    pub fn ctx(&self) -> &'m Context {
        self.ctx
    }

    /// Returns the location of the next operations.
    #[inline]
    pub fn loc(&self) -> Loc<'m> {
        self.loc
    }

    /// Sets the location of the next operations.
    pub fn set_loc(&mut self, loc: Loc<'m>) {
        self.loc = loc;
    }

    /// Appends the next operations to a block.
    pub fn at_end(&mut self, block: Block<'m>) {
        self.block = block;
        self.next = None;
    }

    /// Inserts the next operations before `op`.
    ///
    /// # Panics
    ///
    /// Panics if it is in no block.
    #[track_caller]
    pub fn before(&mut self, op: Op<'m>) {
        self.block = op.block().expect("the operation is in no block");
        self.next = Some(op);
    }

    /// Appends to a block while `f` runs, and then returns to the current place.
    pub fn within<R>(&mut self, block: Block<'m>, f: impl FnOnce(&mut Self) -> R) -> R {
        let place = (self.block, self.next);
        self.at_end(block);

        let out = f(self);
        (self.block, self.next) = place;

        out
    }

    /// Starts an operation with a name such as `"arith.addf"`.
    #[inline]
    #[track_caller]
    pub fn op<'a>(&'a self, name: &'a str) -> OpBuilder<'a, 'm> {
        if cfg!(debug_assertions) {
            // SAFETY: the context is valid.
            let any = unsafe { mlirContextGetAllowUnregisteredDialects(self.ctx.as_raw()) };
            assert!(
                any || self.ctx.has_op(name),
                "no loaded dialect defines `{name}`"
            );
        }

        // SAFETY: the name outlives the state.
        let state = unsafe { mlirOperationStateGet(MlirStringRef::new(name), self.loc.as_raw()) };

        OpBuilder { b: self, state }
    }

    /// Inserts a copy of an operation and everything inside.
    pub fn copy(&self, op: Op<'m>) -> Op<'m> {
        // SAFETY: the copy is owned until it is inserted.
        self.insert(unsafe { mlirOperationClone(op.as_raw()) })
    }

    #[inline]
    fn insert(&self, op: MlirOperation) -> Op<'m> {
        // SAFETY: the block takes the operation, and contains the next one.
        unsafe {
            match self.next {
                Some(next) => {
                    mlirBlockInsertOwnedOperationBefore(self.block.as_raw(), next.as_raw(), op);
                }
                None => mlirBlockAppendOwnedOperation(self.block.as_raw(), op),
            }
        }

        Op::from_raw(op)
    }
}

/// An operation that is not finished. Each method adds to what is there.
#[must_use = "`build` inserts the operation"]
pub struct OpBuilder<'a, 'm> {
    b: &'a Builder<'m>,
    state: MlirOperationState,
}

impl<'m> OpBuilder<'_, 'm> {
    /// Adds operands.
    #[inline]
    #[track_caller]
    pub fn operands(mut self, values: &[Value<'m>]) -> Self {
        if cfg!(debug_assertions) {
            for v in values {
                assert!(
                    v.ty().raw_ctx() == self.b.ctx.as_raw(),
                    "`{v}` belongs to another context"
                );
            }
        }

        // SAFETY: handles are their raw pointers, which MLIR copies.
        unsafe {
            mlirOperationStateAddOperands(
                &mut self.state,
                values.len() as isize,
                values.as_ptr().cast(),
            );
        }

        self
    }

    /// Adds results of the types.
    #[inline]
    pub fn results(mut self, types: &[Type<'m>]) -> Self {
        // SAFETY: as for `operands`.
        unsafe {
            mlirOperationStateAddResults(
                &mut self.state,
                types.len() as isize,
                types.as_ptr().cast(),
            );
        }

        self
    }

    /// Adds an attribute.
    #[inline]
    pub fn attr(mut self, name: &str, attr: Attr<'m>) -> Self {
        let named = named(self.b.ctx.as_raw(), name, attr);

        // SAFETY: the pointer is valid, and MLIR copies the attribute.
        unsafe { mlirOperationStateAddAttributes(&mut self.state, 1, &named) };

        self
    }

    /// Adds regions without blocks.
    pub fn regions(mut self, count: usize) -> Self {
        for _ in 0..count {
            // SAFETY: the operation takes the region.
            unsafe {
                let region = mlirRegionCreate();
                mlirOperationStateAddOwnedRegions(&mut self.state, 1, &region);
            }
        }

        self
    }

    /// Adds successors.
    pub fn succs(mut self, blocks: &[Block<'m>]) -> Self {
        // SAFETY: as for `operands`.
        unsafe {
            mlirOperationStateAddSuccessors(
                &mut self.state,
                blocks.len() as isize,
                blocks.as_ptr().cast(),
            );
        }

        self
    }

    /// Inserts the operation.
    #[inline]
    pub fn build(mut self) -> Op<'m> {
        // SAFETY: the state is complete, and frees itself. Creating an operation only
        // fails if it has to find its results.
        self.b
            .insert(unsafe { mlirOperationCreate(&mut self.state) })
    }

    /// Inserts the operation with the results that MLIR finds for it.
    ///
    /// # Errors
    ///
    /// Fails if the operation does not know its results, or its operands are wrong.
    pub fn infer(mut self) -> Result<Op<'m>> {
        // SAFETY: as for `build`. The result is null on failure.
        let op = catch(self.b.ctx.as_raw(), || unsafe {
            mlirOperationStateEnableResultTypeInference(&mut self.state);
            let op = mlirOperationCreate(&mut self.state);

            (!op.ptr.is_null()).then_some(op)
        })?;

        Ok(self.b.insert(op))
    }
}
