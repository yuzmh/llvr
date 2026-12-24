//! Instruction construction.

use std::ffi::{c_int, c_uint};
use std::fmt;
use std::marker::PhantomData;

use llvm_sys::core::*;
use llvm_sys::prelude::*;

use crate::block::Block;
use crate::bundle::Bundle;
use crate::err::with_cstr;
use crate::func::Func;
use crate::inst::Inst;
use crate::kind::{FloatPred, GepFlags, IntPred, Op, Ordering, RmwOp, TypeKind};
use crate::module::Module;
use crate::ty::Type;
use crate::val::Value;

/// Appends instructions to blocks of one module.
///
/// Every method checks what release builds of LLVM do not: the operand types,
/// and that each operand belongs to the current function or module. Violations
/// panic. Semantic rules that only affect the validity of the IR, such as
/// dominance, are left to [`Module::verify`].
///
/// Constant operands fold, so a result is a [`Value`] and not always an
/// instruction. Use [`Value::as_inst`] to set flags or metadata.
pub struct Builder<'m> {
    raw: LLVMBuilderRef,
    func: LLVMValueRef,
    module: LLVMModuleRef,
    life: PhantomData<Value<'m>>,
}

impl<'m> Builder<'m> {
    /// Creates an unpositioned builder.
    pub fn new(module: &'m Module<'_>) -> Self {
        // SAFETY: the module and its context are valid; the result is owned.
        let raw = unsafe { LLVMCreateBuilderInContext(module.raw_ctx()) };

        Self {
            raw,
            func: std::ptr::null_mut(),
            module: module.as_raw(),
            life: PhantomData,
        }
    }

    /// Returns the raw builder.
    pub fn as_raw(&self) -> LLVMBuilderRef {
        self.raw
    }

    /// Returns the raw context.
    pub fn raw_ctx(&self) -> LLVMContextRef {
        // SAFETY: the builder is valid.
        unsafe { LLVMGetBuilderContext(self.raw) }
    }

    #[track_caller]
    fn enter(&mut self, block: Block<'m>) {
        let func = block.func().expect("the block belongs to no function");
        assert!(
            func.raw_module() == self.module,
            "the block belongs to another module"
        );

        self.func = func.as_raw();
    }

    /// Appends the next instructions to a block.
    #[track_caller]
    pub fn position_at_end(&mut self, block: Block<'m>) {
        self.enter(block);

        // SAFETY: the block belongs to the module.
        unsafe { LLVMPositionBuilderAtEnd(self.raw, block.as_raw()) }
    }

    /// Inserts the next instructions before `inst`, after its debug records.
    #[track_caller]
    pub fn position_before(&mut self, inst: Inst<'m>) {
        self.enter(inst.block().expect("the instruction is detached"));

        // SAFETY: the instruction is attached and belongs to the module.
        unsafe { LLVMPositionBuilderBefore(self.raw, inst.as_raw()) }
    }

    /// Inserts the next instructions before `inst` and its debug records.
    #[track_caller]
    pub fn position_before_records(&mut self, inst: Inst<'m>) {
        self.enter(inst.block().expect("the instruction is detached"));

        // SAFETY: the instruction is attached and belongs to the module.
        unsafe { LLVMPositionBuilderBeforeInstrAndDbgRecords(self.raw, inst.as_raw()) }
    }

    /// Forgets the insertion point.
    pub fn clear(&mut self) {
        self.func = std::ptr::null_mut();

        // SAFETY: the builder is valid.
        unsafe { LLVMClearInsertionPosition(self.raw) }
    }

    /// Returns the block that receives instructions.
    pub fn block(&self) -> Option<Block<'m>> {
        // SAFETY: the result is null if there is no insertion point.
        unsafe {
            let raw = LLVMGetInsertBlock(self.raw);
            (!raw.is_null()).then(|| Block::from_raw(raw))
        }
    }

    /// Returns the function that receives instructions.
    pub fn func(&self) -> Option<Func<'m>> {
        // SAFETY: the function is null or valid.
        unsafe { Func::wrap(self.func) }
    }

    /// Inserts a detached instruction.
    #[track_caller]
    pub fn insert(&self, inst: Inst<'m>, name: &str) {
        assert!(inst.block().is_none(), "the instruction is attached");
        self.expect_position();

        for v in inst.operands() {
            assert!(
                v.as_block().is_some() || v.usable_in(self.func, self.module),
                "`{v}` belongs to another function"
            );
        }

        // SAFETY: the instruction is detached and its operands are usable here.
        with_cstr(name, |p| unsafe {
            LLVMInsertIntoBuilderWithName(self.raw, inst.as_raw(), p)
        })
    }

    #[track_caller]
    fn expect_position(&self) {
        assert!(!self.func.is_null(), "the builder has no insertion point");
    }

    #[track_caller]
    fn expect(&self, v: Value<'m>) {
        self.expect_position();
        assert!(
            v.usable_in(self.func, self.module),
            "`{v}` belongs to another function or module"
        );
    }

    #[track_caller]
    fn expect_pair(&self, a: Value<'m>, b: Value<'m>) {
        self.expect(a);
        self.expect(b);
        expect_type(b, a.ty());
    }

    #[track_caller]
    fn expect_ptr(&self, v: Value<'m>) {
        self.expect(v);
        assert!(v.ty().is_ptr(), "`{v}` is not a pointer");
    }

    #[track_caller]
    fn expect_sized(&self, ty: Type<'m>) {
        self.expect_position();
        ty.expect_ctx(self.raw_ctx());
        assert!(ty.is_sized(), "`{ty}` has no size");
    }

    #[track_caller]
    fn expect_block(&self, block: Block<'m>) {
        self.expect_position();
        assert!(
            block.func().is_some_and(|f| f.as_raw() == self.func),
            "the block belongs to another function"
        );
    }

    #[track_caller]
    fn expect_args(&self, ty: Type<'m>, args: &[Value<'m>]) {
        assert!(
            ty.kind() == TypeKind::Function,
            "`{ty}` is not a function type"
        );

        // Signatures rarely exceed this many parameters, so checking a call
        // does not allocate.
        let count = ty.param_count() as usize;
        let mut inline = [std::ptr::null_mut(); 16];
        let mut heap = Vec::new();
        let params = if count <= inline.len() {
            &mut inline[..count]
        } else {
            heap.resize(count, std::ptr::null_mut());
            &mut heap[..]
        };

        // SAFETY: the buffer has the length LLVM writes.
        unsafe { LLVMGetParamTypes(ty.as_raw(), params.as_mut_ptr()) };

        assert!(
            args.len() == count || (ty.is_variadic() && args.len() > count),
            "expected {count} arguments, got {}",
            args.len()
        );

        for v in args {
            self.expect(*v);
        }

        for (v, want) in args.iter().zip(params) {
            // SAFETY: parameter types are valid.
            expect_type(*v, unsafe { Type::from_raw(*want) });
        }
    }

    fn out(&self, raw: LLVMValueRef) -> Value<'m> {
        // SAFETY: LLVM returns a value of this function, or a constant.
        unsafe { Value::from_raw(raw) }
    }

    fn inst(&self, raw: LLVMValueRef) -> Inst<'m> {
        // SAFETY: only called for builders that always create an instruction.
        unsafe { Inst::from_raw(raw) }
    }
}

