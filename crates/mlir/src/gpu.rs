//! Kernels for any GPU: the dialect `gpu`.
//!
//! The features `rocdl` and `nvvm` convert it for AMD and NVIDIA. [`Op::to_llvm`]
//! translates a [`module`].

use crate::{Builder, Op, Type, Value};

/// A module with the code of a GPU, inside of the module of the host.
pub fn module<'m>(b: &Builder<'m>, name: &str) -> Op<'m> {
    let op = b
        .op("gpu.module")
        .attr("sym_name", b.ctx().str(name))
        .regions(1)
        .build();
    op.region(0).add_block(&[], b.loc());

    op
}

/// A kernel, which ends with `gpu.return`.
///
/// The arguments of the body are the inputs, and then `locals`: memory that a group of
/// threads shares, in the space `#gpu.address_space<workgroup>`.
pub fn kernel<'m>(b: &Builder<'m>, name: &str, inputs: &[Type<'m>], locals: &[Type<'m>]) -> Op<'m> {
    let ctx = b.ctx();
    let op = b
        .op("gpu.func")
        .attr("sym_name", ctx.str(name))
        .attr("function_type", ctx.func(inputs, &[]).attr())
        .attr(
            "workgroup_attributions",
            ctx.int(64).int(locals.len() as i64),
        )
        .attr("gpu.kernel", ctx.unit())
        .regions(1)
        .build();
    let body = op.region(0).add_block(inputs, b.loc());

    for ty in locals {
        body.add_arg(*ty, b.loc());
    }

    op
}

/// Where a thread is in one dimension, from `gpu.thread_id`, `gpu.block_id`,
/// `gpu.global_id`, `gpu.block_dim` or `gpu.grid_dim`.
///
/// # Panics
///
/// Panics if there is no such dimension.
#[track_caller]
pub fn position<'m>(b: &Builder<'m>, name: &str, dim: usize) -> Value<'m> {
    let dim = ["#gpu<dim x>", "#gpu<dim y>", "#gpu<dim z>"][dim];
    let dim = b.ctx().parse_attr(dim).expect("the dialect defines it");

    b.op(name)
        .attr("dimension", dim)
        .results(&[b.ctx().index()])
        .build()
        .result(0)
}
