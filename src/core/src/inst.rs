//! Instructions.

use std::ffi::{c_int, c_uint};

use llvm_sys::{core::*, prelude::*};

use crate::{
    block::Block,
    kind::{FastMath, FloatPred, GepFlags, IntPred, Opcode, Ordering, RmwOp, TailKind, ValueKind},
    scope::SyncScope,
    ty::Type,
    val::Value,
};

refine! {
    /// An instruction.
    ///
    /// Accessors that only apply to some opcodes return `None` for the others,
    /// and the matching setters panic.
    Instruction, "instruction", |v| v.kind() == ValueKind::Instruction
}

list! {
    /// Iterates over the instructions of a block.
    Instructions -> Instruction, LLVMValueRef, LLVMGetNextInstruction, LLVMGetPreviousInstruction
}

impl<'m> Instruction<'m> {
    /// Returns the opcode.
    pub fn op(self) -> Opcode {
        // SAFETY: this is an instruction.
        unsafe { LLVMGetInstructionOpcode(self.as_raw()).into() }
    }

    fn only(self, ok: bool) -> Option<LLVMValueRef> {
        ok.then_some(self.as_raw())
    }

    #[track_caller]
    fn expect(self, ok: bool) -> LLVMValueRef {
        assert!(ok, "`{self}` does not support this operation");

        self.as_raw()
    }

    /// Returns the block that contains the instruction.
    pub fn block(self) -> Option<Block<'m>> {
        // SAFETY: the result is null for detached instructions.
        unsafe {
            let raw = LLVMGetInstructionParent(self.as_raw());
            (!raw.is_null()).then(|| Block::from_raw(raw))
        }
    }

    /// Returns the next instruction of the block.
    pub fn next(self) -> Option<Instruction<'m>> {
        self.block()?;

        // SAFETY: the instruction belongs to a block.
        unsafe { Self::wrap(LLVMGetNextInstruction(self.as_raw())) }
    }

    /// Returns the previous instruction of the block.
    pub fn prev(self) -> Option<Instruction<'m>> {
        self.block()?;

        // SAFETY: the instruction belongs to a block.
        unsafe { Self::wrap(LLVMGetPreviousInstruction(self.as_raw())) }
    }

    /// Creates a detached copy.
    ///
    /// It leaks unless it is inserted with [`Builder::insert`](crate::Builder::insert)
    /// or deleted with [`Instruction::delete`].
    pub fn duplicate(self) -> Instruction<'m> {
        // SAFETY: instructions can always be cloned.
        unsafe { Self::from_raw(LLVMInstructionClone(self.as_raw())) }
    }

    /// Detaches the instruction from its block without deleting it.
    ///
    /// # Safety
    ///
    /// The instruction must be inserted or deleted again before the module is
    /// dropped.
    #[track_caller]
    pub unsafe fn detach(self) {
        let raw = self.expect(self.block().is_some());

        crate::builder::invalidate();

        // SAFETY: the instruction is attached.
        unsafe { LLVMInstructionRemoveFromParent(raw) }
    }

    /// Removes the instruction from its block and deletes it.
    ///
    /// # Safety
    ///
    /// The instruction must have no remaining uses, and no handle to it may be
    /// used afterwards.
    #[track_caller]
    pub unsafe fn erase(self) {
        let raw = self.expect(self.block().is_some());

        crate::builder::invalidate();

        // SAFETY: the instruction is attached; the caller guarantees the rest.
        unsafe { LLVMInstructionEraseFromParent(raw) }
    }

    /// Deletes a detached instruction.
    ///
    /// # Safety
    ///
    /// The instruction must have no remaining uses, and no handle to it may be
    /// used afterwards.
    #[track_caller]
    pub unsafe fn delete(self) {
        let raw = self.expect(self.block().is_none());

        crate::builder::invalidate();

        // SAFETY: the instruction is detached; the caller guarantees the rest.
        unsafe { LLVMDeleteInstruction(raw) }
    }
}

/// Comparisons and arithmetic flags.
impl Instruction<'_> {
    /// Returns the predicate of an integer comparison.
    pub fn int_pred(self) -> Option<IntPred> {
        // SAFETY: the opcode is checked.
        self.only(self.op() == Opcode::ICmp)
            .map(|raw| unsafe { LLVMGetICmpPredicate(raw).into() })
    }

    /// Returns the predicate of a floating-point comparison.
    pub fn float_pred(self) -> Option<FloatPred> {
        // SAFETY: the opcode is checked.
        self.only(self.op() == Opcode::FCmp)
            .map(|raw| unsafe { LLVMGetFCmpPredicate(raw).into() })
    }
}

