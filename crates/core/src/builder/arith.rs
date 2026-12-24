//! Arithmetic, comparisons and conversions.

use std::ffi::c_int;

use llvm_sys::core::*;

use super::{Builder, expect_cast, expect_float, expect_int, expect_same};
use crate::{
    error::with_cstr,
    kind::{FloatPred, IntPred, Opcode},
    ty::Type,
    val::Value,
};

macro_rules! binary {
    ($check:ident; $($(#[$doc:meta])* $name:ident = $f:ident;)*) => {
        impl<'m> Builder<'m> {
            $(
                $(#[$doc])*
                #[inline]
                #[track_caller]
                pub fn $name(&self, a: Value<'m>, b: Value<'m>, name: &str) -> Value<'m> {
                    if cfg!(debug_assertions) { $check(self.expect_pair(a, b)); }

                    // SAFETY: the operands are usable here and have one valid type.
                    with_cstr(name, |p| unsafe {
                        self.out($f(self.raw, a.as_raw(), b.as_raw(), p))
                    })
                }
            )*
        }
    };
}

macro_rules! unary {
    ($check:ident; $($(#[$doc:meta])* $name:ident = $f:ident;)*) => {
        impl<'m> Builder<'m> {
            $(
                $(#[$doc])*
                #[inline]
                #[track_caller]
                pub fn $name(&self, v: Value<'m>, name: &str) -> Value<'m> {
                    if cfg!(debug_assertions) { $check(self.expect(v)); }

                    // SAFETY: the operand is usable here and has a valid type.
                    with_cstr(name, |p| unsafe { self.out($f(self.raw, v.as_raw(), p)) })
                }
            )*
        }
    };
}

macro_rules! cast {
    ($($(#[$doc:meta])* $name:ident = $f:ident, $op:ident;)*) => {
        impl<'m> Builder<'m> {
            $(
                $(#[$doc])*
                #[inline]
                #[track_caller]
                pub fn $name(&self, v: Value<'m>, ty: Type<'m>, name: &str) -> Value<'m> {
                    if cfg!(debug_assertions) { expect_cast(Opcode::$op, self.expect(v), ty); }

                    // SAFETY: the operand is usable here and the cast is valid.
                    with_cstr(name, |p| unsafe {
                        self.out($f(self.raw, v.as_raw(), ty.as_raw(), p))
                    })
                }
            )*
        }
    };
}

binary! { expect_int;
    /// Integer addition.
    add = LLVMBuildAdd;
    /// Integer addition without signed wrap.
    nsw_add = LLVMBuildNSWAdd;
    /// Integer addition without unsigned wrap.
    nuw_add = LLVMBuildNUWAdd;
    /// Integer subtraction.
    sub = LLVMBuildSub;
    /// Integer subtraction without signed wrap.
    nsw_sub = LLVMBuildNSWSub;
    /// Integer subtraction without unsigned wrap.
    nuw_sub = LLVMBuildNUWSub;
    /// Integer multiplication.
    mul = LLVMBuildMul;
    /// Integer multiplication without signed wrap.
    nsw_mul = LLVMBuildNSWMul;
    /// Integer multiplication without unsigned wrap.
    nuw_mul = LLVMBuildNUWMul;
    /// Unsigned division.
    udiv = LLVMBuildUDiv;
    /// Unsigned division without remainder.
    exact_udiv = LLVMBuildExactUDiv;
    /// Signed division.
    sdiv = LLVMBuildSDiv;
    /// Signed division without remainder.
    exact_sdiv = LLVMBuildExactSDiv;
    /// Unsigned remainder.
    urem = LLVMBuildURem;
    /// Signed remainder.
    srem = LLVMBuildSRem;
    /// Left shift.
    shl = LLVMBuildShl;
    /// Logical right shift.
    lshr = LLVMBuildLShr;
    /// Arithmetic right shift.
    ashr = LLVMBuildAShr;
    /// Bitwise and.
    and = LLVMBuildAnd;
    /// Bitwise or.
    or = LLVMBuildOr;
    /// Bitwise exclusive or.
    xor = LLVMBuildXor;
}

binary! { expect_float;
    /// Floating-point addition.
    fadd = LLVMBuildFAdd;
    /// Floating-point subtraction.
    fsub = LLVMBuildFSub;
    /// Floating-point multiplication.
    fmul = LLVMBuildFMul;
    /// Floating-point division.
    fdiv = LLVMBuildFDiv;
    /// Floating-point remainder.
    frem = LLVMBuildFRem;
}

unary! { expect_int;
    /// Integer negation.
    neg = LLVMBuildNeg;
    /// Integer negation without signed wrap.
    nsw_neg = LLVMBuildNSWNeg;
    /// Bitwise complement.
    not = LLVMBuildNot;
}

unary! { expect_float;
    /// Floating-point negation.
    fneg = LLVMBuildFNeg;
}

cast! {
    /// Integer truncation.
    trunc = LLVMBuildTrunc, Trunc;
    /// Zero extension.
    zext = LLVMBuildZExt, ZExt;
    /// Sign extension.
    sext = LLVMBuildSExt, SExt;
    /// Float to unsigned integer conversion.
    fp_to_ui = LLVMBuildFPToUI, FPToUI;
    /// Float to signed integer conversion.
    fp_to_si = LLVMBuildFPToSI, FPToSI;
    /// Unsigned integer to float conversion.
    ui_to_fp = LLVMBuildUIToFP, UIToFP;
    /// Signed integer to float conversion.
    si_to_fp = LLVMBuildSIToFP, SIToFP;
    /// Float truncation.
    fp_trunc = LLVMBuildFPTrunc, FPTrunc;
    /// Float extension.
    fp_ext = LLVMBuildFPExt, FPExt;
    /// Pointer to integer conversion.
    ptr_to_int = LLVMBuildPtrToInt, PtrToInt;
    /// Integer to pointer conversion.
    int_to_ptr = LLVMBuildIntToPtr, IntToPtr;
    /// Reinterpretation of the bits.
    bitcast = LLVMBuildBitCast, BitCast;
    /// Address space conversion.
    space_cast = LLVMBuildAddrSpaceCast, AddrSpaceCast;
}

/// GenericValue arithmetic and conversions.
impl<'m> Builder<'m> {
    /// A binary operation selected by its opcode.
    #[inline]
    #[track_caller]
    pub fn binary(&self, op: Opcode, a: Value<'m>, b: Value<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            use Opcode::*;

            let ty = self.expect_pair(a, b);

            match op {
                Add | Sub | Mul | UDiv | SDiv | URem | SRem | Shl | LShr | AShr | And | Or
                | Xor => expect_int(ty),
                FAdd | FSub | FMul | FDiv | FRem => expect_float(ty),
                _ => panic!("{op:?} is not a binary operation"),
            };
        }

        // SAFETY: the opcode is binary and the operands are valid for it.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildBinOp(
                self.raw,
                op.into(),
                a.as_raw(),
                b.as_raw(),
                p,
            ))
        })
    }

    /// A conversion selected by its opcode.
    #[inline]
    #[track_caller]
    pub fn cast(&self, op: Opcode, v: Value<'m>, ty: Type<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            expect_cast(op, self.expect(v), ty);
        }

        // SAFETY: the cast is valid.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildCast(
                self.raw,
                op.into(),
                v.as_raw(),
                ty.as_raw(),
                p,
            ))
        })
    }

    /// Converts between integer widths by truncating or extending.
    #[inline]
    #[track_caller]
    pub fn int_cast(&self, v: Value<'m>, ty: Type<'m>, signed: bool, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            expect_int(self.expect_resize(v, ty));
        }

        // SAFETY: both types are integers of one shape.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildIntCast2(
                self.raw,
                v.as_raw(),
                ty.as_raw(),
                signed as c_int,
                p,
            ))
        })
    }

    /// Converts between floating-point widths by truncating or extending.
    #[inline]
    #[track_caller]
    pub fn fp_cast(&self, v: Value<'m>, ty: Type<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            expect_float(self.expect_resize(v, ty));
        }

        // SAFETY: both types are floats of one shape.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildFPCast(self.raw, v.as_raw(), ty.as_raw(), p))
        })
    }

    #[track_caller]
    fn expect_resize(&self, v: Value<'m>, to: Type<'m>) -> Type<'m> {
        let from = self.expect(v);
        to.expect_ctx(self.raw_ctx());

        let shape = |ty: Type<'_>| ty.is_vector().then(|| (ty.kind(), ty.len()));
        let ok = shape(from) == shape(to)
            && ((from.scalar().is_int() && to.scalar().is_int())
                || (from.scalar().is_float() && to.scalar().is_float()));

        assert!(ok, "cannot resize `{from}` to `{to}`");

        from
    }

    /// Converts a pointer to another pointer or integer type.
    #[inline]
    #[track_caller]
    pub fn ptr_cast(&self, v: Value<'m>, ty: Type<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_ptr(v);
            ty.expect_ctx(self.raw_ctx());
            assert!(ty.is_ptr() || ty.is_int(), "cannot cast to `{ty}`");
        }

        // SAFETY: the types are valid.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildPointerCast(self.raw, v.as_raw(), ty.as_raw(), p))
        })
    }

    /// Integer or pointer comparison.
    #[inline]
    #[track_caller]
    pub fn icmp(&self, pred: IntPred, a: Value<'m>, b: Value<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            let ty = self.expect_pair(a, b);
            let elem = ty.scalar();
            assert!(elem.is_int() || elem.is_ptr(), "cannot compare `{ty}`");
        }

        // SAFETY: the operands are comparable.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildICmp(
                self.raw,
                pred.into(),
                a.as_raw(),
                b.as_raw(),
                p,
            ))
        })
    }

    /// Floating-point comparison.
    #[inline]
    #[track_caller]
    pub fn fcmp(&self, pred: FloatPred, a: Value<'m>, b: Value<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            expect_float(self.expect_pair(a, b));
        }

        // SAFETY: the operands are floats of one type.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildFCmp(
                self.raw,
                pred.into(),
                a.as_raw(),
                b.as_raw(),
                p,
            ))
        })
    }

    /// Selects between two values by an `i1` or a vector of `i1`.
    #[inline]
    #[track_caller]
    pub fn select(&self, cond: Value<'m>, a: Value<'m>, b: Value<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            let ty = self.expect(cond);
            let vals = self.expect_pair(a, b);
            expect_int(ty);

            let ok = ty.scalar().bits() == 1
                && (!ty.is_vector() || (vals.kind() == ty.kind() && vals.len() == ty.len()));
            assert!(ok, "`{ty}` cannot select `{vals}`");
        }

        // SAFETY: the condition matches the operands.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildSelect(
                self.raw,
                cond.as_raw(),
                a.as_raw(),
                b.as_raw(),
                p,
            ))
        })
    }

    /// Stops the propagation of undefined and poison values.
    #[inline]
    #[track_caller]
    pub fn freeze(&self, v: Value<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect(v);
        }

        // SAFETY: the operand is usable here.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildFreeze(self.raw, v.as_raw(), p))
        })
    }

    /// Tests a pointer or integer for null.
    #[inline]
    #[track_caller]
    pub fn is_null(&self, v: Value<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            expect_null_test(self.expect(v));
        }

        // SAFETY: the operand is a pointer or integer that is usable here.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildIsNull(self.raw, v.as_raw(), p))
        })
    }

    /// Tests a pointer or integer for not being null.
    #[inline]
    #[track_caller]
    pub fn is_not_null(&self, v: Value<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            expect_null_test(self.expect(v));
        }

        // SAFETY: the operand is a pointer or integer that is usable here.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildIsNotNull(self.raw, v.as_raw(), p))
        })
    }

    /// The distance between two pointers, in elements of `ty`.
    #[inline]
    #[track_caller]
    pub fn ptr_diff(&self, ty: Type<'m>, a: Value<'m>, b: Value<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_sized(ty);
            self.expect_ptr(a);
            self.expect_ptr(b);
            expect_same(self.expect(b), self.expect(a));
        }

        // SAFETY: the operands are pointers and the element is sized.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildPtrDiff2(
                self.raw,
                ty.as_raw(),
                a.as_raw(),
                b.as_raw(),
                p,
            ))
        })
    }
}

#[track_caller]
fn expect_null_test(ty: Type<'_>) {
    let scalar = ty.scalar();
    assert!(
        scalar.is_int() || scalar.is_ptr(),
        "cannot test `{ty}` for null"
    );
}
