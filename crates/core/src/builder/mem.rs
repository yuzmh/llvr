//! Memory, vectors and aggregates.

use std::ffi::c_uint;

use llvm_sys::core::*;

use super::{Builder, expect_float, expect_int, expect_same, expect_shuffle};
use crate::{
    error::with_cstr,
    inst::Instruction,
    kind::{GepFlags, Ordering, RmwOp, TypeKind},
    scope::SyncScope,
    ty::Type,
    val::Value,
};

/// Memory.
impl<'m> Builder<'m> {
    /// Allocates a value of `ty` on the stack.
    #[inline]
    #[track_caller]
    pub fn alloca(&self, ty: Type<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_sized(ty);
        }

        // SAFETY: the type is sized.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildAlloca(self.raw, ty.as_raw(), p))
        })
    }

    /// Allocates `len` values of `ty` on the stack.
    #[inline]
    #[track_caller]
    pub fn array_alloca(&self, ty: Type<'m>, len: Value<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_sized(ty);
            self.expect(len);
            assert!(len.ty().is_int(), "the length must be an integer");
        }

        // SAFETY: the operands are valid.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildArrayAlloca(self.raw, ty.as_raw(), len.as_raw(), p))
        })
    }

    /// Calls `malloc` for a value of `ty`, declaring it if needed.
    #[inline]
    #[track_caller]
    pub fn malloc(&self, ty: Type<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_sized(ty);
        }

        // SAFETY: the type is sized.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildMalloc(self.raw, ty.as_raw(), p))
        })
    }

    /// Calls `malloc` for `len` values of `ty`, declaring it if needed.
    #[inline]
    #[track_caller]
    pub fn array_malloc(&self, ty: Type<'m>, len: Value<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_sized(ty);
            self.expect(len);
            assert!(len.ty().is_int(), "the length must be an integer");
        }

        // SAFETY: the operands are valid.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildArrayMalloc(self.raw, ty.as_raw(), len.as_raw(), p))
        })
    }

    /// Calls `free`, declaring it if needed.
    #[inline]
    #[track_caller]
    pub fn free(&self, ptr: Value<'m>) -> Instruction<'m> {
        if cfg!(debug_assertions) {
            self.expect_ptr(ptr);
        }

        // SAFETY: the operand is a pointer.
        unsafe { self.inst(LLVMBuildFree(self.raw, ptr.as_raw())) }
    }

    /// Loads a value of `ty`.
    #[inline]
    #[track_caller]
    pub fn load(&self, ty: Type<'m>, ptr: Value<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_sized(ty);
            self.expect_ptr(ptr);
        }

        // SAFETY: the type is sized and the operand is a pointer.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildLoad2(self.raw, ty.as_raw(), ptr.as_raw(), p))
        })
    }

    /// Stores a value.
    #[inline]
    #[track_caller]
    pub fn store(&self, v: Value<'m>, ptr: Value<'m>) -> Instruction<'m> {
        if cfg!(debug_assertions) {
            self.expect_sized(self.expect(v));
            self.expect_ptr(ptr);
        }

        // SAFETY: the value is sized and the operand is a pointer.
        unsafe { self.inst(LLVMBuildStore(self.raw, v.as_raw(), ptr.as_raw())) }
    }

    /// Computes an address from elements of `ty`.
    ///
    /// Indices past the first select members, so they are checked against `ty`.
    #[inline]
    #[track_caller]
    pub fn gep(
        &self,
        ty: Type<'m>,
        ptr: Value<'m>,
        idx: &[Value<'m>],
        flags: GepFlags,
        name: &str,
    ) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_sized(ty);
            let addr = self.expect(ptr);
            assert!(
                addr.is_ptr() || addr.scalar().is_ptr(),
                "`{ptr}` is not a pointer"
            );

            for v in idx {
                expect_int(self.expect(*v));
            }

            expect_path(ty, idx.get(1..).unwrap_or(&[]));
        }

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
    #[inline]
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
    #[inline]
    #[track_caller]
    pub fn struct_gep(&self, ty: Type<'m>, ptr: Value<'m>, idx: u32, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_sized(ty);
            self.expect_ptr(ptr);
            assert!(ty.field(idx).is_some(), "`{ty}` has no member {idx}");
        }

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
    #[inline]
    #[track_caller]
    pub fn global_str(&self, text: &str, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_position();
        }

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
    #[inline]
    #[track_caller]
    pub fn memcpy(
        &self,
        dst: (Value<'m>, u32),
        src: (Value<'m>, u32),
        len: Value<'m>,
    ) -> Instruction<'m> {
        if cfg!(debug_assertions) {
            self.expect_copy(dst, src, len);
        }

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
    #[inline]
    #[track_caller]
    pub fn memmove(
        &self,
        dst: (Value<'m>, u32),
        src: (Value<'m>, u32),
        len: Value<'m>,
    ) -> Instruction<'m> {
        if cfg!(debug_assertions) {
            self.expect_copy(dst, src, len);
        }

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
    #[inline]
    #[track_caller]
    pub fn memset(&self, dst: (Value<'m>, u32), v: Value<'m>, len: Value<'m>) -> Instruction<'m> {
        if cfg!(debug_assertions) {
            self.expect_copy(dst, dst, len);
            self.expect(v);
            assert!(v.ty().is_int() && v.ty().bits() == 8, "expected an `i8`");
        }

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
    #[inline]
    #[track_caller]
    pub fn fence(&self, order: Ordering, scope: SyncScope<'m>) -> Instruction<'m> {
        if cfg!(debug_assertions) {
            use Ordering::*;

            self.expect_position();
            assert!(
                matches!(order, Acquire | Release | AcqRel | SeqCst),
                "invalid fence ordering {order:?}"
            );

            scope.expect_ctx(self.raw_ctx());
        }

        // SAFETY: the ordering is valid for a fence.
        unsafe {
            self.inst(LLVMBuildFenceSyncScope(
                self.raw,
                order.into(),
                scope.as_raw(),
                c"".as_ptr(),
            ))
        }
    }

    /// Atomically updates memory and returns the previous value.
    #[inline]
    #[track_caller]
    pub fn atomic_rmw(
        &self,
        op: RmwOp,
        ptr: Value<'m>,
        v: Value<'m>,
        order: Ordering,
        scope: SyncScope<'m>,
    ) -> Instruction<'m> {
        if cfg!(debug_assertions) {
            use RmwOp::*;

            self.expect_ptr(ptr);
            self.expect(v);
            assert!(
                !matches!(order, Ordering::NotAtomic | Ordering::Unordered),
                "invalid read-modify-write ordering {order:?}"
            );

            match op {
                FAdd | FSub | FMax | FMin | FMaximum | FMinimum | FMaximumNum | FMinimumNum => {
                    expect_float(v.ty())
                }
                Xchg => assert!(
                    v.ty().is_int() || v.ty().is_float() || v.ty().is_ptr(),
                    "cannot exchange `{}`",
                    v.ty()
                ),
                _ => expect_int(v.ty()),
            }

            scope.expect_ctx(self.raw_ctx());
        }

        // SAFETY: the operands are valid for the operation.
        unsafe {
            self.inst(LLVMBuildAtomicRMWSyncScope(
                self.raw,
                op.into(),
                ptr.as_raw(),
                v.as_raw(),
                order.into(),
                scope.as_raw(),
            ))
        }
    }

    /// Atomically replaces memory that equals `cmp`.
    ///
    /// The result is a pair of the previous value and an `i1` for success.
    #[inline]
    #[track_caller]
    pub fn cmpxchg(
        &self,
        ptr: Value<'m>,
        cmp: Value<'m>,
        new: Value<'m>,
        order: (Ordering, Ordering),
        scope: SyncScope<'m>,
    ) -> Instruction<'m> {
        if cfg!(debug_assertions) {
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

            scope.expect_ctx(self.raw_ctx());
        }

        // SAFETY: the operands and orderings are valid.
        unsafe {
            self.inst(LLVMBuildAtomicCmpXchgSyncScope(
                self.raw,
                ptr.as_raw(),
                cmp.as_raw(),
                new.as_raw(),
                order.0.into(),
                order.1.into(),
                scope.as_raw(),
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
    #[inline]
    #[track_caller]
    pub fn extract_elem(&self, vec: Value<'m>, idx: Value<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_lane(vec, idx);
        }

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
    #[inline]
    #[track_caller]
    pub fn insert_elem(
        &self,
        vec: Value<'m>,
        v: Value<'m>,
        idx: Value<'m>,
        name: &str,
    ) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_lane(vec, idx);
            expect_same(self.expect(v), vec.ty().elem());
        }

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
    #[inline]
    #[track_caller]
    pub fn shuffle(&self, a: Value<'m>, b: Value<'m>, mask: Value<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_pair(a, b);
            self.expect(mask);
            expect_shuffle(a, b, mask);
        }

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
    #[inline]
    #[track_caller]
    pub fn extract(&self, agg: Value<'m>, idx: u32, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.member(agg, idx);
        }

        // SAFETY: the member exists.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildExtractValue(self.raw, agg.as_raw(), idx, p))
        })
    }

    /// Replaces an aggregate member.
    #[inline]
    #[track_caller]
    pub fn insert_value(&self, agg: Value<'m>, v: Value<'m>, idx: u32, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            let ty = self.member(agg, idx);
            expect_same(self.expect(v), ty);
        }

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
    #[inline]
    #[track_caller]
    pub fn va_arg(&self, list: Value<'m>, ty: Type<'m>, name: &str) -> Value<'m> {
        if cfg!(debug_assertions) {
            self.expect_ptr(list);
            self.expect_sized(ty);
        }

        // SAFETY: the operands are valid.
        with_cstr(name, |p| unsafe {
            self.out(LLVMBuildVAArg(self.raw, list.as_raw(), ty.as_raw(), p))
        })
    }
}
