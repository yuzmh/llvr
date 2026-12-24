//! Values, uses and constants.

use std::{ffi::c_uint, fmt, marker::PhantomData};

use llvm_sys::{core::*, prelude::*};

use crate::{
    block::Block,
    builder::{expect_cast, is_cast},
    ctx::Context,
    error::{Message, text},
    fix::LLVMGetRawDataValues,
    func::Function,
    global::Global,
    inst::Instruction,
    kind::{AsmDialect, GepFlags, Opcode, ValueKind},
    ty::Type,
};

/// A value: a constant, global, parameter, block or instruction.
///
/// The handle is one pointer wide. Its lifetime ties it to the module, or to
/// the context for constants that do not refer to globals. Within that
/// lifetime only `unsafe` functions can delete the value, so safe code never
/// observes a dangling handle.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Value<'m> {
    raw: LLVMValueRef,
    life: PhantomData<&'m Context>,
}

/// Declares a handle that refines [`Value`].
macro_rules! refine {
    ($(#[$doc:meta])* $name:ident, $what:literal, $test:expr) => {
        $(#[$doc])*
        #[repr(transparent)]
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name<'m>($crate::val::Value<'m>);

        impl<'m> $name<'m> {
            /// Wraps a raw value.
            ///
            /// # Safety
            ///
            #[doc = concat!("`raw` must be a valid ", $what, " that outlives the inferred lifetime.")]
            pub unsafe fn from_raw(raw: llvm_sys::prelude::LLVMValueRef) -> Self {
                // SAFETY: guaranteed by the caller.
                Self(unsafe { $crate::val::Value::from_raw(raw) })
            }

            /// Wraps a raw value that may be null.
            ///
            /// # Safety
            ///
            /// As for `from_raw` if `raw` is not null.
            pub(crate) unsafe fn wrap(raw: llvm_sys::prelude::LLVMValueRef) -> Option<Self> {
                // SAFETY: guaranteed by the caller.
                unsafe { $crate::val::Value::wrap(raw) }.map(Self)
            }
        }

        impl<'m> std::ops::Deref for $name<'m> {
            type Target = $crate::val::Value<'m>;

            fn deref(&self) -> &$crate::val::Value<'m> {
                &self.0
            }
        }

        impl<'m> From<$name<'m>> for $crate::val::Value<'m> {
            fn from(v: $name<'m>) -> Self {
                v.0
            }
        }

        impl<'m> TryFrom<$crate::val::Value<'m>> for $name<'m> {
            type Error = $crate::Error;

            fn try_from(v: $crate::val::Value<'m>) -> $crate::Result<Self> {
                let test: fn($crate::val::Value<'m>) -> bool = $test;

                if test(v) {
                    Ok(Self(v))
                } else {
                    Err($crate::Error::new(concat!("the value is not a ", $what)))
                }
            }
        }

        impl std::fmt::Display for $name<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::fmt::Display::fmt(&self.0, f)
            }
        }

        impl std::fmt::Debug for $name<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::fmt::Debug::fmt(&self.0, f)
            }
        }
    };
}

/// Declares a lazy double-ended iterator over an intrusive LLVM list.
///
/// The successor is read before an element is returned, so deleting the
/// returned element does not disturb the iteration. Moving elements may skip or
/// repeat some, but the iteration still ends with the list.
macro_rules! list {
    ($(#[$doc:meta])* $name:ident -> $item:ident, $raw:ty, $next:path, $prev:path) => {
        $(#[$doc])*
        #[derive(Clone)]
        pub struct $name<'m> {
            ends: Option<($raw, $raw)>,
            life: std::marker::PhantomData<$item<'m>>,
        }

        impl<'m> $name<'m> {
            /// Creates an iterator from the first and last elements.
            ///
            /// # Safety
            ///
            /// Both must be null or the ends of one valid list.
            pub(crate) unsafe fn new(first: $raw, last: $raw) -> Self {
                Self {
                    ends: (!first.is_null()).then_some((first, last)),
                    life: std::marker::PhantomData,
                }
            }
        }

        impl<'m> Iterator for $name<'m> {
            type Item = $item<'m>;

            fn next(&mut self) -> Option<$item<'m>> {
                let (first, last) = self.ends?;

                // SAFETY: `first` is a valid element. Its successor is null at the
                // end of the list, even if `last` has moved in front of it.
                unsafe {
                    self.ends = (first != last)
                        .then(|| ($next(first), last))
                        .filter(|(first, _)| !first.is_null());
                    Some($item::from_raw(first))
                }
            }
        }

        impl DoubleEndedIterator for $name<'_> {
            fn next_back(&mut self) -> Option<Self::Item> {
                let (first, last) = self.ends?;

                // SAFETY: `last` is a valid element, and its predecessor is null
                // at the start of the list.
                unsafe {
                    self.ends = (first != last)
                        .then(|| (first, $prev(last)))
                        .filter(|(_, last)| !last.is_null());
                    Some($item::from_raw(last))
                }
            }
        }

        impl std::iter::FusedIterator for $name<'_> {}
    };
}