macro_rules! bits {
    ($($(#[$doc:meta])* $get:ident, $set:ident = $g:ident, $s:ident if $test:expr;)*) => {
        impl Instruction<'_> {
            $(
                $(#[$doc])*
                pub fn $get(self) -> Option<bool> {
                    let test: fn(Self) -> bool = $test;

                    // SAFETY: the opcode is checked.
                    self.only(test(self)).map(|raw| unsafe { $g(raw) != 0 })
                }

                #[doc = concat!("Sets the flag read by [`Instruction::", stringify!($get), "`].")]
                #[track_caller]
                pub fn $set(self, on: bool) {
                    let test: fn(Self) -> bool = $test;
                    let raw = self.expect(test(self));

                    // SAFETY: the opcode is checked.
                    unsafe { $s(raw, on as c_int) }
                }
            )*
        }
    };
}

fn wraps(i: Instruction<'_>) -> bool {
    matches!(
        i.op(),
        Opcode::Add | Opcode::Sub | Opcode::Mul | Opcode::Shl | Opcode::Trunc
    )
}

bits! {
    /// Returns whether both operands of an integer comparison have the same sign.
    same_sign, set_same_sign = LLVMGetICmpSameSign, LLVMSetICmpSameSign
        if |i| i.op() == Opcode::ICmp;
    /// Returns whether an operation has no unsigned wrap.
    nuw, set_nuw = LLVMGetNUW, LLVMSetNUW if wraps;
    /// Returns whether an operation has no signed wrap.
    nsw, set_nsw = LLVMGetNSW, LLVMSetNSW if wraps;
    /// Returns whether a division or right shift is exact.
    exact, set_exact = LLVMGetExact, LLVMSetExact
        if |i| matches!(i.op(), Opcode::UDiv | Opcode::SDiv | Opcode::LShr | Opcode::AShr);
    /// Returns whether the operand of a conversion is not negative.
    nneg, set_nneg = LLVMGetNNeg, LLVMSetNNeg if |i| matches!(i.op(), Opcode::ZExt | Opcode::UIToFP);
    /// Returns whether the operands of an `or` share no bits.
    disjoint, set_disjoint = LLVMGetIsDisjoint, LLVMSetIsDisjoint if |i| i.op() == Opcode::Or;
    /// Returns whether a memory access is volatile.
    volatile, set_volatile = LLVMGetVolatile, LLVMSetVolatile
        if |i| matches!(i.op(), Opcode::Load | Opcode::Store | Opcode::AtomicRMW | Opcode::AtomicCmpXchg);
    /// Returns whether a compare-exchange may fail spuriously.
    weak, set_weak = LLVMGetWeak, LLVMSetWeak if |i| i.op() == Opcode::AtomicCmpXchg;
    /// Returns whether a landing pad is a cleanup.
    cleanup, set_cleanup = LLVMIsCleanup, LLVMSetCleanup if |i| i.op() == Opcode::LandingPad;
}

impl Instruction<'_> {
    /// Returns the fast-math flags, if the instruction supports them.
    pub fn fast_math(self) -> Option<FastMath> {
        // SAFETY: the support is checked.
        unsafe {
            (LLVMCanValueUseFastMathFlags(self.as_raw()) != 0)
                .then(|| FastMath(LLVMGetFastMathFlags(self.as_raw())))
        }
    }

    /// Sets the fast-math flags.
    #[track_caller]
    pub fn set_fast_math(self, flags: FastMath) {
        // SAFETY: the support is checked.
        unsafe {
            let raw = self.expect(LLVMCanValueUseFastMathFlags(self.as_raw()) != 0);
            LLVMSetFastMathFlags(raw, flags.0 as _);
        }
    }
}

/// Memory accesses.
impl<'m> Instruction<'m> {
    /// Returns the alignment in bytes of a memory access or allocation.
    pub fn align(self) -> Option<u32> {
        // SAFETY: the opcode is checked.
        self.only(self.has_align())
            .map(|raw| unsafe { LLVMGetAlignment(raw) })
    }

    /// Sets the alignment in bytes of a memory access or allocation.
    #[track_caller]
    pub fn set_align(self, bytes: u32) {
        assert!(bytes.is_power_of_two(), "invalid alignment {bytes}");
        let raw = self.expect(self.has_align());

        // SAFETY: the opcode and alignment are checked.
        unsafe { LLVMSetAlignment(raw, bytes) }
    }

    fn has_align(self) -> bool {
        matches!(
            self.op(),
            Opcode::Alloca
                | Opcode::Load
                | Opcode::Store
                | Opcode::AtomicRMW
                | Opcode::AtomicCmpXchg
        )
    }

    /// Returns the type allocated by an `alloca`.
    pub fn alloc_type(self) -> Option<Type<'m>> {
        // SAFETY: the opcode is checked.
        self.only(self.op() == Opcode::Alloca)
            .map(|raw| unsafe { Type::from_raw(LLVMGetAllocatedType(raw)) })
    }

    /// Returns the source element type of a `getelementptr`.
    pub fn gep_type(self) -> Option<Type<'m>> {
        // SAFETY: the opcode is checked.
        self.only(self.op() == Opcode::Gep)
            .map(|raw| unsafe { Type::from_raw(LLVMGetGEPSourceElementType(raw)) })
    }

    /// Returns the wrapping flags of a `getelementptr`.
    pub fn gep_flags(self) -> Option<GepFlags> {
        // SAFETY: the opcode is checked.
        self.only(self.op() == Opcode::Gep)
            .map(|raw| unsafe { GepFlags(LLVMGEPGetNoWrapFlags(raw)) })
    }

    /// Sets the wrapping flags of a `getelementptr`.
    #[track_caller]
    pub fn set_gep_flags(self, flags: GepFlags) {
        let raw = self.expect(self.op() == Opcode::Gep);

        // SAFETY: the opcode is checked.
        unsafe { LLVMGEPSetNoWrapFlags(raw, flags.0) }
    }

    /// Reports whether the instruction is atomic. Loads and stores are if they
    /// have an ordering.
    pub fn is_atomic(self) -> bool {
        // SAFETY: the instruction is valid.
        unsafe { LLVMIsAtomic(self.as_raw()) != 0 }
    }

    fn has_ordering(self) -> bool {
        matches!(
            self.op(),
            Opcode::Load | Opcode::Store | Opcode::AtomicRMW | Opcode::Fence
        )
    }

    /// Returns the ordering of a load, store, read-modify-write or fence.
    pub fn ordering(self) -> Option<Ordering> {
        // SAFETY: the opcode is checked.
        self.only(self.has_ordering())
            .map(|raw| unsafe { LLVMGetOrdering(raw).into() })
    }

    /// Sets the ordering of a load, store, read-modify-write or fence.
    #[track_caller]
    pub fn set_ordering(self, order: Ordering) {
        let raw = self.expect(self.has_ordering());

        // SAFETY: the opcode is checked; the verifier checks the ordering.
        unsafe { LLVMSetOrdering(raw, order.into()) }
    }

    /// Returns the operation of an atomic read-modify-write.
    pub fn rmw_op(self) -> Option<RmwOp> {
        // SAFETY: the opcode is checked.
        self.only(self.op() == Opcode::AtomicRMW)
            .map(|raw| unsafe { LLVMGetAtomicRMWBinOp(raw).into() })
    }

    /// Sets the operation of an atomic read-modify-write.
    #[track_caller]
    pub fn set_rmw_op(self, op: RmwOp) {
        let raw = self.expect(self.op() == Opcode::AtomicRMW);

        // SAFETY: the opcode is checked; the verifier checks the operand type.
        unsafe { LLVMSetAtomicRMWBinOp(raw, op.into()) }
    }

    /// Returns the synchronization scope of an atomic instruction.
    pub fn sync_scope(self) -> Option<SyncScope<'m>> {
        // SAFETY: the instruction is atomic, and its context has the scope.
        self.only(self.is_atomic()).map(|raw| unsafe {
            SyncScope::from_raw(LLVMGetAtomicSyncScopeID(raw), self.raw_ctx())
        })
    }

    /// Sets the synchronization scope of an atomic instruction.
    #[track_caller]
    pub fn set_sync_scope(self, scope: SyncScope<'m>) {
        let raw = self.expect(self.is_atomic());
        let scope = scope.id_in(self.raw_ctx());

        // SAFETY: the instruction is atomic.
        unsafe { LLVMSetAtomicSyncScopeID(raw, scope) }
    }

    /// Reports whether an atomic instruction synchronizes a single thread.
    pub fn single_thread(self) -> Option<bool> {
        // SAFETY: the instruction is atomic.
        self.only(self.is_atomic())
            .map(|raw| unsafe { LLVMIsAtomicSingleThread(raw) != 0 })
    }

    /// Restricts an atomic instruction to a single thread, or to the system.
    #[track_caller]
    pub fn set_single_thread(self, on: bool) {
        let raw = self.expect(self.is_atomic());

        // SAFETY: the instruction is atomic.
        unsafe { LLVMSetAtomicSingleThread(raw, on as c_int) }
    }

    /// Returns the success and failure orderings of a compare-exchange.
    pub fn cas_orderings(self) -> Option<(Ordering, Ordering)> {
        // SAFETY: the opcode is checked.
        self.only(self.op() == Opcode::AtomicCmpXchg)
            .map(|raw| unsafe {
                (
                    LLVMGetCmpXchgSuccessOrdering(raw).into(),
                    LLVMGetCmpXchgFailureOrdering(raw).into(),
                )
            })
    }

    /// Sets the success and failure orderings of a compare-exchange.
    #[track_caller]
    pub fn set_cas_orderings(self, success: Ordering, failure: Ordering) {
        let raw = self.expect(self.op() == Opcode::AtomicCmpXchg);

        // SAFETY: the opcode is checked; the verifier checks the orderings.
        unsafe {
            LLVMSetCmpXchgSuccessOrdering(raw, success.into());
            LLVMSetCmpXchgFailureOrdering(raw, failure.into());
        }
    }
}

