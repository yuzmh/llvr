//! Instruction construction.

use std::{fmt, marker::PhantomData};

use llvm_sys::{core::*, prelude::*};

use crate::{
    block::Block,
    error::with_cstr,
    func::Function,
    inst::Instruction,
    kind::{Opcode, TypeKind},
    meta::{Metadata, MetadataKind},
    module::Module,
    ty::Type,
    val::Value,
};

mod arith;
mod flow;
mod mem;

/// Appends instructions to blocks.
///
/// # Cost
///
/// A builder is the pointer that LLVM returned, and in a release build each
/// method is only the call of LLVM. Two of them do more:
///
/// - a name that is not empty is copied to the stack, since LLVM-C wants a NUL
///   after it, or to the heap from 64 bytes,
/// - [`Builder::call`] asks LLVM for the type of the function, which
///   [`Builder::call_ptr`] takes from its caller.
///
/// # Checks
///
/// Debug builds check what LLVM does not, and panic with the operand that is
/// wrong:
///
/// - the builder has an insertion point,
/// - operands have the types that the instruction takes,
/// - operands belong to the current function or module.
///
/// Checks in a release build need one setting in `Cargo.toml`:
///
/// ```toml
/// [profile.release.package.llvr-core]
/// debug-assertions = true
/// ```
///
/// Rules that only affect the validity of the IR, such as dominance, are left to
/// the verifier of `llvr::ana`.
///
/// # Results
///
/// Constant operands fold, so a result is a [`Value`] and not always an
/// instruction. Use [`Value::as_inst`] to set flags or metadata.
///
/// ```
/// use llvr_core::{Builder, Context, Module};
///
/// let ctx = Context::new();
/// let module = Module::new(&ctx, "m");
/// let i32 = ctx.i32();
/// let f = module.add_func("square", i32.func(&[i32], false));
///
/// let mut b = Builder::new(&module);
/// b.at_end(f.append_block("entry"));
/// let x = f.param(0)?;
/// b.ret(b.mul(x, x, "y"));
///
/// assert!(f.to_string().contains("%y = mul i32 %0, %0"));
/// # Ok::<_, llvr_core::Error>(())
/// ```
pub struct Builder<'m> {
    raw: LLVMBuilderRef,
    life: PhantomData<Value<'m>>,
}

impl<'m> Builder<'m> {
    /// Creates an unpositioned builder.
    ///
    /// # Contract
    ///
    /// Everything that the builder receives must meet the conditions of
    /// [`Builder`], which only debug builds check. In a release build, an operand
    /// of the wrong type or of another function is undefined behavior.
    #[inline]
    pub fn new(module: &'m Module<'_>) -> Self {
        // SAFETY: the module and its context are valid; the result is owned.
        let raw = unsafe { LLVMCreateBuilderInContext(module.raw_ctx()) };

        Self {
            raw,
            life: PhantomData,
        }
    }

    /// Returns the raw builder.
    #[inline]
    pub fn as_raw(&self) -> LLVMBuilderRef {
        self.raw
    }

    /// Returns the raw context.
    #[inline]
    pub fn raw_ctx(&self) -> LLVMContextRef {
        // SAFETY: the builder is valid.
        unsafe { LLVMGetBuilderContext(self.raw) }
    }

    #[track_caller]
    fn expect_enter(&self, block: Option<Block<'m>>) {
        let func = block.expect("the instruction is detached").func();
        let func = func.expect("the block belongs to no function");
        assert!(
            func.raw_ctx() == self.raw_ctx(),
            "the block belongs to another context"
        );
    }

    /// Appends the next instructions to a block.
    #[inline]
    #[track_caller]
    pub fn at_end(&mut self, block: Block<'m>) {
        if cfg!(debug_assertions) {
            self.expect_enter(Some(block));
        }

        // SAFETY: the block belongs to a function.
        unsafe { LLVMPositionBuilderAtEnd(self.raw, block.as_raw()) }
    }

    /// Inserts the next instructions before `inst`, after its debug records.
    #[inline]
    #[track_caller]
    pub fn before(&mut self, inst: Instruction<'m>) {
        if cfg!(debug_assertions) {
            self.expect_enter(inst.block());
        }

        // SAFETY: the instruction is attached.
        unsafe { LLVMPositionBuilderBefore(self.raw, inst.as_raw()) }
    }

