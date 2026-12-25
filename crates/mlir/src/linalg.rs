//! Operations on whole tensors or memory: the dialect `linalg`.
//!
//! An operation reads its inputs, and starts from its outputs. With tensors, its
//! results have the types of the outputs. With memory, it writes there.
//!
//! ```
//! # use llvr_mlir::{Builder, Context, Module, linalg::{self, Iter}};
//! # let ctx = Context::new();
//! # ctx.allow_unregistered(true);
//! # let module = Module::new(&ctx);
//! # let mut b = Builder::new(&module);
//! # let (vec, one) = (ctx.f32().tensor(&[8]), ctx.f32().tensor(&[]));
//! # let x = b.op("t.x").results(&[vec]).build().result(0);
//! # let zero = b.op("t.x").results(&[one]).build().result(0);
//! // The sum of the elements of `x`.
//! let maps = [ctx.identity(1), ctx.map(1, 0, &[])];
//! let sum = linalg::generic(&b, &[x], &[zero], &maps, &[Iter::Reduction]);
//!
//! b.within(sum.body(), |b| {
//!     let (x, sum) = (sum.body().arg(0), sum.body().arg(1));
//!     let next = b.op("t.add").operands(&[x, sum]).results(&[x.ty()]).build();
//!     linalg::yields(b, &[next.result(0)]);
//! });
//!
//! module.op().verify()?;
//! # Ok::<_, llvr_core::Error>(())
//! ```

use crate::{Attr, Builder, Map, Op, Type, Value, sys::*};

/// What a loop around the elements does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Iter {
    /// Its rounds write different elements.
    Parallel,
    /// Its rounds combine into the same elements.
    Reduction,
}

/// Runs its body for all elements.
///
/// Each of `iters` is a loop. A map for each input, and then for each output, takes the
/// positions of the loops to those of the element. The arguments of [`Op::body`] are
/// these elements, and it ends with [`yields`], which has one value for each output.
///
/// # Panics
///
/// Panics if the number of maps is wrong.
#[track_caller]
pub fn generic<'m>(
    b: &Builder<'m>,
    ins: &[Value<'m>],
    outs: &[Value<'m>],
    maps: &[Map<'m>],
    iters: &[Iter],
) -> Op<'m> {
    assert!(
        maps.len() == ins.len() + outs.len(),
        "each operand needs a map"
    );

    let ctx = b.ctx();
    let maps: Vec<_> = maps.iter().map(|m| m.attr()).collect();
    let iters: Vec<_> = iters
        .iter()
        .map(|i| {
            let text = match i {
                Iter::Parallel => "#linalg.iterator_type<parallel>",
                Iter::Reduction => "#linalg.iterator_type<reduction>",
            };

            ctx.parse_attr(text).expect("the dialect defines it")
        })
        .collect();

    let op = named(
        b,
        "linalg.generic",
        ins,
        outs,
        &[
            ("indexing_maps", ctx.array(&maps)),
            ("iterator_types", ctx.array(&iters)),
        ],
    );
    let body = op.region(0).add_block(&[], b.loc());

    for v in ins.iter().chain(outs) {
        // A single number is its own element.
        let ty = v.ty();
        body.add_arg(ty.elem().unwrap_or(ty), b.loc());
    }

    op
}

/// An operation with a fixed meaning, such as `linalg.matmul`, `linalg.fill` or
/// `linalg.conv_2d`. It gets its body by itself.
pub fn named<'m>(
    b: &Builder<'m>,
    name: &str,
    ins: &[Value<'m>],
    outs: &[Value<'m>],
    attrs: &[(&str, Attr<'m>)],
) -> Op<'m> {
    let sizes = b.ctx().i32s(&[ins.len() as i32, outs.len() as i32]);
    let results: Vec<Type<'m>> = outs
        .iter()
        .map(|v| v.ty())
        .filter(|ty| ty.is_tensor())
        .collect();

    let mut op = b
        .op(name)
        .operands(ins)
        .operands(outs)
        .attr("operandSegmentSizes", sizes)
        .results(&results)
        .regions(1);

    for (name, attr) in attrs {
        op = op.attr(name, *attr);
    }

    let op = op.build();

    if name != "linalg.generic" {
        // SAFETY: the operation has an empty region.
        unsafe { mlirLinalgFillBuiltinNamedOpRegion(op.as_raw()) };
    }

    op
}

/// The position of a loop, inside of [`generic`].
pub fn index<'m>(b: &Builder<'m>, iter: usize) -> Value<'m> {
    b.op("linalg.index")
        .attr("dim", b.ctx().int(64).int(iter as i64))
        .results(&[b.ctx().index()])
        .build()
        .result(0)
}

/// Ends the body with the new elements of the outputs.
pub fn yields<'m>(b: &Builder<'m>, values: &[Value<'m>]) -> Op<'m> {
    b.op("linalg.yield").operands(values).build()
}
