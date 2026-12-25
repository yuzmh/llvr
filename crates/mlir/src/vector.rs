//! Vectors: the dialect `vector`.

use crate::{Builder, Op, Type, Value};

/// Reads a vector from memory, whose elements follow each other.
pub fn load<'m>(b: &Builder<'m>, ty: Type<'m>, mem: Value<'m>, at: &[Value<'m>]) -> Value<'m> {
    b.op("vector.load")
        .operands(&[mem])
        .operands(at)
        .results(&[ty])
        .build()
        .result(0)
}

/// Writes a vector to memory.
pub fn store<'m>(b: &Builder<'m>, value: Value<'m>, mem: Value<'m>, at: &[Value<'m>]) -> Op<'m> {
    b.op("vector.store")
        .operands(&[value, mem])
        .operands(at)
        .build()
}

/// Repeats a number or a smaller vector.
pub fn broadcast<'m>(b: &Builder<'m>, value: Value<'m>, to: Type<'m>) -> Value<'m> {
    b.op("vector.broadcast")
        .operands(&[value])
        .results(&[to])
        .build()
        .result(0)
}

ops! { (x, y, z)
    /// Multiplies `x` and `y`, and adds `z`. LLVM chooses whether it rounds in between.
    fma = "vector.fma";
}

/// How the elements of a vector combine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The sum.
    Add,
    /// The product.
    Mul,
    /// The smallest integer with a sign.
    Minsi,
    /// The smallest integer without a sign.
    Minui,
    /// The largest integer with a sign.
    Maxsi,
    /// The largest integer without a sign.
    Maxui,
    /// The smallest number, or NaN if one is.
    Minimumf,
    /// The largest number, or NaN if one is.
    Maximumf,
    /// The smallest number that is not NaN.
    Minnumf,
    /// The largest number that is not NaN.
    Maxnumf,
    /// The bits that all have.
    And,
    /// The bits that one has.
    Or,
    /// The bits that an odd number has.
    Xor,
}

/// Combines the elements of a vector with one dimension into a number.
///
/// # Panics
///
/// Panics if `value` is no vector.
#[track_caller]
pub fn reduction<'m>(b: &Builder<'m>, kind: Kind, value: Value<'m>) -> Value<'m> {
    let elem = value.ty().elem().expect("the operand is a vector");
    let kind = format!("#vector.kind<{}>", format!("{kind:?}").to_lowercase());
    let kind = b.ctx().parse_attr(&kind).expect("the dialect defines it");

    b.op("vector.reduction")
        .operands(&[value])
        .attr("kind", kind)
        .results(&[elem])
        .build()
        .result(0)
}

/// Reads the element, or the vector of the remaining dimensions, at a fixed position.
///
/// # Panics
///
/// Panics if `value` is no vector, or has fewer dimensions.
#[track_caller]
pub fn extract<'m>(b: &Builder<'m>, value: Value<'m>, at: &[i64]) -> Value<'m> {
    let ty = value.ty();
    let elem = ty.elem().expect("the operand is a vector");
    let rest: Vec<_> = ty.dims().skip(at.len()).collect();
    assert!(at.len() <= ty.dims().len(), "`{ty}` has no {at:?}");

    let ty = if rest.is_empty() {
        elem
    } else {
        elem.vector(&rest)
    };

    b.op("vector.extract")
        .operands(&[value])
        .attr("static_position", b.ctx().i64s(at))
        .results(&[ty])
        .build()
        .result(0)
}

/// The vector with another element at a fixed position.
pub fn insert<'m>(b: &Builder<'m>, value: Value<'m>, into: Value<'m>, at: &[i64]) -> Value<'m> {
    b.op("vector.insert")
        .operands(&[value, into])
        .attr("static_position", b.ctx().i64s(at))
        .results(&[into.ty()])
        .build()
        .result(0)
}