impl<'m> Value<'m> {
    /// Wraps a raw value.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid value that outlives the inferred lifetime.
    pub unsafe fn from_raw(raw: LLVMValueRef) -> Self {
        debug_assert!(!raw.is_null());

        Self {
            raw,
            life: PhantomData,
        }
    }

    /// Returns the raw value.
    pub fn as_raw(self) -> LLVMValueRef {
        self.raw
    }

    /// Wraps a raw value that may be null.
    ///
    /// # Safety
    ///
    /// As for [`Value::from_raw`] if `raw` is not null.
    pub(crate) unsafe fn wrap(raw: LLVMValueRef) -> Option<Self> {
        (!raw.is_null()).then_some(Self {
            raw,
            life: PhantomData,
        })
    }

    /// Reinterprets a slice for calls that take a mutable pointer but only read.
    pub(crate) fn raw_slice(vals: &[Self]) -> *mut LLVMValueRef {
        vals.as_ptr().cast_mut().cast()
    }

    #[track_caller]
    #[doc(hidden)]
    pub fn expect_const(self, ctx: LLVMContextRef) {
        assert!(self.is_const(), "`{self}` is not a constant");
        self.ty().expect_ctx(ctx);
    }

    /// Reports whether the value may be used by an instruction of a function.
    ///
    /// Release builds of LLVM do not check this, and violating it leaves use
    /// lists that dangle once the other owner is dropped.
    ///
    /// # Safety
    ///
    /// The module must be valid, and the function valid or null.
    #[doc(hidden)]
    pub unsafe fn usable_in(self, func: LLVMValueRef, module: LLVMModuleRef) -> bool {
        use ValueKind::*;

        // SAFETY: each accessor matches the kind of the value, and the caller
        // guarantees the rest.
        unsafe {
            match self.kind() {
                Instruction => {
                    let bb = LLVMGetInstructionParent(self.raw);
                    !bb.is_null() && LLVMGetBasicBlockParent(bb) == func
                }
                Argument => LLVMGetParamParent(self.raw) == func,
                Function | GlobalVariable | GlobalAlias | GlobalIFunc => {
                    LLVMGetGlobalParent(self.raw) == module
                }
                BlockAddress => {
                    LLVMGetGlobalParent(LLVMGetBlockAddressFunction(self.raw)) == module
                }
                ConstantExpr | ConstantArray | ConstantStruct | ConstantVector
                | ConstantPtrAuth => self.operands().all(|v| v.usable_in(func, module)),
                BasicBlock => false,
                _ => LLVMGetTypeContext(LLVMTypeOf(self.raw)) == LLVMGetModuleContext(module),
            }
        }
    }

    /// Returns the kind.
    pub fn kind(self) -> ValueKind {
        // SAFETY: the value is valid.
        unsafe { LLVMGetValueKind(self.raw).into() }
    }