#[track_caller]
fn expect_type(v: Value<'_>, ty: Type<'_>) {
    assert!(
        v.ty().as_raw() == ty.as_raw(),
        "expected `{ty}`, got `{}`",
        v.ty()
    );
}

#[track_caller]
fn expect_int(v: Value<'_>) {
    let ty = v.ty();
    assert!(ty.scalar().is_int(), "expected an integer, got `{ty}`");
}

#[track_caller]
fn expect_float(v: Value<'_>) {
    let ty = v.ty();
    assert!(ty.scalar().is_float(), "expected a float, got `{ty}`");
}

/// Asserts that a cast between two types is valid.
#[track_caller]
pub fn expect_cast(op: Op, from: Type<'_>, to: Type<'_>) {
    let (a, b) = (from.scalar(), to.scalar());
    let bits = |ty: Type<'_>| match ty.kind() {
        TypeKind::Half | TypeKind::BFloat => 16,
        TypeKind::Float => 32,
        TypeKind::Double => 64,
        TypeKind::X86Fp80 => 80,
        TypeKind::Fp128 | TypeKind::PpcFp128 => 128,
        TypeKind::Integer | TypeKind::Byte => ty.bits(),
        _ => 0,
    };

    let lanes = |ty: Type<'_>| ty.is_vector().then(|| (ty.kind(), ty.len()));
    let same = from.raw_ctx() == to.raw_ctx() && lanes(from) == lanes(to);

    let ok = match op {
        Op::Trunc => same && a.is_int() && b.is_int() && a.bits() > b.bits(),
        Op::ZExt | Op::SExt => same && a.is_int() && b.is_int() && a.bits() < b.bits(),
        Op::FPTrunc => same && a.is_float() && b.is_float() && bits(a) > bits(b),
        Op::FPExt => same && a.is_float() && b.is_float() && bits(a) < bits(b),
        Op::FPToUI | Op::FPToSI => same && a.is_float() && b.is_int(),
        Op::UIToFP | Op::SIToFP => same && a.is_int() && b.is_float(),
        Op::PtrToInt | Op::PtrToAddr => same && a.is_ptr() && b.is_int(),
        Op::IntToPtr => same && a.is_int() && b.is_ptr(),
        Op::AddrSpaceCast => same && a.is_ptr() && b.is_ptr() && a.space() != b.space(),
        Op::BitCast if a.is_ptr() || b.is_ptr() => same && a == b,
        Op::BitCast => {
            let size = |ty: Type<'_>, elem: Type<'_>| {
                u64::from(bits(elem)) * lanes(ty).map_or(1, |(_, n)| n)
            };
            let scales = |ty: Type<'_>| ty.kind() == TypeKind::ScalableVector;

            from.raw_ctx() == to.raw_ctx()
                && scales(from) == scales(to)
                && size(from, a) > 0
                && size(from, a) == size(to, b)
        }
        _ => false,
    };

    assert!(ok, "invalid {op:?} from `{from}` to `{to}`");
}

/// Asserts that the operands of a shuffle are valid.
#[track_caller]
pub fn expect_shuffle(a: Value<'_>, b: Value<'_>, mask: Value<'_>) {
    let elem = mask.ty().scalar();
    let ok = a.ty().is_vector()
        && a.ty() == b.ty()
        && mask.is_const()
        && mask.ty().is_vector()
        && mask.ty().kind() == a.ty().kind()
        && elem.is_int()
        && elem.bits() == 32;

    assert!(ok, "invalid shuffle operands");
}

