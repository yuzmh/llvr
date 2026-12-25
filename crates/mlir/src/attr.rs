//! Attributes.

use llvr_core::{Result, raw::with_cstr};

use crate::{Context, Map, Type, diag::catch, sys::*};

handle! {
    /// A constant that belongs to an operation or a type, unique within its context.
    Attr, MlirAttribute
}
print!(Attr, mlirAttributePrint);

impl Context {
    /// Reads an attribute in the syntax of MLIR, such as `affine_map<(i) -> (i)>` or
    /// `#arith.fastmath<contract>`.
    ///
    /// Reading is slower than the other ways to make one. Keep what is used often.
    ///
    /// # Errors
    ///
    /// Fails if the text is not an attribute of a loaded dialect.
    pub fn parse_attr(&self, text: &str) -> Result<Attr<'_>> {
        // SAFETY: the context is valid, and a NUL follows the text.
        catch(self.as_raw(), || {
            Attr::wrap(with_cstr(text, |data| unsafe {
                let length = text.len();
                mlirAttributeParseGet(self.as_raw(), MlirStringRef { data, length })
            }))
        })
    }

    /// The attribute whose presence is all it says.
    pub fn unit(&self) -> Attr<'_> {
        // SAFETY: the context is valid.
        unsafe { Attr::from_raw(mlirUnitAttrGet(self.as_raw())) }
    }

    /// A truth value.
    pub fn bool(&self, on: bool) -> Attr<'_> {
        // SAFETY: the context is valid.
        unsafe { Attr::from_raw(mlirBoolAttrGet(self.as_raw(), on.into())) }
    }

    /// A string.
    pub fn str(&self, text: &str) -> Attr<'_> {
        // SAFETY: MLIR copies the text.
        unsafe { Attr::from_raw(mlirStringAttrGet(self.as_raw(), MlirStringRef::new(text))) }
    }

    /// A reference to a symbol, such as the name of a function.
    pub fn symbol(&self, name: &str) -> Attr<'_> {
        let name = MlirStringRef::new(name);

        // SAFETY: MLIR copies the name.
        unsafe { Attr::from_raw(mlirFlatSymbolRefAttrGet(self.as_raw(), name)) }
    }

    /// A list of attributes.
    pub fn array<'c>(&'c self, items: &[Attr<'c>]) -> Attr<'c> {
        // SAFETY: handles are their raw pointers.
        unsafe {
            Attr::from_raw(mlirArrayAttrGet(
                self.as_raw(),
                items.len() as isize,
                items.as_ptr().cast(),
            ))
        }
    }

    /// Attributes with names.
    pub fn dict<'c>(&'c self, items: &[(&str, Attr<'c>)]) -> Attr<'c> {
        let items: Vec<_> = items
            .iter()
            .map(|(name, attr)| named(self.as_raw(), name, *attr))
            .collect();

        // SAFETY: the names and attributes belong to this context.
        unsafe {
            Attr::from_raw(mlirDictionaryAttrGet(
                self.as_raw(),
                items.len() as isize,
                items.as_ptr(),
            ))
        }
    }

    /// Numbers of 32 bits, in the form `array<i32: 1, 2>`.
    pub fn i32s(&self, items: &[i32]) -> Attr<'_> {
        let len = items.len() as isize;

        // SAFETY: the pointer and length describe the numbers, which MLIR copies.
        unsafe { Attr::from_raw(mlirDenseI32ArrayGet(self.as_raw(), len, items.as_ptr())) }
    }

    /// Numbers of 64 bits, in the form `array<i64: 1, 2>`.
    pub fn i64s(&self, items: &[i64]) -> Attr<'_> {
        let len = items.len() as isize;

        // SAFETY: as for `i32s`.
        unsafe { Attr::from_raw(mlirDenseI64ArrayGet(self.as_raw(), len, items.as_ptr())) }
    }

    /// The layout of memory with a distance between the elements of each dimension.
    /// Every number may be [`DYNAMIC`](crate::DYNAMIC).
    pub fn strided(&self, offset: i64, strides: &[i64]) -> Attr<'_> {
        // SAFETY: the pointer and length describe the strides.
        unsafe {
            Attr::from_raw(mlirStridedLayoutAttrGet(
                self.as_raw(),
                offset,
                strides.len() as isize,
                strides.as_ptr(),
            ))
        }
    }
}