    /// Returns the type.
    pub fn ty(self) -> Type<'m> {
        // SAFETY: the value is valid.
        unsafe { Type::from_raw(LLVMTypeOf(self.raw)) }
    }

    /// Selects the operation that casts the value to a type.
    ///
    /// The flags tell whether the value and the result are signed. There is
    /// none for types without a cast, and `BitCast` for equal types.
    #[track_caller]
    pub fn cast_op(self, signed: bool, ty: Type<'m>, to_signed: bool) -> Option<Opcode> {
        let from = self.ty();
        let simple = |ty: Type<'_>| ty.is_int() || ty.is_float() || ty.is_ptr();
        ty.expect_ctx(self.raw_ctx());

        let lanes = |ty: Type<'_>| ty.is_vector().then(|| (ty.kind(), ty.len()));
        let (a, b) = (from.scalar(), ty.scalar());

        if lanes(from) != lanes(ty)
            || !simple(a)
            || !simple(b)
            || (a.is_ptr() && b.is_float())
            || (a.is_float() && b.is_ptr())
        {
            return is_cast(Opcode::BitCast, from, ty).then_some(Opcode::BitCast);
        }

        // SAFETY: LLVM casts between these types, lane by lane.
        let op =
            unsafe { LLVMGetCastOpcode(self.raw, signed as _, ty.as_raw(), to_signed as _).into() };

        is_cast(op, from, ty).then_some(op)
    }

    /// Returns the raw context that owns the value.
    pub fn raw_ctx(self) -> LLVMContextRef {
        // SAFETY: the value is valid.
        unsafe { LLVMGetValueContext(self.raw) }
    }

    /// Copies the name, which is empty for unnamed values.
    pub fn name(self) -> String {
        let mut len = 0;

        // SAFETY: the name is copied before anything can change it.
        unsafe {
            let ptr = LLVMGetValueName2(self.raw, &mut len);
            text(ptr, len).to_owned()
        }
    }

    /// Sets the name. LLVM appends a suffix if it is taken.
    pub fn set_name(self, name: &str) {
        // SAFETY: the pointer and length describe `name`.
        unsafe { LLVMSetValueName2(self.raw, name.as_ptr().cast(), name.len()) }
    }

    /// Prints the value to stderr.
    pub fn dump(self) {
        // SAFETY: the value is valid.
        unsafe { LLVMDumpValue(self.raw) }
    }

    /// Reports whether this is a constant.
    pub fn is_const(self) -> bool {
        // SAFETY: the value is valid.
        unsafe { LLVMIsConstant(self.raw) != 0 }
    }

    /// Reports whether this is the zero value of its type.
    pub fn is_null(self) -> bool {
        // SAFETY: the value is valid.
        unsafe { LLVMIsNull(self.raw) != 0 }
    }

    /// Reports whether this is undefined, which includes poison.
    pub fn is_undef(self) -> bool {
        // SAFETY: the value is valid.
        unsafe { LLVMIsUndef(self.raw) != 0 }
    }

    /// Reports whether this is poison.
    pub fn is_poison(self) -> bool {
        // SAFETY: the value is valid.
        unsafe { LLVMIsPoison(self.raw) != 0 }
    }

    /// Returns the value as an instruction.
    pub fn as_inst(self) -> Option<Instruction<'m>> {
        self.try_into().ok()
    }

    /// Returns the value as a function.
    pub fn as_func(self) -> Option<Function<'m>> {
        self.try_into().ok()
    }

    /// Returns the value as a global variable.
    pub fn as_global(self) -> Option<Global<'m>> {
        self.try_into().ok()
    }

    /// Returns the value as a block.
    pub fn as_block(self) -> Option<Block<'m>> {
        // SAFETY: the conversion is guarded by the check.
        unsafe {
            (LLVMValueIsBasicBlock(self.raw) != 0)
                .then(|| Block::from_raw(LLVMValueAsBasicBlock(self.raw)))
        }
    }

    /// Returns the number of operands, or zero for values without any.
    pub fn operand_count(self) -> u32 {
        // SAFETY: LLVM returns zero for values that are not users.
        unsafe { LLVMGetNumOperands(self.raw).max(0) as u32 }
    }

    /// Returns one operand.
    ///
    /// It is absent if out of range or unset, as a removed initializer.
    pub fn operand(self, idx: u32) -> Option<Value<'m>> {
        if idx >= self.operand_count() {
            return None;
        }

        // SAFETY: the index is in range.
        unsafe { Self::wrap(LLVMGetOperand(self.raw, idx)) }
    }

    /// Iterates over the operands.
    pub fn operands(self) -> impl DoubleEndedIterator<Item = Value<'m>> {
        (0..self.operand_count()).filter_map(move |i| self.operand(i))
    }

    /// Returns the use of one operand.
    pub fn operand_use(self, idx: u32) -> Option<Use<'m>> {
        if idx >= self.operand_count() {
            return None;
        }

        // SAFETY: the index is in range.
        unsafe {
            let raw = LLVMGetOperandUse(self.raw, idx);

            (!raw.is_null()).then(|| Use::from_raw(raw))
        }
    }

    /// Replaces one operand.
    ///
    /// # Safety
    ///
    /// The operand must be legal for this user: constants must stay valid
    /// constants, and both values must belong to the same function or module.
    #[track_caller]
    pub unsafe fn set_operand(self, idx: u32, v: Value<'m>) {
        assert!(idx < self.operand_count(), "operand {idx} is out of range");

        // SAFETY: the index is in range and the caller guarantees the rest.
        unsafe { LLVMSetOperand(self.raw, idx, v.raw) }
    }

    /// Returns the uses of the value.
    ///
    /// They are collected first, because safe methods such as
    /// [`Instruction::add_incoming`] move the list that LLVM keeps.
    pub fn uses(self) -> Vec<Use<'m>> {
        let mut out = Vec::new();

        // SAFETY: the value is valid, and null ends the list.
        unsafe {
            let mut raw = LLVMGetFirstUse(self.raw);

            while !raw.is_null() {
                out.push(Use::from_raw(raw));
                raw = LLVMGetNextUse(raw);
            }
        }

        out
    }

    /// Reports whether anything uses the value.
    pub fn is_used(self) -> bool {
        // SAFETY: the value is valid.
        unsafe { !LLVMGetFirstUse(self.raw).is_null() }
    }

    /// Replaces every use of the value.
    ///
    /// # Safety
    ///
    /// `new` must be usable wherever the value is, so both must belong to the
    /// same function or module, or `new` must be a constant.
    #[track_caller]
    pub unsafe fn replace_uses(self, new: Value<'m>) {
        assert!(self != new, "a value cannot replace itself");
        assert!(self.ty() == new.ty(), "the replacement has another type");

        crate::builder::invalidate();

        // SAFETY: the types match and the caller guarantees the ownership.
        unsafe { LLVMReplaceAllUsesWith(self.raw, new.raw) }
    }
}

