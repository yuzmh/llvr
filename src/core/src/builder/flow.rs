//! Calls, control flow and exception handling.

use std::ffi::c_uint;

use llvm_sys::core::*;

use super::{Builder, expect_same};
use crate::block::Block;
use crate::bundle::Bundle;
use crate::error::with_cstr;
use crate::func::Function;
use crate::inst::Instruction;
use crate::kind::{Opcode, TypeKind};
use crate::ty::Type;
use crate::val::Value;

use llvm_sys::prelude::LLVMValueRef;

/// Calls.
impl<'m> Builder<'m> {
    /// Calls a function by its own type.
    #[track_caller]
    pub fn call(&self, func: Function<'m>, args: &[Value<'m>], name: &str) -> Value<'m> {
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
    ) -> Instruction<'m> {
        self.expect_callee(ty, func, args, bundles);

        if bundles.is_empty() {
            // SAFETY: the callee and arguments are valid.
            return with_cstr(void_name(ty, name), |p| unsafe {
                self.inst(LLVMBuildCall2(
                    self.raw,
                    ty.as_raw(),
                    func.as_raw(),
                    Value::raw_slice(args),
                    args.len() as c_uint,
                    p,
                ))
            });
        }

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
    ) -> Instruction<'m> {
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
    ) -> Instruction<'m> {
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
    if !name.is_empty() && ty.ret().kind() == TypeKind::Void {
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
        unsafe { Function::from_raw(self.func).value_type().ret() }
    }

    /// Returns a value.
    #[track_caller]
    pub fn ret(&self, v: Value<'m>) -> Instruction<'m> {
        expect_same(self.expect(v), self.ret_type());

        // SAFETY: the value has the return type.
        unsafe { self.inst(LLVMBuildRet(self.raw, v.as_raw())) }
    }

    /// Returns nothing.
    #[track_caller]
    pub fn ret_void(&self) -> Instruction<'m> {
        let ty = self.ret_type();
        assert!(ty.kind() == TypeKind::Void, "the function returns `{ty}`");

        // SAFETY: the function returns nothing.
        unsafe { self.inst(LLVMBuildRetVoid(self.raw)) }
    }

    /// Returns several values as an aggregate.
    #[track_caller]
    pub fn ret_aggregate(&self, vals: &[Value<'m>]) -> Instruction<'m> {
        let ty = self.ret_type();
        let ok = matches!(ty.kind(), TypeKind::Struct | TypeKind::Array)
            && ty.len() == vals.len() as u64;
        assert!(ok, "`{ty}` does not hold {} values", vals.len());

        for (i, v) in vals.iter().enumerate() {
            expect_same(self.expect(*v), ty.field_at(i as u32));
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
    pub fn br(&self, dest: Block<'m>) -> Instruction<'m> {
        self.expect_block(dest);

        // SAFETY: the block belongs to the function.
        unsafe { self.inst(LLVMBuildBr(self.raw, dest.as_raw())) }
    }

    /// Branches on an `i1`.
    #[track_caller]
    pub fn cond_br(&self, cond: Value<'m>, then: Block<'m>, other: Block<'m>) -> Instruction<'m> {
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

    /// Branches on an integer. Cases are added with [`Instruction::add_case`].
    #[track_caller]
    pub fn switch(&self, v: Value<'m>, default: Block<'m>, cases: u32) -> Instruction<'m> {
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
    /// [`Instruction::add_dest`].
    #[track_caller]
    pub fn indirect_br(&self, addr: Value<'m>, dests: u32) -> Instruction<'m> {
        self.expect_ptr(addr);

        // SAFETY: the operand is a pointer.
        unsafe { self.inst(LLVMBuildIndirectBr(self.raw, addr.as_raw(), dests)) }
    }

    /// Marks a point that is never reached.
    #[track_caller]
    pub fn unreachable(&self) -> Instruction<'m> {
        self.expect_position();

        // SAFETY: the builder is positioned.
        unsafe { self.inst(LLVMBuildUnreachable(self.raw)) }
    }

    /// Creates a phi. Edges are added with [`Instruction::add_incoming`].
    #[track_caller]
    pub fn phi(&self, ty: Type<'m>, name: &str) -> Instruction<'m> {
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
    /// Receives an exception. Clauses are added with [`Instruction::add_clause`].
    #[track_caller]
    pub fn landing_pad(
        &self,
        ty: Type<'m>,
        personality: Option<Function<'m>>,
        clauses: u32,
        name: &str,
    ) -> Instruction<'m> {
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
    pub fn resume(&self, v: Value<'m>) -> Instruction<'m> {
        self.expect(v);

        // SAFETY: the operand is usable here.
        unsafe { self.inst(LLVMBuildResume(self.raw, v.as_raw())) }
    }

    #[track_caller]
    fn pad_parent(&self, parent: Option<Instruction<'m>>) -> LLVMValueRef {
        self.expect_position();

        let Some(pad) = parent else {
            return std::ptr::null_mut();
        };

        self.expect(*pad);
        assert!(
            matches!(
                pad.op(),
                Opcode::CatchPad | Opcode::CleanupPad | Opcode::CatchSwitch
            ),
            "`{pad}` is not a pad"
        );

        pad.as_raw()
    }

    /// Dispatches an exception to handlers, which are added with
    /// [`Instruction::add_handler`].
    #[track_caller]
    pub fn catch_switch(
        &self,
        parent: Option<Instruction<'m>>,
        unwind: Option<Block<'m>>,
        handlers: u32,
        name: &str,
    ) -> Instruction<'m> {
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
    pub fn catch_pad(
        &self,
        switch: Instruction<'m>,
        args: &[Value<'m>],
        name: &str,
    ) -> Instruction<'m> {
        let parent = self.pad_parent(Some(switch));
        assert!(
            switch.op() == Opcode::CatchSwitch,
            "expected a catch switch"
        );
        args.iter().for_each(|v| {
            self.expect(*v);
        });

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
        parent: Option<Instruction<'m>>,
        args: &[Value<'m>],
        name: &str,
    ) -> Instruction<'m> {
        let parent = self.pad_parent(parent);
        args.iter().for_each(|v| {
            self.expect(*v);
        });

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
    pub fn catch_ret(&self, pad: Instruction<'m>, dest: Block<'m>) -> Instruction<'m> {
        self.expect(*pad);
        self.expect_block(dest);
        assert!(pad.op() == Opcode::CatchPad, "expected a catch pad");

        // SAFETY: the operands are valid.
        unsafe { self.inst(LLVMBuildCatchRet(self.raw, pad.as_raw(), dest.as_raw())) }
    }

    /// Leaves a cleanup, unwinding to the caller without a destination.
    #[track_caller]
    pub fn cleanup_ret(&self, pad: Instruction<'m>, dest: Option<Block<'m>>) -> Instruction<'m> {
        self.expect(*pad);
        assert!(pad.op() == Opcode::CleanupPad, "expected a cleanup pad");

        if let Some(block) = dest {
            self.expect_block(block);
        }

        let dest = dest.map_or(std::ptr::null_mut(), Block::as_raw);

        // SAFETY: the operands are valid; LLVM accepts a null destination.
        unsafe { self.inst(LLVMBuildCleanupRet(self.raw, pad.as_raw(), dest)) }
    }
}