/// Control flow.
impl<'m> Instruction<'m> {
    /// Reports whether this is a terminator.
    pub fn is_terminator(self) -> bool {
        // SAFETY: this is an instruction.
        unsafe { !LLVMIsATerminatorInst(self.as_raw()).is_null() }
    }

    /// Returns the number of successors of a terminator, or zero.
    pub fn succ_count(self) -> u32 {
        if !self.is_terminator() {
            return 0;
        }

        // SAFETY: this is a terminator.
        unsafe { LLVMGetNumSuccessors(self.as_raw()) }
    }

    /// Iterates over the successors of a terminator.
    pub fn succs(self) -> impl DoubleEndedIterator<Item = Block<'m>> {
        // SAFETY: the indices are in range.
        (0..self.succ_count())
            .map(move |i| unsafe { Block::from_raw(LLVMGetSuccessor(self.as_raw(), i)) })
    }

    /// Replaces one successor.
    #[track_caller]
    pub fn set_succ(self, idx: u32, block: Block<'m>) {
        let raw = self.expect(idx < self.succ_count());
        self.expect_sibling(block);

        // SAFETY: the index is in range, and the block is in the same function.
        unsafe { LLVMSetSuccessor(raw, idx, block.as_raw()) }
    }

    #[track_caller]
    fn expect_sibling(self, block: Block<'m>) {
        let func = self.block().and_then(Block::func);

        assert!(
            func.is_some() && block.func() == func,
            "the block belongs to another function"
        );
    }

    #[track_caller]
    fn expect_usable(self, v: Value<'m>) {
        let func = self.block().and_then(Block::func);

        assert!(
            // SAFETY: the function is valid and so is its module.
            func.is_some_and(|f| unsafe { v.usable_in(f.as_raw(), f.raw_module()) }),
            "`{v}` belongs to another function"
        );
    }

    /// Returns the condition of a conditional branch or switch.
    pub fn cond(self) -> Option<Value<'m>> {
        // SAFETY: the opcode is checked.
        match self.op() {
            Opcode::CondBr => Some(unsafe { Value::from_raw(LLVMGetCondition(self.as_raw())) }),
            Opcode::Switch => self.operand(0),
            _ => None,
        }
    }

    /// Sets the condition of a conditional branch.
    #[track_caller]
    pub fn set_cond(self, v: Value<'m>) {
        let raw = self.expect(self.op() == Opcode::CondBr);
        self.expect_usable(v);
        assert!(v.ty().is_int() && v.ty().bits() == 1, "expected an `i1`");

        // SAFETY: the opcode and operand are checked.
        unsafe { LLVMSetCondition(raw, v.as_raw()) }
    }

    /// Returns the default destination of a switch.
    pub fn switch_default(self) -> Option<Block<'m>> {
        // SAFETY: the opcode is checked.
        self.only(self.op() == Opcode::Switch)
            .map(|raw| unsafe { Block::from_raw(LLVMGetSwitchDefaultDest(raw)) })
    }

    /// Adds a case to a switch.
    #[track_caller]
    pub fn add_case(self, on: Value<'m>, block: Block<'m>) {
        let raw = self.expect(self.op() == Opcode::Switch);
        self.expect_sibling(block);
        self.expect_case(on);

        // SAFETY: the case is a constant of the condition type.
        unsafe { LLVMAddCase(raw, on.as_raw(), block.as_raw()) }
    }

    #[track_caller]
    fn expect_case(self, on: Value<'m>) {
        assert!(
            on.kind() == ValueKind::ConstantInt && self.cond().is_some_and(|c| c.ty() == on.ty()),
            "`{on}` is not a valid case"
        );
    }

    /// Iterates over the cases of a switch, without the default.
    pub fn cases(self) -> impl Iterator<Item = (Value<'m>, Block<'m>)> {
        let len = if self.op() == Opcode::Switch {
            self.succ_count()
        } else {
            1
        };

        // SAFETY: successor 0 is the default, and the indices are in range.
        (1..len).map(move |i| unsafe {
            (
                Value::from_raw(LLVMGetSwitchCaseValue(self.as_raw(), i)),
                Block::from_raw(LLVMGetSuccessor(self.as_raw(), i)),
            )
        })
    }

    /// Replaces the value of a switch case, counted without the default.
    #[track_caller]
    pub fn set_case(self, idx: u32, on: Value<'m>) {
        let raw = self.expect(self.op() == Opcode::Switch && idx + 1 < self.succ_count());
        self.expect_case(on);

        // SAFETY: the index and value are checked.
        unsafe { LLVMSetSwitchCaseValue(raw, idx + 1, on.as_raw()) }
    }

    /// Adds a destination to an indirect branch.
    #[track_caller]
    pub fn add_dest(self, block: Block<'m>) {
        let raw = self.expect(self.op() == Opcode::IndirectBr);
        self.expect_sibling(block);

        // SAFETY: the opcode and block are checked.
        unsafe { LLVMAddDestination(raw, block.as_raw()) }
    }
}