/// Joins an attribute with its name.
pub fn named(ctx: MlirContext, name: &str, attr: Attr<'_>) -> MlirNamedAttribute {
    // SAFETY: MLIR copies the name into its context.
    let name = unsafe { mlirIdentifierGet(ctx, MlirStringRef::new(name)) };

    MlirNamedAttribute {
        name,
        attribute: attr.as_raw(),
    }
}

/// Attributes of a type.
impl<'c> Type<'c> {
    /// An integer of this type, cut to its bits.
    ///
    /// # Panics
    ///
    /// Panics if this is neither an integer nor the index type.
    #[track_caller]
    pub fn int(self, value: i64) -> Attr<'c> {
        assert!(self.is_int() || self.is_index(), "`{self}` has no integers");

        // MLIR fills wider ones with zeros, also below zero.
        if let Some(bits @ 65..) = self.bits() {
            let mut words = vec![(value >> 63) as u64; bits.div_ceil(64) as usize];
            words[0] = value as u64;

            // SAFETY: the words have as many bits as the type.
            return unsafe {
                Attr::from_raw(mlirIntegerAttrGetFromWords(
                    self.as_raw(),
                    words.len() as u32,
                    words.as_ptr(),
                ))
            };
        }

        // SAFETY: the type has integers.
        unsafe { Attr::from_raw(mlirIntegerAttrGet(self.as_raw(), value)) }
    }

    /// A floating-point number of this type, rounded to its precision.
    ///
    /// # Panics
    ///
    /// Panics if this is no floating-point type.
    #[track_caller]
    pub fn float(self, value: f64) -> Attr<'c> {
        assert!(self.is_float(), "`{self}` has no floating-point numbers");

        // SAFETY: the type has floating-point numbers.
        unsafe { Attr::from_raw(mlirFloatAttrDoubleGet(self.raw_ctx(), self.as_raw(), value)) }
    }

    /// A vector or tensor of this type, with the same number everywhere.
    ///
    /// # Panics
    ///
    /// Panics if the size is not known, or the number has another type.
    #[track_caller]
    pub fn splat(self, value: Attr<'c>) -> Attr<'c> {
        self.expect_dense();
        assert!(
            self.elem() == value.ty() && (value.is_int() || value.is_float()),
            "`{value}` is no element of `{self}`"
        );

        // SAFETY: the shape is known, and the number has the type of its elements.
        unsafe { Attr::from_raw(mlirDenseElementsAttrSplatGet(self.as_raw(), value.raw)) }
    }

    /// A vector or tensor of this type, from its bytes in memory. Those of one element
    /// stand for all.
    ///
    /// # Panics
    ///
    /// Panics if the size is not known, or the bytes do not fit it.
    #[track_caller]
    pub fn dense(self, bytes: &[u8]) -> Attr<'c> {
        self.expect_dense();

        // SAFETY: the pointer and length describe the bytes. MLIR checks their number.
        let raw = unsafe {
            mlirDenseElementsAttrRawBufferGet(self.as_raw(), bytes.len(), bytes.as_ptr().cast())
        };

        Attr::wrap(raw).unwrap_or_else(|| panic!("{} bytes do not fit `{self}`", bytes.len()))
    }

    #[track_caller]
    fn expect_dense(self) {
        // SAFETY: the kind is checked before.
        let known = (self.is_vector() || self.is_tensor())
            && unsafe { mlirShapedTypeHasStaticShape(self.as_raw()) };

        assert!(known, "`{self}` has no known size");
    }

    /// The type as an attribute.
    pub fn attr(self) -> Attr<'c> {
        // SAFETY: the type is valid.
        unsafe { Attr::from_raw(mlirTypeAttrGet(self.as_raw())) }
    }
}

