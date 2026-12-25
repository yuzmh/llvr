//! Loops and memory with positions that are known: the dialect `affine`.
//!
//! Its operations take a [`Map`] and the operands of it, first those for the dimensions
//! and then those for the symbols. The passes of the dialect can therefore fuse, tile
//! and vectorize loops.

use crate::{Builder, Map, Op, Set, Value};

/// A loop from the largest result of `lo` to below the smallest of `hi`.
///
/// Each bound is a map with its operands, and [`Context::map`](crate::Context::map) of a
/// constant is a fixed one. The body is that of [`scf::for_loop`](crate::scf::for_loop),
/// and ends with [`yields`].
///
/// # Panics
///
/// Panics if the step is not positive.
#[track_caller]
pub fn for_loop<'m>(
    b: &Builder<'m>,
    lo: (Map<'m>, &[Value<'m>]),
    hi: (Map<'m>, &[Value<'m>]),
    step: i64,
    inits: &[Value<'m>],
) -> Op<'m> {
    assert!(step > 0, "the step is {step}");

    let ctx = b.ctx();
    let sizes = [lo.1.len() as i32, hi.1.len() as i32, inits.len() as i32];
    let types: Vec<_> = inits.iter().map(|v| v.ty()).collect();
    let op = b
        .op("affine.for")
        .operands(lo.1)
        .operands(hi.1)
        .operands(inits)
        .attr("lowerBoundMap", lo.0.attr())
        .attr("upperBoundMap", hi.0.attr())
        .attr("step", ctx.index().int(step))
        .attr("operandSegmentSizes", ctx.i32s(&sizes))
        .results(&types)
        .regions(1)
        .build();

    let body = op.region(0).add_block(&[ctx.index()], b.loc());

    for ty in types {
        body.add_arg(ty, b.loc());
    }

    op
}

/// Runs the block of the first region if the operands are in the set. Both regions are
/// those of [`scf::if_else`](crate::scf::if_else) without results.
pub fn if_else<'m>(b: &Builder<'m>, set: Set<'m>, args: &[Value<'m>], other: bool) -> Op<'m> {
    let op = b
        .op("affine.if")
        .operands(args)
        .attr("condition", set.attr())
        .regions(2)
        .build();
    op.region(0).add_block(&[], b.loc());

    if other {
        op.region(1).add_block(&[], b.loc());
    }

    op
}

/// The only result of a map.
pub fn apply<'m>(b: &Builder<'m>, map: Map<'m>, args: &[Value<'m>]) -> Value<'m> {
    b.op("affine.apply")
        .operands(args)
        .attr("map", map.attr())
        .results(&[b.ctx().index()])
        .build()
        .result(0)
}

/// Reads the element at the results of a map.
///
/// # Panics
///
/// Panics if `mem` is no memory.
#[track_caller]
pub fn load<'m>(b: &Builder<'m>, mem: Value<'m>, map: Map<'m>, args: &[Value<'m>]) -> Value<'m> {
    let elem = mem.ty().elem().expect("the operand is memory");

    b.op("affine.load")
        .operands(&[mem])
        .operands(args)
        .attr("map", map.attr())
        .results(&[elem])
        .build()
        .result(0)
}

/// Writes the element at the results of a map.
pub fn store<'m>(
    b: &Builder<'m>,
    value: Value<'m>,
    mem: Value<'m>,
    map: Map<'m>,
    args: &[Value<'m>],
) -> Op<'m> {
    b.op("affine.store")
        .operands(&[value, mem])
        .operands(args)
        .attr("map", map.attr())
        .build()
}

/// Ends a block with its results.
pub fn yields<'m>(b: &Builder<'m>, values: &[Value<'m>]) -> Op<'m> {
    b.op("affine.yield").operands(values).build()
}