/// Phi nodes.
impl<'m> Instruction<'m> {
    /// Adds incoming values to a phi.
    #[track_caller]
    pub fn add_incoming(self, edges: &[(Value<'m>, Block<'m>)]) {
        let raw = self.expect(self.op() == Opcode::Phi);

        for &(v, block) in edges {
            self.expect_usable(v);
            self.expect_sibling(block);
            assert!(
                v.ty() == self.ty(),
                "expected `{}`, got `{}`",
                self.ty(),
                v.ty()
            );

            let (mut v, mut block) = (v.as_raw(), block.as_raw());

            // SAFETY: the value has the type of the phi, and both belong to its
            // function.
            unsafe { LLVMAddIncoming(raw, &mut v, &mut block, 1) }
        }
    }

    /// Iterates over the incoming values of a phi.
    pub fn incoming(self) -> impl Iterator<Item = (Value<'m>, Block<'m>)> {
        // SAFETY: the opcode is checked.
        let len = self
            .only(self.op() == Opcode::Phi)
            .map_or(0, |raw| unsafe { LLVMCountIncoming(raw) });

        // SAFETY: the indices are in range.
        (0..len).map(move |i| unsafe {
            (
                Value::from_raw(LLVMGetIncomingValue(self.as_raw(), i)),
                Block::from_raw(LLVMGetIncomingBlock(self.as_raw(), i)),
            )
        })
    }
}