macro_rules! binary {
    ($check:ident; $($(#[$doc:meta])* $name:ident = $f:ident;)*) => {
        impl<'m> Builder<'m> {
            $(
                $(#[$doc])*
                #[track_caller]
                pub fn $name(&self, a: Value<'m>, b: Value<'m>, name: &str) -> Value<'m> {
                    self.expect_pair(a, b);
                    $check(a);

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
                #[track_caller]
                pub fn $name(&self, v: Value<'m>, name: &str) -> Value<'m> {
                    self.expect(v);
                    $check(v);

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
                #[track_caller]
                pub fn $name(&self, v: Value<'m>, ty: Type<'m>, name: &str) -> Value<'m> {
                    self.expect(v);
                    expect_cast(Op::$op, v.ty(), ty);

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
    fptrunc = LLVMBuildFPTrunc, FPTrunc;
    /// Float extension.
    fpext = LLVMBuildFPExt, FPExt;
    /// Pointer to integer conversion.
    ptr_to_int = LLVMBuildPtrToInt, PtrToInt;
    /// Integer to pointer conversion.
    int_to_ptr = LLVMBuildIntToPtr, IntToPtr;
    /// Reinterpretation of the bits.
    bitcast = LLVMBuildBitCast, BitCast;
    /// Address space conversion.
    space_cast = LLVMBuildAddrSpaceCast, AddrSpaceCast;
}

/// Generic arithmetic and conversions.
impl<'m> Builder<'m> {
    /// A binary operation selected by its opcode.
    #[track_caller]
    pub fn binary(&self, op: Op, a: Value<'m>, b: Value<'m>, name: &str) -> Value<'m> {
        use Op::*;

        self.expect_pair(a, b);

        match op {
            Add | Sub | Mul | UDiv | SDiv | URem | SRem | Shl | LShr | AShr | And | Or | Xor => {
                expect_int(a)
            }
            FAdd | FSub | FMul | FDiv | FRem => expect_float(a),
            _ => panic!("{op:?} is not a binary operation"),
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
    #[track_caller]
    pub fn cast(&self, op: Op, v: Value<'m>, ty: Type<'m>, name: &str) -> Value<'m> {
        self.expect(v);
        expect_cast(op, v.ty(), ty);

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
    #[track_caller]
    pub fn int_cast(&self, v: Value<'m>, ty: Type<'m>, signed: bool, name: &str) -> Value<'m> {
        self.expect_resize(v, ty);
        expect_int(v);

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
    #[track_caller]
    pub fn fp_cast(&self, v: Value<'m>, ty: Type<'m>, name: &str) -> Value<'m> {
        self.expect_resize(v, ty);
        expect_float(v);

        // SAFETY: both types are floats of one shape.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildFPCast(self.raw, v.as_raw(), ty.as_raw(), p))
        })
    }

    #[track_caller]
    fn expect_resize(&self, v: Value<'m>, ty: Type<'m>) {
        self.expect(v);
        ty.expect_ctx(self.raw_ctx());

        let (from, to) = (v.ty(), ty);
        let shape = |ty: Type<'_>| ty.is_vector().then(|| (ty.kind(), ty.len()));
        let ok = shape(from) == shape(to)
            && ((from.scalar().is_int() && to.scalar().is_int())
                || (from.scalar().is_float() && to.scalar().is_float()));

        assert!(ok, "cannot resize `{from}` to `{to}`");
    }

    /// Converts a pointer to another pointer or integer type.
    #[track_caller]
    pub fn ptr_cast(&self, v: Value<'m>, ty: Type<'m>, name: &str) -> Value<'m> {
        self.expect_ptr(v);
        ty.expect_ctx(self.raw_ctx());
        assert!(ty.is_ptr() || ty.is_int(), "cannot cast to `{ty}`");

        // SAFETY: the types are valid.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildPointerCast(self.raw, v.as_raw(), ty.as_raw(), p))
        })
    }

    /// Integer or pointer comparison.
    #[track_caller]
    pub fn icmp(&self, pred: IntPred, a: Value<'m>, b: Value<'m>, name: &str) -> Value<'m> {
        self.expect_pair(a, b);
        let ty = a.ty().scalar();
        assert!(ty.is_int() || ty.is_ptr(), "cannot compare `{}`", a.ty());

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
    #[track_caller]
    pub fn fcmp(&self, pred: FloatPred, a: Value<'m>, b: Value<'m>, name: &str) -> Value<'m> {
        self.expect_pair(a, b);
        expect_float(a);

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
    #[track_caller]
    pub fn select(&self, cond: Value<'m>, a: Value<'m>, b: Value<'m>, name: &str) -> Value<'m> {
        self.expect(cond);
        self.expect_pair(a, b);
        expect_int(cond);

        let ty = cond.ty();
        let ok = ty.scalar().bits() == 1
            && (!ty.is_vector() || (a.ty().kind() == ty.kind() && a.ty().len() == ty.len()));
        assert!(ok, "`{ty}` cannot select `{}`", a.ty());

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
    #[track_caller]
    pub fn freeze(&self, v: Value<'m>, name: &str) -> Value<'m> {
        self.expect(v);

        // SAFETY: the operand is usable here.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildFreeze(self.raw, v.as_raw(), p))
        })
    }

    /// Tests a pointer or integer for null.
    #[track_caller]
    pub fn is_null(&self, v: Value<'m>, name: &str) -> Value<'m> {
        self.icmp(IntPred::Eq, v, v.ty().null(), name)
    }

    /// Tests a pointer or integer for not being null.
    #[track_caller]
    pub fn is_not_null(&self, v: Value<'m>, name: &str) -> Value<'m> {
        self.icmp(IntPred::Ne, v, v.ty().null(), name)
    }

    /// The distance between two pointers, in elements of `ty`.
    #[track_caller]
    pub fn ptr_diff(&self, ty: Type<'m>, a: Value<'m>, b: Value<'m>, name: &str) -> Value<'m> {
        self.expect_sized(ty);
        self.expect_ptr(a);
        self.expect_ptr(b);
        expect_type(b, a.ty());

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

/// Memory.
impl<'m> Builder<'m> {
    /// Allocates a value of `ty` on the stack.
    #[track_caller]
    pub fn alloca(&self, ty: Type<'m>, name: &str) -> Value<'m> {
        self.expect_sized(ty);

        // SAFETY: the type is sized.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildAlloca(self.raw, ty.as_raw(), p))
        })
    }

    /// Allocates `len` values of `ty` on the stack.
    #[track_caller]
    pub fn array_alloca(&self, ty: Type<'m>, len: Value<'m>, name: &str) -> Value<'m> {
        self.expect_sized(ty);
        self.expect(len);
        assert!(len.ty().is_int(), "the length must be an integer");

        // SAFETY: the operands are valid.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildArrayAlloca(self.raw, ty.as_raw(), len.as_raw(), p))
        })
    }

    /// Calls `malloc` for a value of `ty`, declaring it if needed.
    #[track_caller]
    pub fn malloc(&self, ty: Type<'m>, name: &str) -> Value<'m> {
        self.expect_sized(ty);

        // SAFETY: the type is sized.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildMalloc(self.raw, ty.as_raw(), p))
        })
    }

    /// Calls `malloc` for `len` values of `ty`, declaring it if needed.
    #[track_caller]
    pub fn array_malloc(&self, ty: Type<'m>, len: Value<'m>, name: &str) -> Value<'m> {
        self.expect_sized(ty);
        self.expect(len);
        assert!(len.ty().is_int(), "the length must be an integer");

        // SAFETY: the operands are valid.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildArrayMalloc(self.raw, ty.as_raw(), len.as_raw(), p))
        })
    }

    /// Calls `free`, declaring it if needed.
    #[track_caller]
    pub fn free(&self, ptr: Value<'m>) -> Inst<'m> {
        self.expect_ptr(ptr);

        // SAFETY: the operand is a pointer.
        unsafe { self.inst(LLVMBuildFree(self.raw, ptr.as_raw())) }
    }

    /// Loads a value of `ty`.
    #[track_caller]
    pub fn load(&self, ty: Type<'m>, ptr: Value<'m>, name: &str) -> Value<'m> {
        self.expect_sized(ty);
        self.expect_ptr(ptr);

        // SAFETY: the type is sized and the operand is a pointer.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildLoad2(self.raw, ty.as_raw(), ptr.as_raw(), p))
        })
    }

    /// Stores a value.
    #[track_caller]
    pub fn store(&self, v: Value<'m>, ptr: Value<'m>) -> Inst<'m> {
        self.expect(v);
        self.expect_ptr(ptr);
        assert!(v.ty().is_sized(), "`{v}` cannot be stored");

        // SAFETY: the value is sized and the operand is a pointer.
        unsafe { self.inst(LLVMBuildStore(self.raw, v.as_raw(), ptr.as_raw())) }
    }

    /// Computes an address from elements of `ty`.
    ///
    /// Indices past the first select members, so they are checked against `ty`.
    #[track_caller]
    pub fn gep(
        &self,
        ty: Type<'m>,
        ptr: Value<'m>,
        idx: &[Value<'m>],
        flags: GepFlags,
        name: &str,
    ) -> Value<'m> {
        self.expect_sized(ty);
        self.expect(ptr);
        assert!(ptr.ty().scalar().is_ptr(), "`{ptr}` is not a pointer");

        for v in idx {
            self.expect(*v);
            expect_int(*v);
        }

        expect_path(ty, idx.get(1..).unwrap_or(&[]));

        // SAFETY: the indices are valid for the type.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildGEPWithNoWrapFlags(
                self.raw,
                ty.as_raw(),
                ptr.as_raw(),
                Value::raw_slice(idx),
                idx.len() as c_uint,
                p,
                flags.0,
            ))
        })
    }

    /// Computes an address within an allocated object.
    #[track_caller]
    pub fn inbounds_gep(
        &self,
        ty: Type<'m>,
        ptr: Value<'m>,
        idx: &[Value<'m>],
        name: &str,
    ) -> Value<'m> {
        self.gep(ty, ptr, idx, GepFlags::INBOUNDS, name)
    }

    /// Computes the address of a struct member.
    #[track_caller]
    pub fn struct_gep(&self, ty: Type<'m>, ptr: Value<'m>, idx: u32, name: &str) -> Value<'m> {
        self.expect_sized(ty);
        self.expect_ptr(ptr);
        assert!(ty.field(idx).is_some(), "`{ty}` has no member {idx}");

        // SAFETY: the member exists.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildStructGEP2(
                self.raw,
                ty.as_raw(),
                ptr.as_raw(),
                idx,
                p,
            ))
        })
    }

    /// Creates a private constant string and returns its address.
    #[track_caller]
    pub fn global_str(&self, text: &str, name: &str) -> Value<'m> {
        self.expect_position();

        // SAFETY: the builder is positioned, so it has a module.
        with_cstr(text, |t| {
            with_cstr(name, |p| unsafe {
                self.out(LLVMBuildGlobalString(self.raw, t, p))
            })
        })
    }

    #[track_caller]
    fn expect_copy(&self, dst: (Value<'m>, u32), src: (Value<'m>, u32), len: Value<'m>) {
        self.expect_ptr(dst.0);
        self.expect_ptr(src.0);
        self.expect(len);
        assert!(len.ty().is_int(), "the length must be an integer");
        assert!(
            dst.1.is_power_of_two() && src.1.is_power_of_two(),
            "invalid alignment"
        );
    }

    /// Copies `len` bytes between buffers that do not overlap.
    ///
    /// Each buffer is paired with its alignment.
    #[track_caller]
    pub fn memcpy(&self, dst: (Value<'m>, u32), src: (Value<'m>, u32), len: Value<'m>) -> Inst<'m> {
        self.expect_copy(dst, src, len);

        // SAFETY: the operands and alignments are valid.
        unsafe {
            self.inst(LLVMBuildMemCpy(
                self.raw,
                dst.0.as_raw(),
                dst.1,
                src.0.as_raw(),
                src.1,
                len.as_raw(),
            ))
        }
    }

    /// Copies `len` bytes between buffers that may overlap.
    ///
    /// Each buffer is paired with its alignment.
    #[track_caller]
    pub fn memmove(
        &self,
        dst: (Value<'m>, u32),
        src: (Value<'m>, u32),
        len: Value<'m>,
    ) -> Inst<'m> {
        self.expect_copy(dst, src, len);

        // SAFETY: the operands and alignments are valid.
        unsafe {
            self.inst(LLVMBuildMemMove(
                self.raw,
                dst.0.as_raw(),
                dst.1,
                src.0.as_raw(),
                src.1,
                len.as_raw(),
            ))
        }
    }

    /// Fills `len` bytes with an `i8` value.
    #[track_caller]
    pub fn memset(&self, dst: (Value<'m>, u32), v: Value<'m>, len: Value<'m>) -> Inst<'m> {
        self.expect_copy(dst, dst, len);
        self.expect(v);
        assert!(v.ty().is_int() && v.ty().bits() == 8, "expected an `i8`");

        // SAFETY: the operands and alignment are valid.
        unsafe {
            self.inst(LLVMBuildMemSet(
                self.raw,
                dst.0.as_raw(),
                v.as_raw(),
                len.as_raw(),
                dst.1,
            ))
        }
    }

    /// Orders memory accesses across a synchronization scope.
    #[track_caller]
    pub fn fence(&self, order: Ordering, scope: u32) -> Inst<'m> {
        use Ordering::*;

        self.expect_position();
        assert!(
            matches!(order, Acquire | Release | AcqRel | SeqCst),
            "invalid fence ordering {order:?}"
        );

        // SAFETY: the ordering is valid for a fence.
        unsafe {
            self.inst(LLVMBuildFenceSyncScope(
                self.raw,
                order.into(),
                scope,
                c"".as_ptr(),
            ))
        }
    }

    /// Atomically updates memory and returns the previous value.
    #[track_caller]
    pub fn atomic_rmw(
        &self,
        op: RmwOp,
        ptr: Value<'m>,
        v: Value<'m>,
        order: Ordering,
        scope: u32,
    ) -> Inst<'m> {
        use RmwOp::*;

        self.expect_ptr(ptr);
        self.expect(v);
        assert!(
            !matches!(order, Ordering::NotAtomic | Ordering::Unordered),
            "invalid read-modify-write ordering {order:?}"
        );

        match op {
            FAdd | FSub | FMax | FMin | FMaximum | FMinimum | FMaximumNum | FMinimumNum => {
                expect_float(v)
            }
            Xchg => assert!(
                v.ty().is_int() || v.ty().is_float() || v.ty().is_ptr(),
                "cannot exchange `{}`",
                v.ty()
            ),
            _ => expect_int(v),
        }

        // SAFETY: the operands are valid for the operation.
        unsafe {
            self.inst(LLVMBuildAtomicRMWSyncScope(
                self.raw,
                op.into(),
                ptr.as_raw(),
                v.as_raw(),
                order.into(),
                scope,
            ))
        }
    }

    /// Atomically replaces memory that equals `cmp`.
    ///
    /// The result is a pair of the previous value and an `i1` for success.
    #[track_caller]
    pub fn cmpxchg(
        &self,
        ptr: Value<'m>,
        cmp: Value<'m>,
        new: Value<'m>,
        order: (Ordering, Ordering),
        scope: u32,
    ) -> Inst<'m> {
        use Ordering::*;

        self.expect_ptr(ptr);
        self.expect_pair(cmp, new);
        assert!(
            cmp.ty().is_int() || cmp.ty().is_ptr(),
            "cannot compare and exchange `{}`",
            cmp.ty()
        );
        assert!(
            !matches!(order.0, NotAtomic | Unordered)
                && matches!(order.1, Monotonic | Acquire | SeqCst),
            "invalid compare-exchange orderings {order:?}"
        );

        // SAFETY: the operands and orderings are valid.
        unsafe {
            self.inst(LLVMBuildAtomicCmpXchgSyncScope(
                self.raw,
                ptr.as_raw(),
                cmp.as_raw(),
                new.as_raw(),
                order.0.into(),
                order.1.into(),
                scope,
            ))
        }
    }
}

