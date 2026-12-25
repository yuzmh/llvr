//! Types.

use llvr_core::{Result, raw::with_cstr};

use crate::{Attr, Context, diag::catch, sys::*};

/// The size of a dimension that is only known when the program runs.
pub const DYNAMIC: i64 = i64::MIN;

handle! {
    /// A type, unique within its context.
    Type, MlirType
}
print!(Type, mlirTypePrint);

macro_rules! types {
    ($($(#[$doc:meta])* $name:ident = $f:ident;)*) => {
        impl Context {
            $(
                $(#[$doc])*
                pub fn $name(&self) -> Type<'_> {
                    // SAFETY: the result is a type of this context.
                    unsafe { Type::from_raw($f(self.as_raw())) }
                }
            )*
        }
    };
}

types! {
    /// The type of sizes and positions in memory.
    index = mlirIndexTypeGet;
    /// The type without values.
    none = mlirNoneTypeGet;
    /// The IEEE half precision type.
    f16 = mlirF16TypeGet;
    /// The brain floating-point type.
    bf16 = mlirBF16TypeGet;
    /// The TensorFloat type of 19 bits.
    tf32 = mlirTF32TypeGet;
    /// The IEEE single precision type.
    f32 = mlirF32TypeGet;
    /// The IEEE double precision type.
    f64 = mlirF64TypeGet;
    /// The type `f4E2M1FN`.
    f4e2m1fn = mlirFloat4E2M1FNTypeGet;
    /// The type `f6E2M3FN`.
    f6e2m3fn = mlirFloat6E2M3FNTypeGet;
    /// The type `f6E3M2FN`.
    f6e3m2fn = mlirFloat6E3M2FNTypeGet;
    /// The type `f8E3M4`.
    f8e3m4 = mlirFloat8E3M4TypeGet;
    /// The type `f8E4M3`.
    f8e4m3 = mlirFloat8E4M3TypeGet;
    /// The type `f8E4M3FN`.
    f8e4m3fn = mlirFloat8E4M3FNTypeGet;
    /// The type `f8E4M3FNUZ`.
    f8e4m3fnuz = mlirFloat8E4M3FNUZTypeGet;
    /// The type `f8E4M3B11FNUZ`.
    f8e4m3b11fnuz = mlirFloat8E4M3B11FNUZTypeGet;
    /// The type `f8E5M2`.
    f8e5m2 = mlirFloat8E5M2TypeGet;
    /// The type `f8E5M2FNUZ`.
    f8e5m2fnuz = mlirFloat8E5M2FNUZTypeGet;
    /// The type `f8E8M0FNU`.
    f8e8m0fnu = mlirFloat8E8M0FNUTypeGet;
}

impl Context {
    /// An integer type of `bits` bits, below 2^24. It has no sign, as in LLVM.
    ///
    /// Few operations take the types with a sign, such as `si32`, which only
    /// [`Context::parse_type`] makes.
    #[track_caller]
    pub fn int(&self, bits: u32) -> Type<'_> {
        assert!(bits < 1 << 24, "invalid integer width {bits}");

        // SAFETY: the width is valid.
        unsafe { Type::from_raw(mlirIntegerTypeGet(self.as_raw(), bits)) }
    }

    /// The type of a function.
    pub fn func<'c>(&'c self, inputs: &[Type<'c>], results: &[Type<'c>]) -> Type<'c> {
        // SAFETY: handles are their raw pointers.
        unsafe {
            Type::from_raw(mlirFunctionTypeGet(
                self.as_raw(),
                inputs.len() as isize,
                inputs.as_ptr().cast(),
                results.len() as isize,
                results.as_ptr().cast(),
            ))
        }
    }

    /// Reads a type in the syntax of MLIR.
    ///
    /// # Errors
    ///
    /// Fails if the text is not a type of a loaded dialect.
    pub fn parse_type(&self, text: &str) -> Result<Type<'_>> {
        // SAFETY: the context is valid, and a NUL follows the text.
        catch(self.as_raw(), || {
            Type::wrap(with_cstr(text, |data| unsafe {
                let length = text.len();
                mlirTypeParseGet(self.as_raw(), MlirStringRef { data, length })
            }))
        })
    }
}

/// Types made of others.
impl<'c> Type<'c> {
    /// Any location of the context, which the checks of MLIR want.
    fn unknown(self) -> MlirLocation {
        // SAFETY: the context of a type is valid.
        unsafe { mlirLocationUnknownGet(mlirTypeGetContext(self.raw)) }
    }

    /// A vector of numbers of this type.
    ///
    /// # Panics
    ///
    /// Panics if the type cannot be in a vector, or a dimension is not positive.
    #[track_caller]
    pub fn vector(self, shape: &[i64]) -> Self {
        // SAFETY: the pointer and length describe the shape, which MLIR checks.
        let raw = unsafe {
            mlirVectorTypeGetChecked(
                self.unknown(),
                shape.len() as isize,
                shape.as_ptr(),
                self.raw,
            )
        };

        Self::wrap(raw).unwrap_or_else(|| panic!("no vector of {shape:?} times `{self}`"))
    }