/// Aggregates and shuffles.
impl<'m> Instruction<'m> {
    /// Returns the indices of an `extractvalue` or `insertvalue`.
    pub fn indices(self) -> Option<&'m [u32]> {
        // SAFETY: the opcode is checked; the indices are owned by the
        // instruction and never modified.
        self.only(matches!(
            self.op(),
            Opcode::ExtractValue | Opcode::InsertValue
        ))
        .map(|raw| unsafe {
            std::slice::from_raw_parts(LLVMGetIndices(raw), LLVMGetNumIndices(raw) as usize)
        })
    }

    /// Iterates over the mask of a shuffle. `None` marks an undefined element.
    pub fn mask(self) -> impl Iterator<Item = Option<u32>> {
        // SAFETY: the opcode is checked and the indices are in range.
        let len = self
            .only(self.op() == Opcode::ShuffleVector)
            .map_or(0, |raw| unsafe { LLVMGetNumMaskElements(raw) });

        (0..len).map(move |i| unsafe {
            let v = LLVMGetMaskValue(self.as_raw(), i);
            (v != LLVMGetUndefMaskElem()).then_some(v as u32)
        })
    }
}

/// Calls.
impl<'m> Instruction<'m> {
    /// Reports whether this is a call, invoke or `callbr`.
    pub fn is_call(self) -> bool {
        matches!(self.op(), Opcode::Call | Opcode::Invoke | Opcode::CallBr)
    }