/// Asserts that constant indices select existing members of a type.
#[track_caller]
fn expect_path(mut ty: Type<'_>, idx: &[Value<'_>]) {
    for v in idx {
        ty = match ty.kind() {
            TypeKind::Struct => v
                .as_u64()
                .and_then(|i| ty.field(u32::try_from(i).ok()?))
                .unwrap_or_else(|| panic!("`{v}` does not select a member of `{ty}`")),
            TypeKind::Array | TypeKind::Vector | TypeKind::ScalableVector => ty.elem(),
            _ => panic!("cannot index into `{ty}`"),
        };
    }
}

/// Vectors and aggregates.
impl<'m> Builder<'m> {
    #[track_caller]
    fn expect_lane(&self, vec: Value<'m>, idx: Value<'m>) {
        self.expect(vec);
        self.expect(idx);
        assert!(
            vec.ty().is_vector() && idx.ty().is_int(),
            "invalid vector element access"
        );
    }

    /// Extracts a vector element.
    #[track_caller]
    pub fn extract_elem(&self, vec: Value<'m>, idx: Value<'m>, name: &str) -> Value<'m> {
        self.expect_lane(vec, idx);

        // SAFETY: the operands are valid.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildExtractElement(
                self.raw,
                vec.as_raw(),
                idx.as_raw(),
                p,
            ))
        })
    }

    /// Replaces a vector element.
    #[track_caller]
    pub fn insert_elem(
        &self,
        vec: Value<'m>,
        v: Value<'m>,
        idx: Value<'m>,
        name: &str,
    ) -> Value<'m> {
        self.expect_lane(vec, idx);
        self.expect(v);
        expect_type(v, vec.ty().elem());

        // SAFETY: the operands are valid.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildInsertElement(
                self.raw,
                vec.as_raw(),
                v.as_raw(),
                idx.as_raw(),
                p,
            ))
        })
    }

    /// Shuffles two vectors by a constant `i32` vector mask.
    #[track_caller]
    pub fn shuffle(&self, a: Value<'m>, b: Value<'m>, mask: Value<'m>, name: &str) -> Value<'m> {
        self.expect_pair(a, b);
        self.expect(mask);
        expect_shuffle(a, b, mask);

        // SAFETY: the operands are valid.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildShuffleVector(
                self.raw,
                a.as_raw(),
                b.as_raw(),
                mask.as_raw(),
                p,
            ))
        })
    }

    /// Returns the type of an aggregate member.
    #[track_caller]
    fn member(&self, agg: Value<'m>, idx: u32) -> Type<'m> {
        self.expect(agg);
        let ty = agg.ty();

        match ty.kind() {
            TypeKind::Struct => ty.field(idx),
            TypeKind::Array => (u64::from(idx) < ty.len()).then(|| ty.elem()),
            _ => None,
        }
        .unwrap_or_else(|| panic!("`{ty}` has no member {idx}"))
    }

    /// Extracts an aggregate member.
    #[track_caller]
    pub fn extract(&self, agg: Value<'m>, idx: u32, name: &str) -> Value<'m> {
        self.member(agg, idx);

        // SAFETY: the member exists.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildExtractValue(self.raw, agg.as_raw(), idx, p))
        })
    }

    /// Replaces an aggregate member.
    #[track_caller]
    pub fn insert_value(&self, agg: Value<'m>, v: Value<'m>, idx: u32, name: &str) -> Value<'m> {
        let ty = self.member(agg, idx);
        self.expect(v);
        expect_type(v, ty);

        // SAFETY: the member exists and has the type of the value.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildInsertValue(
                self.raw,
                agg.as_raw(),
                v.as_raw(),
                idx,
                p,
            ))
        })
    }

    /// Reads the next variadic argument.
    #[track_caller]
    pub fn va_arg(&self, list: Value<'m>, ty: Type<'m>, name: &str) -> Value<'m> {
        self.expect_ptr(list);
        self.expect_sized(ty);

        // SAFETY: the operands are valid.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildVAArg(self.raw, list.as_raw(), ty.as_raw(), p))
        })
    }
}