/// Reading constants.
impl<'m> Value<'m> {
    fn small_int(self) -> bool {
        self.kind() == ValueKind::ConstantInt && self.ty().scalar().bits() <= 64
    }

    /// Returns an integer constant of at most 64 bits, zero-extended.
    pub fn as_u64(self) -> Option<u64> {
        // SAFETY: the value is an integer constant that fits.
        self.small_int()
            .then(|| unsafe { LLVMConstIntGetZExtValue(self.raw) })
    }

    /// Returns an integer constant of at most 64 bits, sign-extended.
    pub fn as_i64(self) -> Option<i64> {
        // SAFETY: the value is an integer constant that fits.
        self.small_int()
            .then(|| unsafe { LLVMConstIntGetSExtValue(self.raw) })
    }

    /// Returns a floating-point constant and whether the conversion was inexact.
    pub fn as_f64(self) -> Option<(f64, bool)> {
        if self.kind() != ValueKind::ConstantFP {
            return None;
        }

        let mut inexact = 0;

        // SAFETY: the value is a floating-point constant.
        let v = unsafe { LLVMConstRealGetDouble(self.raw, &mut inexact) };

        Some((v, inexact != 0))
    }

    fn small_byte(self) -> bool {
        self.kind() == ValueKind::ConstantByte && self.ty().scalar().bits() <= 64
    }

    /// Returns a byte constant of at most 64 bits, zero-extended.
    pub fn byte_u64(self) -> Option<u64> {
        // SAFETY: the value is a byte constant that fits.
        self.small_byte()
            .then(|| unsafe { LLVMConstByteGetZExtValue(self.raw) })
    }

    /// Returns a byte constant of at most 64 bits, sign-extended.
    pub fn byte_i64(self) -> Option<i64> {
        // SAFETY: the value is a byte constant that fits.
        self.small_byte()
            .then(|| unsafe { LLVMConstByteGetSExtValue(self.raw) })
    }

    fn is_data(self) -> bool {
        matches!(
            self.kind(),
            ValueKind::ConstantDataArray | ValueKind::ConstantDataVector
        )
    }

    /// Reports whether this is a constant array of 8-bit integers.
    pub fn is_str(self) -> bool {
        // SAFETY: the kind is checked first.
        self.is_data() && unsafe { LLVMIsConstantString(self.raw) != 0 }
    }

    /// Returns the bytes of a constant string.
    pub fn as_str_bytes(self) -> Option<&'m [u8]> {
        if !self.is_str() {
            return None;
        }

        let mut len = 0;