    /// Returns the number of call arguments.
    pub fn arg_count(self) -> u32 {
        // SAFETY: the opcode is checked.
        self.only(self.is_call() || matches!(self.op(), Opcode::CatchPad | Opcode::CleanupPad))
            .map_or(0, |raw| unsafe { LLVMGetNumArgOperands(raw) })
    }

    /// Iterates over the call arguments.
    pub fn args(self) -> impl DoubleEndedIterator<Item = Value<'m>> {
        (0..self.arg_count()).filter_map(move |i| self.operand(i))
    }

    /// Returns the called value.
    pub fn callee(self) -> Option<Value<'m>> {
        // SAFETY: the opcode is checked.
        self.only(self.is_call())
            .map(|raw| unsafe { Value::from_raw(LLVMGetCalledValue(raw)) })
    }

    /// Returns the called function type.
    pub fn callee_type(self) -> Option<Type<'m>> {
        // SAFETY: the opcode is checked.
        self.only(self.is_call())
            .map(|raw| unsafe { Type::from_raw(LLVMGetCalledFunctionType(raw)) })
    }

    /// Returns the calling convention of a call.
    pub fn call_conv(self) -> Option<u32> {
        // SAFETY: the opcode is checked.
        self.only(self.is_call())
            .map(|raw| unsafe { LLVMGetInstructionCallConv(raw) })
    }

    /// Sets the calling convention of a call.
    #[track_caller]
    pub fn set_call_conv(self, cc: u32) {
        assert!(cc < 1024, "invalid calling convention {cc}");
        let raw = self.expect(self.is_call());

        // SAFETY: the opcode and convention are checked.
        unsafe { LLVMSetInstructionCallConv(raw, cc) }
    }

    /// Sets the alignment attribute of one argument.
    #[track_caller]
    pub fn set_arg_align(self, idx: u32, bytes: u32) {
        assert!(bytes.is_power_of_two(), "invalid alignment {bytes}");
        let raw = self.expect(self.is_call() && idx < self.arg_count());

        // SAFETY: attribute index 0 is the return value.
        unsafe { LLVMSetInstrParamAlignment(raw, idx + 1, bytes as c_uint) }
    }

    /// Returns the tail call marker of a call.
    pub fn tail_kind(self) -> Option<TailKind> {
        // SAFETY: the opcode is checked.
        self.only(self.op() == Opcode::Call)
            .map(|raw| unsafe { LLVMGetTailCallKind(raw).into() })
    }

    /// Sets the tail call marker of a call.
    #[track_caller]
    pub fn set_tail_kind(self, kind: TailKind) {
        let raw = self.expect(self.op() == Opcode::Call);

        // SAFETY: the opcode is checked; the verifier checks `musttail`.
        unsafe { LLVMSetTailCallKind(raw, kind.into()) }
    }

    /// Returns the normal and unwind destinations of an invoke.
    pub fn invoke_dests(self) -> Option<(Block<'m>, Block<'m>)> {
        // SAFETY: the opcode is checked.
        self.only(self.op() == Opcode::Invoke).map(|raw| unsafe {
            (
                Block::from_raw(LLVMGetNormalDest(raw)),
                Block::from_raw(LLVMGetUnwindDest(raw)),
            )
        })
    }

    /// Sets the normal and unwind destinations of an invoke.
    #[track_caller]
    pub fn set_invoke_dests(self, normal: Block<'m>, unwind: Block<'m>) {
        let raw = self.expect(self.op() == Opcode::Invoke);
        self.expect_sibling(normal);
        self.expect_sibling(unwind);

        // SAFETY: the opcode and blocks are checked.
        unsafe {
            LLVMSetNormalDest(raw, normal.as_raw());
            LLVMSetUnwindDest(raw, unwind.as_raw());
        }
    }

    /// Returns the default destination of a `callbr`.
    pub fn callbr_default(self) -> Option<Block<'m>> {
        // SAFETY: the opcode is checked.
        self.only(self.op() == Opcode::CallBr)
            .map(|raw| unsafe { Block::from_raw(LLVMGetCallBrDefaultDest(raw)) })
    }

    /// Iterates over the indirect destinations of a `callbr`.
    pub fn callbr_dests(self) -> impl Iterator<Item = Block<'m>> {
        // SAFETY: the opcode is checked and the indices are in range.
        let len = self
            .only(self.op() == Opcode::CallBr)
            .map_or(0, |raw| unsafe { LLVMGetCallBrNumIndirectDests(raw) });

        (0..len)
            .map(move |i| unsafe { Block::from_raw(LLVMGetCallBrIndirectDest(self.as_raw(), i)) })
    }
}

