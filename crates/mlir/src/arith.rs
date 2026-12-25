//! Numbers: the dialect `arith`.
//!
//! The functions work on single numbers, vectors and tensors alike. Attributes that
//! change them, such as `fastmath`, are set on the operation afterwards:
//!
//! ```
//! # use llvr_mlir::{Builder, Context, Module, arith};
//! # let ctx = Context::new();
//! # let module = Module::new(&ctx);
//! # let b = Builder::new(&module);
//! let x = arith::constant(&b, ctx.f32().float(2.0));
//! let y = arith::mulf(&b, x, x);
//! y.def().unwrap().set_attr("fastmath", ctx.parse_attr("#arith.fastmath<contract>")?);
//! # Ok::<_, llvr_core::Error>(())
//! ```

use llvr_core::{FloatPred, IntPred};

use crate::{Attr, Builder, Type, Value};

/// A number, or a vector or tensor of them.
///
/// # Panics
///
/// Panics if the attribute has no type.
#[track_caller]
pub fn constant<'m>(b: &Builder<'m>, value: Attr<'m>) -> Value<'m> {
    let ty = value.ty().expect("a constant has a type");

    b.op("arith.constant")
        .attr("value", value)
        .results(&[ty])
        .build()
        .result(0)
}

ops! { (x, y)
    /// Adds integers.
    addi = "arith.addi";
    /// Subtracts integers.
    subi = "arith.subi";
    /// Multiplies integers.
    muli = "arith.muli";
    /// Divides integers with a sign, towards zero.
    divsi = "arith.divsi";
    /// Divides integers without a sign.
    divui = "arith.divui";
    /// The rest of [`divsi`].
    remsi = "arith.remsi";
    /// The rest of [`divui`].
    remui = "arith.remui";
    /// The smaller integer with a sign.
    minsi = "arith.minsi";
    /// The smaller integer without a sign.
    minui = "arith.minui";
    /// The larger integer with a sign.
    maxsi = "arith.maxsi";
    /// The larger integer without a sign.
    maxui = "arith.maxui";
    /// The bits that both have.
    andi = "arith.andi";
    /// The bits that one has.
    ori = "arith.ori";
    /// The bits that only one has.
    xori = "arith.xori";
    /// Shifts to the left.
    shli = "arith.shli";
    /// Shifts to the right, and keeps the sign.
    shrsi = "arith.shrsi";
    /// Shifts to the right, and fills with zeros.
    shrui = "arith.shrui";
    /// Adds floating-point numbers.
    addf = "arith.addf";
    /// Subtracts floating-point numbers.
    subf = "arith.subf";
    /// Multiplies floating-point numbers.
    mulf = "arith.mulf";
    /// Divides floating-point numbers.
    divf = "arith.divf";
    /// The rest of a division, with the sign of the dividend.
    remf = "arith.remf";
    /// The smaller number, or NaN if one is.
    minimumf = "arith.minimumf";
    /// The larger number, or NaN if one is.
    maximumf = "arith.maximumf";
    /// The smaller number, or the other one if one is NaN.
    minnumf = "arith.minnumf";
    /// The larger number, or the other one if one is NaN.
    maxnumf = "arith.maxnumf";
}

ops! { (x)
    /// Changes the sign of a floating-point number.
    negf = "arith.negf";
}

macro_rules! casts {
    ($($(#[$doc:meta])* $name:ident = $op:literal;)*) => {
        $(
            $(#[$doc])*
            pub fn $name<'m>(b: &Builder<'m>, x: Value<'m>, to: Type<'m>) -> Value<'m> {
                b.op($op).operands(&[x]).results(&[to]).build().result(0)
            }
        )*
    };
}

casts! {
    /// Makes an integer wider, and keeps the sign.
    extsi = "arith.extsi";
    /// Makes an integer wider, and fills with zeros.
    extui = "arith.extui";
    /// Makes an integer narrower.
    trunci = "arith.trunci";
    /// Makes a floating-point type wider.
    extf = "arith.extf";
    /// Makes a floating-point type narrower.
    truncf = "arith.truncf";
    /// Converts an integer with a sign to a floating-point number.
    sitofp = "arith.sitofp";
    /// Converts an integer without a sign to a floating-point number.
    uitofp = "arith.uitofp";
    /// Converts a floating-point number to an integer with a sign.
    fptosi = "arith.fptosi";
    /// Converts a floating-point number to an integer without a sign.
    fptoui = "arith.fptoui";
    /// Converts between an integer with a sign and an index.
    index_cast = "arith.index_cast";
    /// Converts between an integer without a sign and an index.
    index_castui = "arith.index_castui";
    /// Reads the bits as another type of the same size.
    bitcast = "arith.bitcast";
}

/// The type of a comparison: a truth value for each element.
fn truth<'m>(b: &Builder<'m>, ty: Type<'m>) -> Type<'m> {
    let bool = b.ctx().int(1);

    if ty.elem().is_none() {
        return bool;
    }

    let dims: Vec<_> = ty.dims().collect();

    if ty.is_vector() {
        bool.vector(&dims)
    } else {
        bool.tensor(&dims)
    }
}

fn compare<'m>(b: &Builder<'m>, op: &str, pred: i64, x: Value<'m>, y: Value<'m>) -> Value<'m> {
    b.op(op)
        .attr("predicate", b.ctx().int(64).int(pred))
        .operands(&[x, y])
        .results(&[truth(b, x.ty())])
        .build()
        .result(0)
}

/// Compares integers.
pub fn cmpi<'m>(b: &Builder<'m>, pred: IntPred, x: Value<'m>, y: Value<'m>) -> Value<'m> {
    let pred = match pred {
        IntPred::Eq => 0,
        IntPred::Ne => 1,
        IntPred::Slt => 2,
        IntPred::Sle => 3,
        IntPred::Sgt => 4,
        IntPred::Sge => 5,
        IntPred::Ult => 6,
        IntPred::Ule => 7,
        IntPred::Ugt => 8,
        IntPred::Uge => 9,
    };

    compare(b, "arith.cmpi", pred, x, y)
}

/// Compares floating-point numbers.
pub fn cmpf<'m>(b: &Builder<'m>, pred: FloatPred, x: Value<'m>, y: Value<'m>) -> Value<'m> {
    let pred = match pred {
        FloatPred::False => 0,
        FloatPred::Oeq => 1,
        FloatPred::Ogt => 2,
        FloatPred::Oge => 3,
        FloatPred::Olt => 4,
        FloatPred::Ole => 5,
        FloatPred::One => 6,
        FloatPred::Ord => 7,
        FloatPred::Ueq => 8,
        FloatPred::Ugt => 9,
        FloatPred::Uge => 10,
        FloatPred::Ult => 11,
        FloatPred::Ule => 12,
        FloatPred::Une => 13,
        FloatPred::Uno => 14,
        FloatPred::True => 15,
    };

    compare(b, "arith.cmpf", pred, x, y)
}

/// Chooses `x` where the condition holds, and else `y`.
pub fn select<'m>(b: &Builder<'m>, cond: Value<'m>, x: Value<'m>, y: Value<'m>) -> Value<'m> {
    b.op("arith.select")
        .operands(&[cond, x, y])
        .results(&[x.ty()])
        .build()
        .result(0)
}