/// Calls.
impl<'m> Builder<'m> {
    /// Calls a function by its own type.
    #[track_caller]
    pub fn call(&self, func: Func<'m>, args: &[Value<'m>], name: &str) -> Value<'m> {
        *self.call_ptr(func.value_type(), *func, args, &[], name)
    }

    /// Calls a pointer or inline assembly as a function of type `ty`.
    ///
    /// A void call must have an empty name.
    #[track_caller]
    pub fn call_ptr(
        &self,
        ty: Type<'m>,
        func: Value<'m>,
        args: &[Value<'m>],
        bundles: &[Bundle<'m>],
        name: &str,
    ) -> Inst<'m> {
        self.expect_callee(ty, func, args, bundles);

        // SAFETY: the callee, arguments and bundles are valid.
        with_cstr(void_name(ty, name), |p| unsafe {
            self.inst(LLVMBuildCallWithOperandBundles(
                self.raw,
                ty.as_raw(),
                func.as_raw(),
                Value::raw_slice(args),
                args.len() as c_uint,
                Bundle::raw_slice(bundles),
                bundles.len() as c_uint,
                p,
            ))
        })
    }

    #[track_caller]
    fn expect_callee(
        &self,
        ty: Type<'m>,
        func: Value<'m>,
        args: &[Value<'m>],
        bundles: &[Bundle<'m>],
    ) {
        self.expect_ptr(func);
        self.expect_args(ty, args);

        for v in bundles.iter().flat_map(Bundle::args) {
            self.expect(v);
        }
    }

    /// Calls a function that may unwind.
    #[track_caller]
    pub fn invoke(
        &self,
        ty: Type<'m>,
        func: Value<'m>,
        args: &[Value<'m>],
        bundles: &[Bundle<'m>],
        dests: (Block<'m>, Block<'m>),
        name: &str,
    ) -> Inst<'m> {
        self.expect_callee(ty, func, args, bundles);
        self.expect_block(dests.0);
        self.expect_block(dests.1);

        // SAFETY: the callee, arguments, bundles and blocks are valid.
        with_cstr(void_name(ty, name), |p| unsafe {
            self.inst(LLVMBuildInvokeWithOperandBundles(
                self.raw,
                ty.as_raw(),
                func.as_raw(),
                Value::raw_slice(args),
                args.len() as c_uint,
                dests.0.as_raw(),
                dests.1.as_raw(),
                Bundle::raw_slice(bundles),
                bundles.len() as c_uint,
                p,
            ))
        })
    }

    /// Calls inline assembly that may branch to one of several blocks.
    #[track_caller]
    pub fn callbr(
        &self,
        ty: Type<'m>,
        func: Value<'m>,
        args: &[Value<'m>],
        bundles: &[Bundle<'m>],
        dests: (Block<'m>, &[Block<'m>]),
        name: &str,
    ) -> Inst<'m> {
        self.expect_callee(ty, func, args, bundles);
        self.expect_block(dests.0);

        for block in dests.1 {
            self.expect_block(*block);
        }

        // SAFETY: the callee, arguments, bundles and blocks are valid.
        with_cstr(void_name(ty, name), |p| unsafe {
            self.inst(LLVMBuildCallBr(
                self.raw,
                ty.as_raw(),
                func.as_raw(),
                dests.0.as_raw(),
                dests.1.as_ptr().cast_mut().cast(),
                dests.1.len() as c_uint,
                Value::raw_slice(args),
                args.len() as c_uint,
                Bundle::raw_slice(bundles),
                bundles.len() as c_uint,
                p,
            ))
        })
    }
}

/// LLVM asserts that void results have no name.
fn void_name<'a>(ty: Type<'_>, name: &'a str) -> &'a str {
    if ty.ret().kind() == TypeKind::Void {
        ""
    } else {
        name
    }
}

/// Control flow.
impl<'m> Builder<'m> {
    #[track_caller]
    fn ret_type(&self) -> Type<'m> {
        self.expect_position();

        // SAFETY: the builder is positioned in a function.
        unsafe { Func::from_raw(self.func).value_type().ret() }
    }

    /// Returns a value.
    #[track_caller]
    pub fn ret(&self, v: Value<'m>) -> Inst<'m> {
        self.expect(v);
        expect_type(v, self.ret_type());

        // SAFETY: the value has the return type.
        unsafe { self.inst(LLVMBuildRet(self.raw, v.as_raw())) }
    }

    /// Returns nothing.
    #[track_caller]
    pub fn ret_void(&self) -> Inst<'m> {
        let ty = self.ret_type();
        assert!(ty.kind() == TypeKind::Void, "the function returns `{ty}`");

        // SAFETY: the function returns nothing.
        unsafe { self.inst(LLVMBuildRetVoid(self.raw)) }
    }

    /// Returns several values as an aggregate.
    #[track_caller]
    pub fn ret_aggregate(&self, vals: &[Value<'m>]) -> Inst<'m> {
        let ty = self.ret_type();
        let ok = matches!(ty.kind(), TypeKind::Struct | TypeKind::Array)
            && ty.len() == vals.len() as u64;
        assert!(ok, "`{ty}` does not hold {} values", vals.len());

        for (i, v) in vals.iter().enumerate() {
            self.expect(*v);
            let want = ty.field_at(i as u32);
            expect_type(*v, want);
        }

        // SAFETY: the values match the aggregate.
        unsafe {
            self.inst(LLVMBuildAggregateRet(
                self.raw,
                Value::raw_slice(vals),
                vals.len() as c_uint,
            ))
        }
    }

    /// Branches unconditionally.
    #[track_caller]
    pub fn br(&self, dest: Block<'m>) -> Inst<'m> {
        self.expect_block(dest);

        // SAFETY: the block belongs to the function.
        unsafe { self.inst(LLVMBuildBr(self.raw, dest.as_raw())) }
    }

    /// Branches on an `i1`.
    #[track_caller]
    pub fn cond_br(&self, cond: Value<'m>, then: Block<'m>, other: Block<'m>) -> Inst<'m> {
        self.expect(cond);
        self.expect_block(then);
        self.expect_block(other);
        assert!(
            cond.ty().is_int() && cond.ty().bits() == 1,
            "expected an `i1`, got `{}`",
            cond.ty()
        );

        // SAFETY: the condition and blocks are valid.
        unsafe {
            self.inst(LLVMBuildCondBr(
                self.raw,
                cond.as_raw(),
                then.as_raw(),
                other.as_raw(),
            ))
        }
    }

    /// Branches on an integer. Cases are added with [`Inst::add_case`].
    #[track_caller]
    pub fn switch(&self, v: Value<'m>, default: Block<'m>, cases: u32) -> Inst<'m> {
        self.expect(v);
        self.expect_block(default);
        assert!(v.ty().is_int(), "expected an integer, got `{}`", v.ty());

        // SAFETY: the operands are valid.
        unsafe {
            self.inst(LLVMBuildSwitch(
                self.raw,
                v.as_raw(),
                default.as_raw(),
                cases,
            ))
        }
    }

    /// Branches to a block address. Destinations are added with
    /// [`Inst::add_dest`].
    #[track_caller]
    pub fn indirect_br(&self, addr: Value<'m>, dests: u32) -> Inst<'m> {
        self.expect_ptr(addr);

        // SAFETY: the operand is a pointer.
        unsafe { self.inst(LLVMBuildIndirectBr(self.raw, addr.as_raw(), dests)) }
    }

    /// Marks a point that is never reached.
    #[track_caller]
    pub fn unreachable(&self) -> Inst<'m> {
        self.expect_position();

        // SAFETY: the builder is positioned.
        unsafe { self.inst(LLVMBuildUnreachable(self.raw)) }
    }

    /// Creates a phi. Edges are added with [`Inst::add_incoming`].
    #[track_caller]
    pub fn phi(&self, ty: Type<'m>, name: &str) -> Inst<'m> {
        self.expect_position();
        ty.expect_elem(self.raw_ctx());

        // SAFETY: the type is first class.
        with_cstr(name, |p| unsafe {
            self.inst(LLVMBuildPhi(self.raw, ty.as_raw(), p))
        })
    }
}

/// Exception handling.
impl<'m> Builder<'m> {
    /// Receives an exception. Clauses are added with [`Inst::add_clause`].
    #[track_caller]
    pub fn landing_pad(
        &self,
        ty: Type<'m>,
        personality: Option<Func<'m>>,
        clauses: u32,
        name: &str,
    ) -> Inst<'m> {
        self.expect_sized(ty);

        if let Some(func) = personality {
            self.expect(*func);
        }

        let func = personality.map_or(std::ptr::null_mut(), |f| f.as_raw());

        // SAFETY: the operands are valid; the personality may be null.
        with_cstr(name, |p| unsafe {
            self.inst(LLVMBuildLandingPad(self.raw, ty.as_raw(), func, clauses, p))
        })
    }

    /// Continues unwinding an exception.
    #[track_caller]
    pub fn resume(&self, v: Value<'m>) -> Inst<'m> {
        self.expect(v);

        // SAFETY: the operand is usable here.
        unsafe { self.inst(LLVMBuildResume(self.raw, v.as_raw())) }
    }

    #[track_caller]
    fn pad_parent(&self, parent: Option<Inst<'m>>) -> LLVMValueRef {
        self.expect_position();

        let Some(pad) = parent else {
            return std::ptr::null_mut();
        };

        self.expect(*pad);
        assert!(
            matches!(pad.op(), Op::CatchPad | Op::CleanupPad | Op::CatchSwitch),
            "`{pad}` is not a pad"
        );

        pad.as_raw()
    }

    /// Dispatches an exception to handlers, which are added with
    /// [`Inst::add_handler`].
    #[track_caller]
    pub fn catch_switch(
        &self,
        parent: Option<Inst<'m>>,
        unwind: Option<Block<'m>>,
        handlers: u32,
        name: &str,
    ) -> Inst<'m> {
        let parent = self.pad_parent(parent);

        if let Some(block) = unwind {
            self.expect_block(block);
        }

        let unwind = unwind.map_or(std::ptr::null_mut(), Block::as_raw);

        // SAFETY: the operands are valid; LLVM accepts null for both.
        with_cstr(name, |p| unsafe {
            self.inst(LLVMBuildCatchSwitch(self.raw, parent, unwind, handlers, p))
        })
    }

    /// Begins a catch handler of a catch switch.
    #[track_caller]
    pub fn catch_pad(&self, switch: Inst<'m>, args: &[Value<'m>], name: &str) -> Inst<'m> {
        let parent = self.pad_parent(Some(switch));
        assert!(switch.op() == Op::CatchSwitch, "expected a catch switch");
        args.iter().for_each(|v| self.expect(*v));

        // SAFETY: the operands are valid.
        with_cstr(name, |p| unsafe {
            self.inst(LLVMBuildCatchPad(
                self.raw,
                parent,
                Value::raw_slice(args),
                args.len() as c_uint,
                p,
            ))
        })
    }

    /// Begins a cleanup.
    #[track_caller]
    pub fn cleanup_pad(
        &self,
        parent: Option<Inst<'m>>,
        args: &[Value<'m>],
        name: &str,
    ) -> Inst<'m> {
        let parent = self.pad_parent(parent);
        args.iter().for_each(|v| self.expect(*v));

        // SAFETY: the operands are valid; LLVM accepts a null parent.
        with_cstr(name, |p| unsafe {
            self.inst(LLVMBuildCleanupPad(
                self.raw,
                parent,
                Value::raw_slice(args),
                args.len() as c_uint,
                p,
            ))
        })
    }

    /// Leaves a catch handler.
    #[track_caller]
    pub fn catch_ret(&self, pad: Inst<'m>, dest: Block<'m>) -> Inst<'m> {
        self.expect(*pad);
        self.expect_block(dest);
        assert!(pad.op() == Op::CatchPad, "expected a catch pad");

        // SAFETY: the operands are valid.
        unsafe { self.inst(LLVMBuildCatchRet(self.raw, pad.as_raw(), dest.as_raw())) }
    }

    /// Leaves a cleanup, unwinding to the caller without a destination.
    #[track_caller]
    pub fn cleanup_ret(&self, pad: Inst<'m>, dest: Option<Block<'m>>) -> Inst<'m> {
        self.expect(*pad);
        assert!(pad.op() == Op::CleanupPad, "expected a cleanup pad");

        if let Some(block) = dest {
            self.expect_block(block);
        }

        let dest = dest.map_or(std::ptr::null_mut(), Block::as_raw);

        // SAFETY: the operands are valid; LLVM accepts a null destination.
        unsafe { self.inst(LLVMBuildCleanupRet(self.raw, pad.as_raw(), dest)) }
    }
}

impl Drop for Builder<'_> {
    fn drop(&mut self) {
        // SAFETY: the builder is owned.
        unsafe { LLVMDisposeBuilder(self.raw) }
    }
}

impl fmt::Debug for Builder<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Builder({:?})", self.block())
    }
}
