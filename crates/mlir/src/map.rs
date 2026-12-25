//! Affine expressions, maps and sets.

use std::ops::{Add, Mul};

use crate::{Attr, Context, sys::*};

handle! {
    /// A sum of dimensions and symbols, multiplied, divided and shifted by constants.
    ///
    /// ```
    /// use llvr_mlir::Context;
    ///
    /// let ctx = Context::new();
    /// let (i, j) = (ctx.dim(0), ctx.dim(1));
    /// let map = ctx.map(2, 0, &[i * 4 + j, j.modulo(8)]);
    ///
    /// assert_eq!(map.to_string(), "(d0, d1) -> (d0 * 4 + d1, d1 mod 8)");
    /// ```
    Expr, MlirAffineExpr
}
print!(Expr, mlirAffineExprPrint);

handle! {
    /// A function from positions to positions, such as from the loops of an operation
    /// to the elements of an operand.
    Map, MlirAffineMap
}
print!(Map, mlirAffineMapPrint);

handle! {
    /// The positions that meet some conditions.
    Set, MlirIntegerSet
}
print!(Set, mlirIntegerSetPrint);

impl Context {
    /// A dimension of a map or set.
    pub fn dim(&self, pos: usize) -> Expr<'_> {
        // SAFETY: the context is valid.
        unsafe { Expr::from_raw(mlirAffineDimExprGet(self.as_raw(), pos as isize)) }
    }

    /// A symbol of a map or set, which does not change while the dimensions do.
    pub fn sym(&self, pos: usize) -> Expr<'_> {
        // SAFETY: the context is valid.
        unsafe { Expr::from_raw(mlirAffineSymbolExprGet(self.as_raw(), pos as isize)) }
    }

    /// A constant as an expression.
    pub fn constant(&self, value: i64) -> Expr<'_> {
        // SAFETY: the context is valid.
        unsafe { Expr::from_raw(mlirAffineConstantExprGet(self.as_raw(), value)) }
    }

    /// A map from `dims` dimensions and `syms` symbols to the results.
    ///
    /// # Panics
    ///
    /// Panics if a result uses a dimension or symbol that the map does not have.
    #[track_caller]
    pub fn map<'c>(&'c self, dims: usize, syms: usize, results: &[Expr<'c>]) -> Map<'c> {
        for expr in results {
            expr.expect_in(dims, syms);
        }

        // SAFETY: handles are their raw pointers, and MLIR does not change them.
        unsafe {
            Map::from_raw(mlirAffineMapGet(
                self.as_raw(),
                dims as isize,
                syms as isize,
                results.len() as isize,
                results.as_ptr().cast_mut().cast(),
            ))
        }
    }

    /// The map from `dims` dimensions to themselves.
    pub fn identity(&self, dims: usize) -> Map<'_> {
        // SAFETY: the context is valid.
        unsafe {
            Map::from_raw(mlirAffineMapMultiDimIdentityGet(
                self.as_raw(),
                dims as isize,
            ))
        }
    }

    /// The positions where each expression is zero, if its `equal` is set, or at least
    /// zero.
    ///
    /// # Panics
    ///
    /// Panics if there is no condition, the lengths differ, or an expression uses a
    /// dimension or symbol that the set does not have.
    #[track_caller]
    pub fn set<'c>(
        &'c self,
        dims: usize,
        syms: usize,
        exprs: &[Expr<'c>],
        equal: &[bool],
    ) -> Set<'c> {
        assert!(!exprs.is_empty(), "a set needs a condition");
        assert!(exprs.len() == equal.len(), "the lengths differ");

        for expr in exprs {
            expr.expect_in(dims, syms);
        }

        // SAFETY: handles are their raw pointers, and the lengths agree.
        unsafe {
            Set::from_raw(mlirIntegerSetGet(
                self.as_raw(),
                dims as isize,
                syms as isize,
                exprs.len() as isize,
                exprs.as_ptr().cast(),
                equal.as_ptr(),
            ))
        }
    }
}

impl<'c> Expr<'c> {
    fn number(self, value: i64) -> Self {
        // SAFETY: the context of an expression is valid.
        unsafe {
            Self::from_raw(mlirAffineConstantExprGet(
                mlirAffineExprGetContext(self.raw),
                value,
            ))
        }
    }