/// Exception handling.
impl<'m> Instruction<'m> {
    /// Iterates over the clauses of a landing pad.
    pub fn clauses(self) -> impl Iterator<Item = Value<'m>> {
        // SAFETY: the opcode is checked and the indices are in range.
        let len = self
            .only(self.op() == Opcode::LandingPad)
            .map_or(0, |raw| unsafe { LLVMGetNumClauses(raw) });

        (0..len).map(move |i| unsafe { Value::from_raw(LLVMGetClause(self.as_raw(), i)) })
    }

    /// Adds a clause to a landing pad.
    #[track_caller]
    pub fn add_clause(self, v: Value<'m>) {
        let raw = self.expect(self.op() == Opcode::LandingPad);
        assert!(v.is_const(), "a clause must be a constant");
        self.expect_usable(v);

        // SAFETY: the opcode and operand are checked.
        unsafe { LLVMAddClause(raw, v.as_raw()) }
    }

    /// Adds a handler to a catch switch.
    #[track_caller]
    pub fn add_handler(self, block: Block<'m>) {
        let raw = self.expect(self.op() == Opcode::CatchSwitch);
        self.expect_sibling(block);

        // SAFETY: the opcode and block are checked.
        unsafe { LLVMAddHandler(raw, block.as_raw()) }
    }

    /// Returns the handlers of a catch switch.
    pub fn handlers(self) -> Vec<Block<'m>> {
        let Some(raw) = self.only(self.op() == Opcode::CatchSwitch) else {
            return Vec::new();
        };

        // SAFETY: the buffer has the length LLVM writes, which is initialized.
        unsafe {
            let len = LLVMGetNumHandlers(raw) as usize;
            let mut out = Vec::<Block<'m>>::with_capacity(len);
            LLVMGetHandlers(raw, out.as_mut_ptr().cast());
            out.set_len(len);

            out
        }
    }

    /// Returns one argument of a catch or cleanup pad.
    pub fn pad_arg(self, idx: u32) -> Option<Value<'m>> {
        let pad = matches!(self.op(), Opcode::CatchPad | Opcode::CleanupPad);

        // SAFETY: the opcode and index are checked.
        self.only(pad && idx < self.arg_count())
            .map(|raw| unsafe { Value::from_raw(LLVMGetArgOperand(raw, idx)) })
    }

    /// Replaces one argument of a catch or cleanup pad.
    #[track_caller]
    pub fn set_pad_arg(self, idx: u32, v: Value<'m>) {
        let pad = matches!(self.op(), Opcode::CatchPad | Opcode::CleanupPad);
        let raw = self.expect(pad && idx < self.arg_count());
        self.expect_usable(v);

        // SAFETY: the opcode, index and operand are checked.
        unsafe { LLVMSetArgOperand(raw, idx, v.as_raw()) }
    }

    /// Returns the catch switch of a catch pad.
    pub fn catch_switch(self) -> Option<Instruction<'m>> {
        // SAFETY: the opcode is checked.
        self.only(self.op() == Opcode::CatchPad)
            .map(|raw| unsafe { Self::from_raw(LLVMGetParentCatchSwitch(raw)) })
    }

    /// Sets the catch switch of a catch pad.
    #[track_caller]
    pub fn set_catch_switch(self, v: Instruction<'m>) {
        let raw = self.expect(self.op() == Opcode::CatchPad);
        assert!(v.op() == Opcode::CatchSwitch, "expected a catch switch");
        self.expect_usable(*v);

        // SAFETY: the opcodes and ownership are checked.
        unsafe { LLVMSetParentCatchSwitch(raw, v.as_raw()) }
    }
}