/// Contents.
impl<'c> Attr<'c> {
    /// Returns the type of a constant.
    pub fn ty(self) -> Option<Type<'c>> {
        // SAFETY: the attribute is valid.
        unsafe {
            let ty = mlirAttributeGetType(self.raw);

            // Attributes without a type answer with this one.
            (!mlirTypeIsANone(ty)).then(|| Type::from_raw(ty))
        }
    }

    fn is_int(self) -> bool {
        // SAFETY: the attribute is valid.
        unsafe { mlirAttributeIsAInteger(self.raw) }
    }

    fn is_float(self) -> bool {
        // SAFETY: the attribute is valid.
        unsafe { mlirAttributeIsAFloat(self.raw) }
    }

    /// Returns an integer of at most 64 bits. It has a sign unless its type denies it.
    pub fn as_int(self) -> Option<i64> {
        if !self.is_int() {
            return None;
        }

        // SAFETY: the attribute is an integer, and each accessor gets the type it wants.
        unsafe {
            let ty = mlirAttributeGetType(self.raw);

            if mlirIntegerAttrGetValueBitWidth(self.raw) > 64 {
                None
            } else if !mlirTypeIsAInteger(ty) || mlirIntegerTypeIsSignless(ty) {
                Some(mlirIntegerAttrGetValueInt(self.raw))
            } else if mlirIntegerTypeIsSigned(ty) {
                Some(mlirIntegerAttrGetValueSInt(self.raw))
            } else {
                mlirIntegerAttrGetValueUInt(self.raw).try_into().ok()
            }
        }
    }

    /// Returns a floating-point number.
    pub fn as_float(self) -> Option<f64> {
        // SAFETY: the kind is checked before.
        unsafe {
            self.is_float()
                .then(|| mlirFloatAttrGetValueDouble(self.raw))
        }
    }

    /// Returns a truth value.
    pub fn as_bool(self) -> Option<bool> {
        // SAFETY: the kind is checked before.
        unsafe { mlirAttributeIsABool(self.raw).then(|| mlirBoolAttrGetValue(self.raw)) }
    }

    /// Returns the text of a string, or the name of a symbol.
    pub fn as_str(self) -> Option<&'c str> {
        // SAFETY: the kind is checked before, and the context owns the text.
        unsafe {
            if mlirAttributeIsAString(self.raw) {
                Some(mlirStringAttrGetValue(self.raw).text())
            } else if mlirAttributeIsAFlatSymbolRef(self.raw) {
                Some(mlirFlatSymbolRefAttrGetValue(self.raw).text())
            } else {
                None
            }
        }
    }

    /// Returns the type that [`Type::attr`] made an attribute of.
    pub fn as_type(self) -> Option<Type<'c>> {
        // SAFETY: the kind is checked before.
        unsafe {
            mlirAttributeIsAType(self.raw).then(|| Type::from_raw(mlirTypeAttrGetValue(self.raw)))
        }
    }

    /// Returns the map that [`Map::attr`] made an attribute of.
    pub fn as_map(self) -> Option<Map<'c>> {
        // SAFETY: the kind is checked before.
        unsafe {
            mlirAttributeIsAAffineMap(self.raw)
                .then(|| Map::from_raw(mlirAffineMapAttrGetValue(self.raw)))
        }
    }

    /// Iterates over the attributes of an array. Others have none.
    pub fn items(self) -> impl ExactSizeIterator<Item = Attr<'c>> {
        // SAFETY: the kind is checked before.
        let count = unsafe {
            if mlirAttributeIsAArray(self.raw) {
                mlirArrayAttrGetNumElements(self.raw)
            } else {
                0
            }
        };

        // SAFETY: the position is below the number of attributes.
        (0..count as usize)
            .map(move |k| Self::from_raw(unsafe { mlirArrayAttrGetElement(self.raw, k as isize) }))
    }
}