    #[track_caller]
    fn divisor(self, by: i64) -> Self {
        assert!(by > 0, "{by} does not divide");

        self.number(by)
    }

    /// The rest of a division by a positive number, never negative.
    #[track_caller]
    pub fn modulo(self, by: i64) -> Self {
        let by = self.divisor(by);

        // SAFETY: both expressions are valid.
        unsafe { Self::from_raw(mlirAffineModExprGet(self.raw, by.raw)) }
    }

    /// The quotient by a positive number, rounded down.
    #[track_caller]
    pub fn floor_div(self, by: i64) -> Self {
        let by = self.divisor(by);

        // SAFETY: both expressions are valid.
        unsafe { Self::from_raw(mlirAffineFloorDivExprGet(self.raw, by.raw)) }
    }

    /// The quotient by a positive number, rounded up.
    #[track_caller]
    pub fn ceil_div(self, by: i64) -> Self {
        let by = self.divisor(by);

        // SAFETY: both expressions are valid.
        unsafe { Self::from_raw(mlirAffineCeilDivExprGet(self.raw, by.raw)) }
    }

    /// Checks that a map or set has everything that the expression uses.
    #[track_caller]
    fn expect_in(self, dims: usize, syms: usize) {
        // SAFETY: the kind is checked before each accessor.
        unsafe {
            if mlirAffineExprIsADim(self.raw) {
                let pos = mlirAffineDimExprGetPosition(self.raw);
                assert!((pos as usize) < dims, "there is no dimension {pos}");
            } else if mlirAffineExprIsASymbol(self.raw) {
                let pos = mlirAffineSymbolExprGetPosition(self.raw);
                assert!((pos as usize) < syms, "there is no symbol {pos}");
            } else if mlirAffineExprIsABinary(self.raw) {
                Self::from_raw(mlirAffineBinaryOpExprGetLHS(self.raw)).expect_in(dims, syms);
                Self::from_raw(mlirAffineBinaryOpExprGetRHS(self.raw)).expect_in(dims, syms);
            }
        }
    }
}

impl Add for Expr<'_> {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        // SAFETY: both expressions are valid.
        unsafe { Self::from_raw(mlirAffineAddExprGet(self.raw, other.raw)) }
    }
}

impl Add<i64> for Expr<'_> {
    type Output = Self;

    fn add(self, other: i64) -> Self {
        self + self.number(other)
    }
}

impl Mul<i64> for Expr<'_> {
    type Output = Self;

    fn mul(self, other: i64) -> Self {
        // SAFETY: both expressions are valid, and one is constant.
        unsafe { Self::from_raw(mlirAffineMulExprGet(self.raw, self.number(other).raw)) }
    }
}

impl<'c> Map<'c> {
    /// The map as an attribute.
    pub fn attr(self) -> Attr<'c> {
        // SAFETY: the map is valid.
        unsafe { Attr::from_raw(mlirAffineMapAttrGet(self.raw)) }
    }

    /// Returns the number of dimensions.
    pub fn dims(self) -> usize {
        // SAFETY: the map is valid.
        unsafe { mlirAffineMapGetNumDims(self.raw) as usize }
    }

    /// Returns the number of symbols.
    pub fn syms(self) -> usize {
        // SAFETY: the map is valid.
        unsafe { mlirAffineMapGetNumSymbols(self.raw) as usize }
    }

    /// Iterates over the results.
    pub fn results(self) -> impl ExactSizeIterator<Item = Expr<'c>> {
        // SAFETY: the map is valid.
        let count = unsafe { mlirAffineMapGetNumResults(self.raw) };

        // SAFETY: the position is below the number of results.
        (0..count as usize)
            .map(move |k| Expr::from_raw(unsafe { mlirAffineMapGetResult(self.raw, k as isize) }))
    }
}

impl<'c> Set<'c> {
    /// The set as an attribute.
    pub fn attr(self) -> Attr<'c> {
        // SAFETY: the set is valid.
        unsafe { Attr::from_raw(mlirIntegerSetAttrGet(self.raw)) }
    }
}