    /// A tensor. Its dimensions may be [`DYNAMIC`].
    ///
    /// # Panics
    ///
    /// Panics if the type cannot be in a tensor.
    #[track_caller]
    pub fn tensor(self, shape: &[i64]) -> Self {
        // SAFETY: as for `vector`. A null attribute means no encoding.
        let raw = unsafe {
            mlirRankedTensorTypeGetChecked(
                self.unknown(),
                shape.len() as isize,
                shape.as_ptr(),
                self.raw,
                mlirAttributeGetNull(),
            )
        };

        Self::wrap(raw).unwrap_or_else(|| panic!("no tensor of {shape:?} times `{self}`"))
    }

    /// A reference to memory. Its dimensions may be [`DYNAMIC`].
    ///
    /// The layout is an affine map or [`Context::strided`], and none means that rows
    /// follow each other. The space is an integer or an attribute of a dialect.
    ///
    /// # Panics
    ///
    /// Panics if the type cannot be in memory, or the layout does not fit the shape.
    #[track_caller]
    pub fn memref(self, shape: &[i64], layout: Option<Attr<'c>>, space: Option<Attr<'c>>) -> Self {
        // SAFETY: as for `vector`. Null attributes mean the default.
        let raw = unsafe {
            let null = mlirAttributeGetNull();

            mlirMemRefTypeGetChecked(
                self.unknown(),
                self.raw,
                shape.len() as isize,
                shape.as_ptr(),
                layout.map_or(null, Attr::as_raw),
                space.map_or(null, Attr::as_raw),
            )
        };

        Self::wrap(raw).unwrap_or_else(|| panic!("no memory of {shape:?} times `{self}`"))
    }
}

macro_rules! kinds {
    ($($(#[$doc:meta])* $name:ident = $f:ident;)*) => {
        impl Type<'_> {
            $(
                $(#[$doc])*
                pub fn $name(self) -> bool {
                    // SAFETY: the type is valid.
                    unsafe { $f(self.raw) }
                }
            )*
        }
    };
}

kinds! {
    /// Reports whether this is an integer type.
    is_int = mlirTypeIsAInteger;
    /// Reports whether this is the index type.
    is_index = mlirTypeIsAIndex;
    /// Reports whether this is a floating-point type.
    is_float = mlirTypeIsAFloat;
    /// Reports whether this is a vector.
    is_vector = mlirTypeIsAVector;
    /// Reports whether this is a tensor.
    is_tensor = mlirTypeIsATensor;
    /// Reports whether this is a reference to memory with a rank.
    is_memref = mlirTypeIsAMemRef;
    /// Reports whether this is the type of a function.
    is_func = mlirTypeIsAFunction;
}

/// Parts of a type.
impl<'c> Type<'c> {
    /// Returns the raw context.
    pub fn raw_ctx(self) -> MlirContext {
        // SAFETY: the type is valid.
        unsafe { mlirTypeGetContext(self.raw) }
    }

    /// Returns the bits of an integer or floating-point type.
    pub fn bits(self) -> Option<u32> {
        // SAFETY: the kind is checked before.
        unsafe {
            if self.is_int() {
                Some(mlirIntegerTypeGetWidth(self.raw))
            } else if self.is_float() {
                Some(mlirFloatTypeGetWidth(self.raw))
            } else {
                None
            }
        }
    }

    /// Returns what a vector, tensor or memory consists of.
    pub fn elem(self) -> Option<Self> {
        // SAFETY: the kind is checked before.
        unsafe {
            mlirTypeIsAShaped(self.raw)
                .then(|| Self::from_raw(mlirShapedTypeGetElementType(self.raw)))
        }
    }

    /// Iterates over the dimensions of a vector, tensor or memory. Other types, and
    /// those without a rank, have none.
    pub fn dims(self) -> impl ExactSizeIterator<Item = i64> {
        // SAFETY: the kind is checked before.
        let rank = unsafe {
            if mlirTypeIsAShaped(self.raw) && mlirShapedTypeHasRank(self.raw) {
                mlirShapedTypeGetRank(self.raw)
            } else {
                0
            }
        };

        // SAFETY: the position is below the rank.
        (0..rank as usize).map(move |k| unsafe { mlirShapedTypeGetDimSize(self.raw, k as isize) })
    }

    /// Returns the space of memory, unless it is the default.
    pub fn space(self) -> Option<Attr<'c>> {
        if !self.is_memref() {
            return None;
        }

        // SAFETY: the type is a reference to memory.
        unsafe { Attr::wrap(mlirMemRefTypeGetMemorySpace(self.raw)) }
    }

    /// Iterates over the inputs of a function. Other types have none.
    pub fn inputs(self) -> impl ExactSizeIterator<Item = Type<'c>> {
        // SAFETY: the kind is checked before.
        let count = unsafe {
            if self.is_func() {
                mlirFunctionTypeGetNumInputs(self.raw)
            } else {
                0
            }
        };

        // SAFETY: the position is below the number of inputs.
        (0..count as usize)
            .map(move |k| Self::from_raw(unsafe { mlirFunctionTypeGetInput(self.raw, k as isize) }))
    }

    /// Iterates over the results of a function. Other types have none.
    pub fn results(self) -> impl ExactSizeIterator<Item = Type<'c>> {
        // SAFETY: the kind is checked before.
        let count = unsafe {
            if self.is_func() {
                mlirFunctionTypeGetNumResults(self.raw)
            } else {
                0
            }
        };

        // SAFETY: the position is below the number of results.
        (0..count as usize).map(move |k| {
            Self::from_raw(unsafe { mlirFunctionTypeGetResult(self.raw, k as isize) })
        })
    }
}
