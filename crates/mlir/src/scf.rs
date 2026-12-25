//! Loops and branches: the dialect `scf`.
//!
//! The functions insert an operation whose blocks are empty.
//! [`Builder::within`] fills them, and each must end with [`yields`] or what the
//! function names.

use crate::{Builder, Op, Type, Value};

/// A loop from `lo` to below `hi`.
///
/// The arguments of [`Op::body`] are the position and one value for each of `inits`.
/// The body yields them for the next round, and the last ones are the results.
///
/// ```
/// # use llvr_mlir::{Builder, Context, Module, scf};
/// # let ctx = Context::new();
/// # ctx.allow_unregistered(true);
/// # let module = Module::new(&ctx);
/// # let mut b = Builder::new(&module);
/// # let zero = b.op("t.zero").results(&[ctx.index()]).build().result(0);
/// # let (one, n) = (zero, zero);
/// let sum = scf::for_loop(&b, zero, n, one, &[zero]);
///
/// b.within(sum.body(), |b| {
///     let (i, sum) = (sum.body().arg(0), sum.body().arg(1));
///     let next = b.op("t.add").operands(&[i, sum]).results(&[i.ty()]).build();
///     scf::yields(b, &[next.result(0)]);
/// });
///
/// module.op().verify()?;
/// # Ok::<_, llvr_core::Error>(())
/// ```
pub fn for_loop<'m>(
    b: &Builder<'m>,
    lo: Value<'m>,
    hi: Value<'m>,
    step: Value<'m>,
    inits: &[Value<'m>],
) -> Op<'m> {
    let types = types(inits);
    let op = b
        .op("scf.for")
        .operands(&[lo, hi, step])
        .operands(inits)
        .results(&types)
        .regions(1)
        .build();

    let body = op.region(0).add_block(&[lo.ty()], b.loc());

    for ty in types {
        body.add_arg(ty, b.loc());
    }

    op
}

/// Loops around each other, whose rounds may run in any order or at once.
///
/// The arguments of the body are the positions. It ends with `scf.reduce`, which
/// [`Builder::op`] makes.
///
/// # Panics
///
/// Panics if the lengths differ.
#[track_caller]
pub fn parallel<'m>(
    b: &Builder<'m>,
    los: &[Value<'m>],
    his: &[Value<'m>],
    steps: &[Value<'m>],
) -> Op<'m> {
    let count = los.len();
    assert!(
        his.len() == count && steps.len() == count,
        "the lengths differ"
    );

    let n = count as i32;
    let op = b
        .op("scf.parallel")
        .operands(los)
        .operands(his)
        .operands(steps)
        .attr("operandSegmentSizes", b.ctx().i32s(&[n, n, n, 0]))
        .regions(1)
        .build();
    op.region(0).add_block(&types(los), b.loc());

    op
}

/// Runs the block of the first region if the condition holds, and else that of the
/// second. Without results, the second region may stay empty: `other` tells whether it
/// has a block.
pub fn if_else<'m>(b: &Builder<'m>, cond: Value<'m>, results: &[Type<'m>], other: bool) -> Op<'m> {
    let op = b
        .op("scf.if")
        .operands(&[cond])
        .results(results)
        .regions(2)
        .build();
    op.region(0).add_block(&[], b.loc());

    if other {
        op.region(1).add_block(&[], b.loc());
    }

    op
}

/// Repeats while a condition holds.
///
/// The block of the first region receives the values, and ends with [`condition`]. The
/// block of the second one receives what that passes on, with the types `passed`, and
/// yields values for the next round.
pub fn while_loop<'m>(b: &Builder<'m>, inits: &[Value<'m>], passed: &[Type<'m>]) -> Op<'m> {
    let op = b
        .op("scf.while")
        .operands(inits)
        .results(passed)
        .regions(2)
        .build();
    op.region(0).add_block(&types(inits), b.loc());
    op.region(1).add_block(passed, b.loc());

    op
}

/// Ends the first block of [`while_loop`], and passes values on.
pub fn condition<'m>(b: &Builder<'m>, go: Value<'m>, values: &[Value<'m>]) -> Op<'m> {
    b.op("scf.condition")
        .operands(&[go])
        .operands(values)
        .build()
}

/// Ends a block with its results.
pub fn yields<'m>(b: &Builder<'m>, values: &[Value<'m>]) -> Op<'m> {
    b.op("scf.yield").operands(values).build()
}

fn types<'m>(values: &[Value<'m>]) -> Vec<Type<'m>> {
    values.iter().map(|v| v.ty()).collect()
}