        // SAFETY: the data is owned by the constant.
        unsafe {
            let ptr = LLVMGetAsString(self.raw, &mut len);
            Some(std::slice::from_raw_parts(ptr.cast(), len))
        }
    }

    /// Returns the native-endian bytes of a constant data array or vector.
    pub fn data(self) -> Option<&'m [u8]> {
        if !self.is_data() {
            return None;
        }

        let mut len = 0usize;

        // SAFETY: the data is owned by the constant.
        unsafe {
            let ptr = LLVMGetRawDataValues(self.raw, &mut len);
            Some(std::slice::from_raw_parts(ptr.cast(), len))
        }
    }

    /// Returns one element of a constant aggregate.
    pub fn elem(self, idx: u32) -> Option<Value<'m>> {
        if !self.is_const() {
            return None;
        }

        // SAFETY: LLVM returns null if the element does not exist.
        unsafe { Self::wrap(LLVMGetAggregateElement(self.raw, idx)) }
    }

    /// Returns the opcode of a constant expression.
    pub fn expr_op(self) -> Option<Opcode> {
        // SAFETY: the kind is checked first.
        (self.kind() == ValueKind::ConstantExpr)
            .then(|| unsafe { LLVMGetConstOpcode(self.raw).into() })
    }

    /// Returns the function and block of a block address.
    pub fn block_address(self) -> Option<(Function<'m>, Block<'m>)> {
        // SAFETY: the kind is checked first.
        (self.kind() == ValueKind::BlockAddress).then(|| unsafe {
            (
                Function::from_raw(LLVMGetBlockAddressFunction(self.raw)),
                Block::from_raw(LLVMGetBlockAddressBasicBlock(self.raw)),
            )
        })
    }

    /// Returns the parts of a signed pointer constant.
    pub fn ptr_auth(self) -> Option<PtrAuth<'m>> {
        // SAFETY: the kind is checked first.
        (self.kind() == ValueKind::ConstantPtrAuth).then(|| unsafe {
            PtrAuth {
                ptr: Self::from_raw(LLVMGetConstantPtrAuthPointer(self.raw)),
                key: Self::from_raw(LLVMGetConstantPtrAuthKey(self.raw)),
                disc: Self::from_raw(LLVMGetConstantPtrAuthDiscriminator(self.raw)),
                addr_disc: Self::from_raw(LLVMGetConstantPtrAuthAddrDiscriminator(self.raw)),
            }
        })
    }
}

/// The parts of a signed pointer constant.
#[derive(Clone, Copy, Debug)]
pub struct PtrAuth<'m> {
    /// The pointer to sign.
    pub ptr: Value<'m>,
    /// The `i32` key.
    pub key: Value<'m>,
    /// The `i64` discriminator.
    pub disc: Value<'m>,
    /// The address discriminator, or a null pointer.
    pub addr_disc: Value<'m>,
}

/// Reading inline assembly.
impl<'m> Value<'m> {
    fn is_asm(self) -> bool {
        self.kind() == ValueKind::InlineAsm
    }

    /// Returns the code and constraints of an inline assembly value.
    pub fn asm_text(self) -> Option<(&'m str, &'m str)> {
        if !self.is_asm() {
            return None;
        }

        let (mut code, mut cons) = (0, 0);

        // SAFETY: the strings are owned by the uniqued value.
        unsafe {
            let c = LLVMGetInlineAsmAsmString(self.raw, &mut code);
            let k = LLVMGetInlineAsmConstraintString(self.raw, &mut cons);
            Some((text(c, code), text(k, cons)))
        }
    }

    /// Returns the options of an inline assembly value.
    pub fn asm_opts(self) -> Option<crate::Asm> {
        // SAFETY: the kind is checked first.
        self.is_asm().then(|| unsafe {
            crate::Asm {
                effects: LLVMGetInlineAsmHasSideEffects(self.raw) != 0,
                align_stack: LLVMGetInlineAsmNeedsAlignedStack(self.raw) != 0,
                can_throw: LLVMGetInlineAsmCanUnwind(self.raw) != 0,
                dialect: AsmDialect::from(LLVMGetInlineAsmDialect(self.raw)),
            }
        })
    }

    /// Returns the function type of an inline assembly value.
    pub fn asm_type(self) -> Option<Type<'m>> {
        // SAFETY: the kind is checked first.
        self.is_asm()
            .then(|| unsafe { Type::from_raw(LLVMGetInlineAsmFunctionType(self.raw)) })
    }
}

