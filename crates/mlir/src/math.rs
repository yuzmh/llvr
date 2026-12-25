//! Functions of numbers: the dialect `math`.
//!
//! They work on single numbers, vectors and tensors alike.

ops! { (x)
    /// The absolute value of an integer.
    absi = "math.absi";
    /// The absolute value of a floating-point number.
    absf = "math.absf";
    /// The square root.
    sqrt = "math.sqrt";
    /// The reciprocal of the square root.
    rsqrt = "math.rsqrt";
    /// The cube root.
    cbrt = "math.cbrt";
    /// The power of e.
    exp = "math.exp";
    /// The power of 2.
    exp2 = "math.exp2";
    /// The power of e, less one.
    expm1 = "math.expm1";
    /// The logarithm to the base e.
    log = "math.log";
    /// The logarithm to the base 2.
    log2 = "math.log2";
    /// The logarithm to the base 10.
    log10 = "math.log10";
    /// The logarithm of the number plus one.
    log1p = "math.log1p";
    /// The sine.
    sin = "math.sin";
    /// The cosine.
    cos = "math.cos";
    /// The tangent.
    tan = "math.tan";
    /// The hyperbolic tangent.
    tanh = "math.tanh";
    /// The error function.
    erf = "math.erf";
    /// The largest whole number that is not above.
    floor = "math.floor";
    /// The smallest whole number that is not below.
    ceil = "math.ceil";
    /// The whole number towards zero.
    trunc = "math.trunc";
    /// The nearest whole number, away from zero in the middle.
    round = "math.round";
    /// The nearest whole number, an even one in the middle.
    roundeven = "math.roundeven";
}

ops! { (x, y)
    /// The power of two floating-point numbers.
    powf = "math.powf";
    /// The angle of the point whose height is `x`, and whose width is `y`.
    atan2 = "math.atan2";
    /// The absolute value of `x` with the sign of `y`.
    copysign = "math.copysign";
}

ops! { (x, y, z)
    /// Multiplies `x` and `y`, and adds `z`, with a single rounding.
    fma = "math.fma";
}