    /// Inserts the next instructions before `inst` and its debug records.
    #[inline]
    #[track_caller]
    pub fn before_records(&mut self, inst: Instruction<'m>) {
        if cfg!(debug_assertions) {
            self.expect_enter(inst.block());
        }

        // SAFETY: the instruction is attached.
        unsafe { LLVMPositionBuilderBeforeInstrAndDbgRecords(self.raw, inst.as_raw()) }
    }

    /// Forgets the insertion point.
    #[inline]
    pub fn clear(&mut self) {
        // SAFETY: the builder is valid.
        unsafe { LLVMClearInsertionPosition(self.raw) }
    }

    /// Sets or clears the debug location of the next instructions.
    #[inline]
    #[track_caller]
    pub fn set_debug_loc(&mut self, loc: Option<Metadata<'m>>) {
        if cfg!(debug_assertions)
            && let Some(md) = loc
        {
            md.expect_ctx(self.raw_ctx());
            assert!(
                md.kind() == MetadataKind::Location,
                "expected a debug location"
            );
        }
        let raw = loc.map_or(std::ptr::null_mut(), Metadata::as_raw);

        // SAFETY: the metadata is null or a location of this context.
        unsafe { LLVMSetCurrentDebugLocation2(self.raw, raw) }
    }

    /// Returns the debug location of the next instructions.
    #[inline]
    pub fn debug_loc(&self) -> Option<Metadata<'m>> {
        // SAFETY: the result is null if there is no location.
        unsafe { Metadata::wrap(LLVMGetCurrentDebugLocation2(self.raw), self.raw_ctx()) }
    }

    /// Copies the current debug location to an instruction.
    #[inline]
    #[track_caller]
    pub fn copy_debug_loc(&self, inst: Instruction<'m>) {
        if cfg!(debug_assertions) {
            assert!(
                inst.raw_ctx() == self.raw_ctx(),
                "the instruction belongs to another context"
            );
        }

        // SAFETY: the instruction belongs to this context.
        unsafe { LLVMSetInstDebugLocation(self.raw, inst.as_raw()) }
    }

    /// Sets or clears the `fpmath` node of the next floating-point instructions.
    #[inline]
    #[track_caller]
    pub fn set_fp_math(&mut self, md: Option<Metadata<'m>>) {
        if cfg!(debug_assertions)
            && let Some(md) = md
        {
            md.expect_ctx(self.raw_ctx());
            md.expect_node();
        }
        let raw = md.map_or(std::ptr::null_mut(), Metadata::as_raw);

        // SAFETY: the metadata is null or a node of this context.
        unsafe { LLVMBuilderSetDefaultFPMathTag(self.raw, raw) }
    }

    /// Returns the `fpmath` node of the next floating-point instructions.
    #[inline]
    pub fn fp_math(&self) -> Option<Metadata<'m>> {
        // SAFETY: the result is null if there is no node.
        unsafe { Metadata::wrap(LLVMBuilderGetDefaultFPMathTag(self.raw), self.raw_ctx()) }
    }

    /// Returns the block that receives instructions.
    #[inline]
    pub fn block(&self) -> Option<Block<'m>> {
        // SAFETY: the result is null if there is no insertion point.
        unsafe {
            let raw = LLVMGetInsertBlock(self.raw);
            (!raw.is_null()).then(|| Block::from_raw(raw))
        }
    }

    /// Returns the function that receives instructions.
    #[inline]
    pub fn func(&self) -> Option<Function<'m>> {
        self.block()?.func()
    }

    /// Inserts a detached instruction.
    #[inline]
    #[track_caller]
    pub fn insert(&self, inst: Instruction<'m>, name: &str) {
        if cfg!(debug_assertions) {
            self.expect_position();
            assert!(inst.block().is_none(), "the instruction is attached");
            for v in inst.operands().filter(|v| v.as_block().is_none()) {
                self.expect(v);
            }
        }

        // SAFETY: the instruction is detached and its operands are usable here.
        with_cstr(name, |p| unsafe {
            LLVMInsertIntoBuilderWithName(self.raw, inst.as_raw(), p)
        })
    }

    /// Returns the current function.
    #[track_caller]
    fn expect_position(&self) -> Function<'m> {
        self.func().expect("the builder has no insertion point")
    }

    /// Checks that a value may be used here and returns its type.
    #[track_caller]
    fn expect(&self, v: Value<'m>) -> Type<'m> {
        let func = self.expect_position();
        let usable = v.usable_in(func.as_raw(), func.raw_module());
        assert!(usable, "`{v}` belongs to another function or module");

        v.ty()
    }

    #[track_caller]
    fn expect_pair(&self, a: Value<'m>, b: Value<'m>) -> Type<'m> {
        let ty = self.expect(a);
        expect_same(self.expect(b), ty);

        ty
    }

    #[track_caller]
    fn expect_ptr(&self, v: Value<'m>) {
        assert!(self.expect(v).is_ptr(), "`{v}` is not a pointer");
    }

    #[track_caller]
    fn expect_sized(&self, ty: Type<'m>) {
        self.expect_position();

        ty.expect_ctx(self.raw_ctx());
        assert!(ty.is_sized(), "`{ty}` has no size");
    }

    #[track_caller]
    fn expect_block(&self, block: Block<'m>) {
        assert!(
            block.func() == Some(self.expect_position()),
            "the block belongs to another function"
        );
    }

    #[track_caller]
    fn expect_args(&self, ty: Type<'m>, args: &[Value<'m>]) {
        assert!(
            ty.kind() == TypeKind::Function,
            "`{ty}` is not a function type"
        );

        let params = ty.params();
        let count = params.len();
        assert!(
            args.len() == count || (ty.is_variadic() && args.len() > count),
            "expected {count} arguments, got {}",
            args.len()
        );

        for (i, v) in args.iter().enumerate() {
            let ty = self.expect(*v);

            if let Some(want) = params.get(i) {
                expect_same(ty, *want);
            }
        }
    }

    /// Wraps a result.
    #[inline]
    fn out(&self, raw: LLVMValueRef) -> Value<'m> {
        Value::from_raw(raw)
    }

    /// Wraps the result of a function that always creates an instruction.
    #[inline]
    fn inst(&self, raw: LLVMValueRef) -> Instruction<'m> {
        Instruction::from_raw(raw)
    }
}