macro_rules! const_unary {
    ($($(#[$doc:meta])* $name:ident = $f:ident;)*) => {
        $(
            $(#[$doc])*
            #[track_caller]
            pub fn $name(self) -> Value<'m> {
                self.expect_const_int();

                // SAFETY: the operand is an integer constant.
                unsafe { Self::from_raw($f(self.raw)) }
            }
        )*
    };
}

macro_rules! const_binary {
    ($($(#[$doc:meta])* $name:ident = $f:ident;)*) => {
        $(
            $(#[$doc])*
            #[track_caller]
            pub fn $name(self, rhs: Value<'m>) -> Value<'m> {
                self.expect_const_int();
                assert!(
                    rhs.is_const() && rhs.ty() == self.ty(),
                    "constant operands must have one type"
                );

                // SAFETY: the operands are integer constants of one type.
                unsafe { Self::from_raw($f(self.raw, rhs.raw)) }
            }
        )*
    };
}

macro_rules! const_cast {
    ($($(#[$doc:meta])* $name:ident = $f:ident, $op:expr;)*) => {
        $(
            $(#[$doc])*
            #[track_caller]
            pub fn $name(self, ty: Type<'m>) -> Value<'m> {
                self.expect_const(ty.raw_ctx());
                expect_cast($op, self.ty(), ty);

                // SAFETY: the cast is valid.
                unsafe { Self::from_raw($f(self.raw, ty.as_raw())) }
            }
        )*
    };
}

/// Folding constant expressions.
impl<'m> Value<'m> {
    #[track_caller]
    fn expect_const_int(self) {
        assert!(
            self.is_const() && self.ty().scalar().is_int(),
            "`{self}` is not an integer constant"
        );
    }

    const_unary! {
        /// Constant negation.
        const_neg = LLVMConstNeg;
        /// Constant negation without signed wrap.
        const_nsw_neg = LLVMConstNSWNeg;
        /// Constant bitwise complement.
        const_not = LLVMConstNot;
    }

    const_binary! {
        /// Constant addition.
        const_add = LLVMConstAdd;
        /// Constant addition without signed wrap.
        const_nsw_add = LLVMConstNSWAdd;
        /// Constant addition without unsigned wrap.
        const_nuw_add = LLVMConstNUWAdd;
        /// Constant subtraction.
        const_sub = LLVMConstSub;
        /// Constant subtraction without signed wrap.
        const_nsw_sub = LLVMConstNSWSub;
        /// Constant subtraction without unsigned wrap.
        const_nuw_sub = LLVMConstNUWSub;
        /// Constant exclusive or.
        const_xor = LLVMConstXor;
    }

    const_cast! {
        /// Constant integer truncation.
        const_trunc = LLVMConstTrunc, Opcode::Trunc;
        /// Constant pointer to integer conversion.
        const_ptr_to_int = LLVMConstPtrToInt, Opcode::PtrToInt;
        /// Constant integer to pointer conversion.
        const_int_to_ptr = LLVMConstIntToPtr, Opcode::IntToPtr;
        /// Constant reinterpretation.
        const_bitcast = LLVMConstBitCast, Opcode::BitCast;
        /// Constant address space conversion.
        const_space_cast = LLVMConstAddrSpaceCast, Opcode::AddrSpaceCast;
    }

    /// Constant address computation over elements of type `ty`.
    ///
    /// # Safety
    ///
    /// The indices must be valid for `ty`; LLVM does not check them.
    #[track_caller]
    pub unsafe fn const_gep(self, ty: Type<'m>, idx: &[Value<'m>], flags: GepFlags) -> Value<'m> {
        self.expect_const(ty.raw_ctx());
        assert!(self.ty().scalar().is_ptr(), "`{self}` is not a pointer");

        for v in idx {
            v.expect_const(ty.raw_ctx());
        }

        // SAFETY: the operands are constants and the caller checked the indices.
        unsafe {
            Self::from_raw(LLVMConstGEPWithNoWrapFlags(
                ty.as_raw(),
                self.raw,
                Self::raw_slice(idx),
                idx.len() as c_uint,
                flags.0,
            ))
        }
    }

    /// A constant vector of equally typed scalars.
    #[track_caller]
    pub fn const_vector(vals: &[Value<'m>]) -> Value<'m> {
        let first = vals.first().expect("a vector needs at least one element");
        let ty = first.ty();

        for v in vals {
            v.expect_const(ty.raw_ctx());
            assert!(v.ty() == ty, "vector elements must have one type");
        }

        let ok = ty.is_int() || ty.is_float() || ty.is_ptr();
        assert!(ok, "`{ty}` cannot be a vector element");

        // SAFETY: the elements are constants of one scalar type.
        unsafe { Self::from_raw(LLVMConstVector(Self::raw_slice(vals), vals.len() as c_uint)) }
    }

    /// Extracts an element of a constant vector.
    #[track_caller]
    pub fn const_extract(self, idx: Value<'m>) -> Value<'m> {
        assert!(
            self.is_const() && self.ty().is_vector() && idx.is_const() && idx.ty().is_int(),
            "invalid constant element extraction"
        );

        // SAFETY: the operands are valid constants.
        unsafe { Self::from_raw(LLVMConstExtractElement(self.raw, idx.raw)) }
    }

    /// Replaces an element of a constant vector.
    #[track_caller]
    pub fn const_insert(self, v: Value<'m>, idx: Value<'m>) -> Value<'m> {
        assert!(
            self.is_const()
                && self.ty().is_vector()
                && v.is_const()
                && v.ty() == self.ty().elem()
                && idx.is_const()
                && idx.ty().is_int(),
            "invalid constant element insertion"
        );

        // SAFETY: the operands are valid constants.
        unsafe { Self::from_raw(LLVMConstInsertElement(self.raw, v.raw, idx.raw)) }
    }

    /// Shuffles two constant vectors by a constant `i32` vector mask.
    #[track_caller]
    pub fn const_shuffle(self, other: Value<'m>, mask: Value<'m>) -> Value<'m> {
        assert!(self.is_const() && other.is_const(), "expected constants");
        crate::builder::expect_shuffle(self, other, mask);

        // SAFETY: the operands are valid constants.
        unsafe { Self::from_raw(LLVMConstShuffleVector(self.raw, other.raw, mask.raw)) }
    }

    /// A signed pointer constant.
    #[track_caller]
    pub fn const_ptr_auth(auth: PtrAuth<'m>) -> Value<'m> {
        let ctx = auth.ptr.raw_ctx();

        for v in [auth.ptr, auth.key, auth.disc, auth.addr_disc] {
            v.expect_const(ctx);
        }

        let ok = auth.ptr.ty().is_ptr()
            && auth.addr_disc.ty().is_ptr()
            && auth.key.kind() == ValueKind::ConstantInt
            && auth.key.ty().bits() == 32
            && auth.disc.kind() == ValueKind::ConstantInt
            && auth.disc.ty().bits() == 64;
        assert!(ok, "invalid signed pointer operands");

        // SAFETY: the operands have the kinds LLVM expects.
        unsafe {
            Self::from_raw(LLVMConstantPtrAuth(
                auth.ptr.raw,
                auth.key.raw,
                auth.disc.raw,
                auth.addr_disc.raw,
            ))
        }
    }
}

impl fmt::Display for Value<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // SAFETY: the value is valid and the string is owned.
        f.write_str(&unsafe { Message::from_raw(LLVMPrintValueToString(self.raw)) })
    }
}

impl fmt::Debug for Value<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}({self})", self.kind())
    }
}

/// One use of a value by a user.
///
/// It is a copy: LLVM moves its own record when the operands of the user grow.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Use<'m> {
    /// The value that is used.
    pub value: Value<'m>,
    /// The instruction or constant that uses it.
    pub user: Value<'m>,
}

impl Use<'_> {
    /// Reads a raw use.
    ///
    /// # Safety
    ///
    /// `raw` must be valid, and its values must outlive the inferred lifetime.
    pub unsafe fn from_raw(raw: LLVMUseRef) -> Self {
        // SAFETY: guaranteed by the caller.
        unsafe {
            Self {
                value: Value::from_raw(LLVMGetUsedValue(raw)),
                user: Value::from_raw(LLVMGetUser(raw)),
            }
        }
    }
}

impl fmt::Debug for Use<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Use({} in {})", self.value, self.user)
    }
}

const _: () = {
    assert!(size_of::<Value<'static>>() == size_of::<LLVMValueRef>());
    assert!(size_of::<Type<'static>>() == size_of::<LLVMTypeRef>());
};
