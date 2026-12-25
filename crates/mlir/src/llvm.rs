//! LLVM as a dialect: `llvm`.
//!
//! Everything else becomes this dialect before
//! [`Module::to_llvm`](crate::Module::to_llvm). It can also be built directly, which is
//! enough for a kernel of a GPU:
//!
//! ```
//! # use llvr_mlir::{Builder, Context, Module, llvm};
//! # let ctx = Context::new();
//! # let module = Module::new(&ctx);
//! # let mut b = Builder::new(&module);
//! let ty = ctx.void().llvm_func(&[ctx.ptr(1)]);
//! let f = llvm::func(&b, "kernel", ty);
//! f.set_attr("CConv", ctx.parse_attr("#llvm.cconv<amdgpu_kernelcc>")?);
//!
//! b.within(f.body(), |b| {
//!     let i32 = [ctx.int(32)];
//!     let x = llvm::intrinsic(b, "llvm.amdgcn.workitem.id.x", &[], &i32).result(0);
//!     llvm::store(b, x, f.body().arg(0));
//!     llvm::ret(b, &[]);
//! });
//!
//! let llvm = llvr_core::Context::new();
//! assert!(module.to_llvm(&llvm)?.to_string().contains("amdgpu_kernel void @kernel"));
//! # Ok::<_, llvr_core::Error>(())
//! ```

use crate::{Builder, Context, Op, Type, Value, sys::*};

impl Context {
    /// The pointer of LLVM to an address space.
    pub fn ptr(&self, space: u32) -> Type<'_> {
        // SAFETY: the context has the dialect, since the feature loads it.
        unsafe { Type::from_raw(mlirLLVMPointerTypeGet(self.as_raw(), space)) }
    }

    /// The result of a function of LLVM that returns nothing.
    pub fn void(&self) -> Type<'_> {
        // SAFETY: as for `ptr`.
        unsafe { Type::from_raw(mlirLLVMVoidTypeGet(self.as_raw())) }
    }

    /// A struct of LLVM without a name.
    ///
    /// # Panics
    ///
    /// Panics if an element is no type of LLVM.
    #[track_caller]
    pub fn llvm_struct<'c>(&'c self, elems: &[Type<'c>], packed: bool) -> Type<'c> {
        // SAFETY: handles are their raw pointers, and MLIR checks the types.
        let raw = unsafe {
            mlirLLVMStructTypeLiteralGetChecked(
                self.unknown().as_raw(),
                elems.len() as isize,
                elems.as_ptr().cast(),
                packed,
            )
        };

        Type::wrap(raw).unwrap_or_else(|| panic!("no struct of {elems:?}"))
    }
}

impl<'c> Type<'c> {
    /// A function of LLVM that returns this type.
    pub fn llvm_func(self, inputs: &[Type<'c>]) -> Self {
        // SAFETY: handles are their raw pointers.
        unsafe {
            Self::from_raw(mlirLLVMFunctionTypeGet(
                self.as_raw(),
                inputs.len() as isize,
                inputs.as_ptr().cast(),
                false,
            ))
        }
    }

    /// An array of LLVM.
    pub fn llvm_array(self, len: u32) -> Self {
        // SAFETY: the type is valid.
        unsafe { Self::from_raw(mlirLLVMArrayTypeGet(self.as_raw(), len)) }
    }
}

/// A function with a body, whose arguments are the inputs of its type. It ends with
/// [`ret`].
///
/// # Panics
///
/// Panics if the type is not from [`Type::llvm_func`].
#[track_caller]
pub fn func<'m>(b: &Builder<'m>, name: &str, ty: Type<'m>) -> Op<'m> {
    // SAFETY: the kind is checked before the inputs are read.
    let count = unsafe {
        assert!(
            mlirTypeIsALLVMFunctionType(ty.as_raw()),
            "`{ty}` is no function of LLVM"
        );

        mlirLLVMFunctionTypeGetNumInputs(ty.as_raw())
    };

    let op = b
        .op("llvm.func")
        .attr("sym_name", b.ctx().str(name))
        .attr("function_type", ty.attr())
        .regions(1)
        .build();
    let body = op.region(0).add_block(&[], b.loc());

    for k in 0..count {
        // SAFETY: the position is below the number of inputs.
        let ty = unsafe { Type::from_raw(mlirLLVMFunctionTypeGetInput(ty.as_raw(), k)) };
        body.add_arg(ty, b.loc());
    }

    op
}

/// Calls an intrinsic of LLVM, such as `"llvm.amdgcn.workitem.id.x"`. It has at most one
/// result.
pub fn intrinsic<'m>(
    b: &Builder<'m>,
    name: &str,
    args: &[Value<'m>],
    results: &[Type<'m>],
) -> Op<'m> {
    let ctx = b.ctx();

    b.op("llvm.call_intrinsic")
        .attr("intrin", ctx.str(name))
        .attr("op_bundle_sizes", ctx.i32s(&[]))
        .attr("operandSegmentSizes", ctx.i32s(&[args.len() as i32, 0]))
        .operands(args)
        .results(results)
        .build()
}

/// Reads a value at a pointer.
pub fn load<'m>(b: &Builder<'m>, ty: Type<'m>, ptr: Value<'m>) -> Value<'m> {
    b.op("llvm.load")
        .operands(&[ptr])
        .results(&[ty])
        .build()
        .result(0)
}

/// Writes a value to a pointer.
pub fn store<'m>(b: &Builder<'m>, value: Value<'m>, ptr: Value<'m>) -> Op<'m> {
    b.op("llvm.store").operands(&[value, ptr]).build()
}

/// The pointer to an element after `at` others of the type.
pub fn gep<'m>(b: &Builder<'m>, ty: Type<'m>, ptr: Value<'m>, at: Value<'m>) -> Value<'m> {
    b.op("llvm.getelementptr")
        .operands(&[ptr, at])
        .attr("elem_type", ty.attr())
        // This number stands for the operand.
        .attr("rawConstantIndices", b.ctx().i32s(&[i32::MIN]))
        .results(&[ptr.ty()])
        .build()
        .result(0)
}

/// Returns from a function.
pub fn ret<'m>(b: &Builder<'m>, values: &[Value<'m>]) -> Op<'m> {
    b.op("llvm.return").operands(values).build()
}
