//! Tensors as values: the dialect `tensor`.

use crate::{Builder, DYNAMIC, Type, Value};

/// A tensor without contents, for the results of an operation of `linalg`.
///
/// `sizes` are those of the dynamic dimensions.
///
/// # Panics
///
/// Panics if their number is wrong.
#[track_caller]
pub fn empty<'m>(b: &Builder<'m>, ty: Type<'m>, sizes: &[Value<'m>]) -> Value<'m> {
    let count = ty.dims().filter(|d| *d == DYNAMIC).count();
    assert!(sizes.len() == count, "`{ty}` needs {count} sizes");

    b.op("tensor.empty")
        .operands(sizes)
        .results(&[ty])
        .build()
        .result(0)
}

/// The size of a dimension.
pub fn dim<'m>(b: &Builder<'m>, tensor: Value<'m>, pos: Value<'m>) -> Value<'m> {
    b.op("tensor.dim")
        .operands(&[tensor, pos])
        .results(&[b.ctx().index()])
        .build()
        .result(0)
}

/// Reads an element.
///
/// # Panics
///
/// Panics if `tensor` is none.
#[track_caller]
pub fn extract<'m>(b: &Builder<'m>, tensor: Value<'m>, at: &[Value<'m>]) -> Value<'m> {
    let elem = tensor.ty().elem().expect("the operand is a tensor");

    b.op("tensor.extract")
        .operands(&[tensor])
        .operands(at)
        .results(&[elem])
        .build()
        .result(0)
}

/// The tensor with another element.
pub fn insert<'m>(
    b: &Builder<'m>,
    value: Value<'m>,
    tensor: Value<'m>,
    at: &[Value<'m>],
) -> Value<'m> {
    b.op("tensor.insert")
        .operands(&[value, tensor])
        .operands(at)
        .results(&[tensor.ty()])
        .build()
        .result(0)
}

/// The same tensor with sizes that are more or less known.
pub fn cast<'m>(b: &Builder<'m>, tensor: Value<'m>, to: Type<'m>) -> Value<'m> {
    b.op("tensor.cast")
        .operands(&[tensor])
        .results(&[to])
        .build()
        .result(0)
}
