//! Instruction construction.

use std::{cell::Cell, fmt, marker::PhantomData};

use llvm_sys::{core::*, prelude::*};

use cache::Cache;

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
mod cache;
mod flow;
mod mem;

pub use cache::invalidate;

/// Appends instructions to blocks of one module.
///
/// Every method checks what release builds of LLVM do not: the operand types,
/// and that each operand belongs to the current function or module. Violations
/// panic. Semantic rules that only affect the validity of the IR, such as
/// dominance, are left to the verifier of `llvr::ana`.
///
/// Constant operands fold, so a result is a [`Value`] and not always an
/// instruction. Use [`Value::as_inst`] to set flags or metadata.
///
/// The builder remembers operands that it has checked. Code that deletes values
/// of the module through llvm-sys must create a new builder afterwards.
pub struct Builder<'m> {
    raw: LLVMBuilderRef,
    func: LLVMValueRef,
    pub(crate) module: LLVMModuleRef,
    cache: Cache,
    sized: Cell<LLVMTypeRef>,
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
            cache: Cache::new(),
            sized: Cell::new(std::ptr::null_mut()),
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

        if self.func != func.as_raw() {
            self.func = func.as_raw();
            self.cache.clear();
        }
    }

    /// Appends the next instructions to a block.
    #[track_caller]
    pub fn at_end(&mut self, block: Block<'m>) {
        self.enter(block);

        // SAFETY: the block belongs to the module.
        unsafe { LLVMPositionBuilderAtEnd(self.raw, block.as_raw()) }
    }

    /// Inserts the next instructions before `inst`, after its debug records.
    #[track_caller]
    pub fn before(&mut self, inst: Instruction<'m>) {
        self.enter(inst.block().expect("the instruction is detached"));

        // SAFETY: the instruction is attached and belongs to the module.
        unsafe { LLVMPositionBuilderBefore(self.raw, inst.as_raw()) }
    }

    /// Inserts the next instructions before `inst` and its debug records.
    #[track_caller]
    pub fn before_records(&mut self, inst: Instruction<'m>) {
        self.enter(inst.block().expect("the instruction is detached"));

        // SAFETY: the instruction is attached and belongs to the module.
        unsafe { LLVMPositionBuilderBeforeInstrAndDbgRecords(self.raw, inst.as_raw()) }
    }

    /// Forgets the insertion point.
    pub fn clear(&mut self) {
        self.func = std::ptr::null_mut();
        self.cache.clear();

        // SAFETY: the builder is valid.
        unsafe { LLVMClearInsertionPosition(self.raw) }
    }

    /// Sets or clears the debug location of the next instructions.
    #[track_caller]
    pub fn set_debug_loc(&mut self, loc: Option<Metadata<'m>>) {
        let raw = loc.map_or(std::ptr::null_mut(), |md| {
            md.expect_ctx(self.raw_ctx());
            assert!(
                md.kind() == MetadataKind::Location,
                "expected a debug location"
            );

            md.as_raw()
        });

        // SAFETY: the metadata is null or a location of this context.
        unsafe { LLVMSetCurrentDebugLocation2(self.raw, raw) }
    }

    /// Returns the debug location of the next instructions.
    pub fn debug_loc(&self) -> Option<Metadata<'m>> {
        // SAFETY: the result is null if there is no location.
        unsafe { Metadata::wrap(LLVMGetCurrentDebugLocation2(self.raw), self.raw_ctx()) }
    }

    /// Copies the current debug location to an instruction.
    #[track_caller]
    pub fn copy_debug_loc(&self, inst: Instruction<'m>) {
        assert!(
            inst.raw_ctx() == self.raw_ctx(),
            "the instruction belongs to another context"
        );

        // SAFETY: the instruction belongs to this context.
        unsafe { LLVMSetInstDebugLocation(self.raw, inst.as_raw()) }
    }

    /// Sets or clears the `fpmath` node of the next floating-point instructions.
    #[track_caller]
    pub fn set_fp_math(&mut self, md: Option<Metadata<'m>>) {
        let raw = md.map_or(std::ptr::null_mut(), |md| {
            md.expect_ctx(self.raw_ctx());
            md.expect_node();

            md.as_raw()
        });

        // SAFETY: the metadata is null or a node of this context.
        unsafe { LLVMBuilderSetDefaultFPMathTag(self.raw, raw) }
    }

    /// Returns the `fpmath` node of the next floating-point instructions.
    pub fn fp_math(&self) -> Option<Metadata<'m>> {
        // SAFETY: the result is null if there is no node.
        unsafe { Metadata::wrap(LLVMBuilderGetDefaultFPMathTag(self.raw), self.raw_ctx()) }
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
    pub fn func(&self) -> Option<Function<'m>> {
        // SAFETY: the function is null or valid.
        unsafe { Function::wrap(self.func) }
    }

    /// Inserts a detached instruction.
    #[track_caller]
    pub fn insert(&self, inst: Instruction<'m>, name: &str) {
        assert!(inst.block().is_none(), "the instruction is attached");
        self.expect_position();

        for v in inst.operands() {
            // SAFETY: the builder keeps its function and module valid.
            let usable = unsafe { v.usable_in(self.func, self.module) };
            assert!(
                v.as_block().is_some() || usable,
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

    /// Checks that a value may be used here and returns its type.
    #[inline]
    #[track_caller]
    fn expect(&self, v: Value<'m>) -> Type<'m> {
        match self.cache.get(v.as_raw()) {
            // SAFETY: the cache only holds types of this context.
            Some(ty) => unsafe { Type::from_raw(ty) },
            None => self.expect_new(v),
        }
    }

    #[cold]
    #[track_caller]
    fn expect_new(&self, v: Value<'m>) -> Type<'m> {
        self.expect_position();
        // SAFETY: the position was checked and the module is borrowed.
        let usable = unsafe { v.usable_in(self.func, self.module) };
        assert!(usable, "`{v}` belongs to another function or module");

        let ty = v.ty();
        self.cache.set(v.as_raw(), ty.as_raw());

        ty
    }

    #[inline]
    #[track_caller]
    fn expect_pair(&self, a: Value<'m>, b: Value<'m>) -> Type<'m> {
        let ty = self.expect(a);
        expect_same(self.expect(b), ty);

        ty
    }

    #[inline]
    #[track_caller]
    fn expect_ptr(&self, v: Value<'m>) {
        assert!(self.expect(v).is_ptr(), "`{v}` is not a pointer");
    }

    #[inline]
    #[track_caller]
    fn expect_sized(&self, ty: Type<'m>) {
        self.expect_position();

        // A type never loses its size, so the last one needs no check.
        if self.sized.get() == ty.as_raw() {
            return;
        }

        ty.expect_ctx(self.raw_ctx());
        assert!(ty.is_sized(), "`{ty}` has no size");
        self.sized.set(ty.as_raw());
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

        for (i, v) in args.iter().enumerate() {
            let ty = self.expect(*v);

            if let Some(want) = params.get(i) {
                // SAFETY: parameter types are valid.
                expect_same(ty, unsafe { Type::from_raw(*want) });
            }
        }
    }

    fn out(&self, raw: LLVMValueRef) -> Value<'m> {
        // SAFETY: LLVM returns a value of this function, or a constant.
        let v = unsafe { Value::from_raw(raw) };
        self.cache.set(raw, v.ty().as_raw());

        v
    }

    /// Wraps a result whose type is known.
    #[inline]
    fn out_as(&self, raw: LLVMValueRef, ty: Type<'m>) -> Value<'m> {
        self.cache.set(raw, ty.as_raw());

        // SAFETY: LLVM returns a value of this function, or a constant.
        unsafe { Value::from_raw(raw) }
    }

    fn inst(&self, raw: LLVMValueRef) -> Instruction<'m> {
        // SAFETY: only called for builders that always create an instruction.
        let inst = unsafe { Instruction::from_raw(raw) };
        self.cache.set(raw, inst.ty().as_raw());

        inst
    }
}

#[inline]
#[track_caller]
fn expect_same(ty: Type<'_>, want: Type<'_>) {
    assert!(
        ty.as_raw() == want.as_raw(),
        "expected `{want}`, got `{ty}`"
    );
}

#[inline]
#[track_caller]
fn expect_int(ty: Type<'_>) {
    assert!(
        ty.is_int() || ty.scalar().is_int(),
        "expected an integer, got `{ty}`"
    );
}

#[inline]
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