#[track_caller]
fn expect_same(ty: Type<'_>, want: Type<'_>) {
    assert!(
        ty.as_raw() == want.as_raw(),
        "expected `{want}`, got `{ty}`"
    );
}

#[track_caller]
fn expect_int(ty: Type<'_>) {
    assert!(
        ty.is_int() || ty.scalar().is_int(),
        "expected an integer, got `{ty}`"
    );
}

#[track_caller]
fn expect_float(ty: Type<'_>) {
    assert!(
        ty.is_float() || ty.scalar().is_float(),
        "expected a float, got `{ty}`"
    );
}

/// Reports whether a cast is valid.
pub fn is_cast(op: Opcode, from: Type<'_>, to: Type<'_>) -> bool {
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

    match op {
        Opcode::Trunc => same && a.is_int() && b.is_int() && a.bits() > b.bits(),
        Opcode::ZExt | Opcode::SExt => same && a.is_int() && b.is_int() && a.bits() < b.bits(),
        Opcode::FPTrunc => same && a.is_float() && b.is_float() && bits(a) > bits(b),
        Opcode::FPExt => same && a.is_float() && b.is_float() && bits(a) < bits(b),
        Opcode::FPToUI | Opcode::FPToSI => same && a.is_float() && b.is_int(),
        Opcode::UIToFP | Opcode::SIToFP => same && a.is_int() && b.is_float(),
        Opcode::PtrToInt | Opcode::PtrToAddr => same && a.is_ptr() && b.is_int(),
        Opcode::IntToPtr => same && a.is_int() && b.is_ptr(),
        Opcode::AddrSpaceCast => same && a.is_ptr() && b.is_ptr() && a.space() != b.space(),
        Opcode::BitCast if a.is_ptr() || b.is_ptr() => same && a == b,
        Opcode::BitCast => {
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
    }
}

/// Asserts that a cast is valid.
#[track_caller]
pub fn expect_cast(op: Opcode, from: Type<'_>, to: Type<'_>) {
    assert!(
        is_cast(op, from, to),
        "invalid {op:?} from `{from}` to `{to}`"
    );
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
