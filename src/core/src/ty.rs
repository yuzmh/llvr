//! Types.

use std::collections::HashSet;
use std::ffi::{c_int, c_uint};
use std::fmt;
use std::marker::PhantomData;

use llvm_sys::core::*;
use llvm_sys::prelude::*;

use crate::ctx::Context;
use crate::error::{Message, ctext};
use crate::fix::LLVMConstByteOfStringAndSize;
use crate::kind::TypeKind;
use crate::val::Value;

/// A type owned by a context.
///
/// Types are uniqued, so equality is pointer equality and also implies that
/// both types belong to the same context. They live as long as the context.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Type<'c> {
    raw: LLVMTypeRef,
    life: PhantomData<&'c Context>,
}

impl<'c> Type<'c> {
    /// Wraps a raw type.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid type whose context outlives the inferred lifetime.
    pub unsafe fn from_raw(raw: LLVMTypeRef) -> Self {
        debug_assert!(!raw.is_null());

        Self {
            raw,
            life: PhantomData,
        }
    }

    /// Returns the raw type.
    pub fn as_raw(self) -> LLVMTypeRef {
        self.raw
    }

    /// Wraps a raw type that may be null.
    ///
    /// # Safety
    ///
    /// As for [`Type::from_raw`] if `raw` is not null.
    pub(crate) unsafe fn wrap(raw: LLVMTypeRef) -> Option<Self> {
        (!raw.is_null()).then_some(Self {
            raw,
            life: PhantomData,
        })
    }

    /// Reinterprets a slice for calls that take a mutable pointer but only read.
    pub(crate) fn raw_slice(tys: &[Self]) -> *mut LLVMTypeRef {
        tys.as_ptr().cast_mut().cast()
    }

    #[track_caller]
    pub(crate) fn expect_ctx(self, ctx: LLVMContextRef) {
        // SAFETY: the type is valid.
        let own = unsafe { LLVMGetTypeContext(self.raw) };

        assert!(own == ctx, "type `{self}` belongs to another context");
    }

    #[track_caller]
    pub(crate) fn expect_elem(self, ctx: LLVMContextRef) {
        self.expect_ctx(ctx);

        assert!(
            !matches!(
                self.kind(),
                TypeKind::Void
                    | TypeKind::Label
                    | TypeKind::Metadata
                    | TypeKind::Function
                    | TypeKind::Token
            ),
            "type `{self}` cannot be a member"
        );
    }

    #[track_caller]
    fn expect(self, kind: TypeKind) {
        assert!(
            self.kind() == kind,
            "expected a {kind:?} type, got `{self}`"
        );
    }

    /// Returns the raw context that owns the type.
    pub fn raw_ctx(self) -> LLVMContextRef {
        // SAFETY: the type is valid.
        unsafe { LLVMGetTypeContext(self.raw) }
    }

    /// Returns the kind.
    #[inline]
    pub fn kind(self) -> TypeKind {
        // SAFETY: the type is valid.
        unsafe { LLVMGetTypeKind(self.raw).into() }
    }

    /// Reports whether values of the type have a size.
    pub fn is_sized(self) -> bool {
        // SAFETY: the type is valid.
        unsafe { LLVMTypeIsSized(self.raw) != 0 }
    }

    /// Reports whether this is an integer type.
    #[inline]
    pub fn is_int(self) -> bool {
        self.kind() == TypeKind::Integer
    }

    /// Reports whether this is a floating-point type.
    pub fn is_float(self) -> bool {
        use TypeKind::*;

        matches!(
            self.kind(),
            Half | BFloat | Float | Double | X86Fp80 | Fp128 | PpcFp128
        )
    }

    /// Reports whether this is a pointer type.
    pub fn is_ptr(self) -> bool {
        self.kind() == TypeKind::Pointer
    }

    /// Reports whether this is a fixed or scalable vector type.
    pub fn is_vector(self) -> bool {
        matches!(self.kind(), TypeKind::Vector | TypeKind::ScalableVector)
    }

    /// Returns the element type of a vector, or the type itself.
    pub fn scalar(self) -> Self {
        if self.is_vector() {
            // SAFETY: vectors have an element type of the same context.
            unsafe { Self::from_raw(LLVMGetElementType(self.raw)) }
        } else {
            self
        }
    }

    /// Creates a function type returning this type.
    #[track_caller]
    pub fn func(self, params: &[Type<'c>], variadic: bool) -> Type<'c> {
        let ctx = self.raw_ctx();

        assert!(
            !matches!(
                self.kind(),
                TypeKind::Function | TypeKind::Label | TypeKind::Metadata
            ),
            "a function cannot return `{self}`"
        );

        for ty in params {
            ty.expect_ctx(ctx);
            assert!(
                !matches!(ty.kind(), TypeKind::Void | TypeKind::Function),
                "`{ty}` cannot be a parameter"
            );
        }

        // SAFETY: the signature is valid and within one context.
        unsafe {
            Self::from_raw(LLVMFunctionType(
                self.raw,
                Self::raw_slice(params),
                params.len() as c_uint,
                variadic as c_int,
            ))
        }
    }

    /// Creates an array type.
    #[track_caller]
    pub fn array(self, len: u64) -> Type<'c> {
        self.expect_elem(self.raw_ctx());

        // SAFETY: the element type is valid.
        unsafe { Self::from_raw(LLVMArrayType2(self.raw, len)) }
    }

    /// Creates a fixed vector type.
    #[track_caller]
    pub fn vector(self, len: u32) -> Type<'c> {
        self.expect_lane(len);

        // SAFETY: the element type and length are valid.
        unsafe { Self::from_raw(LLVMVectorType(self.raw, len)) }
    }

    /// Creates a scalable vector type with a minimum length.
    #[track_caller]
    pub fn scalable(self, len: u32) -> Type<'c> {
        self.expect_lane(len);

        // SAFETY: the element type and length are valid.
        unsafe { Self::from_raw(LLVMScalableVectorType(self.raw, len)) }
    }

    #[track_caller]
    fn expect_lane(self, len: u32) {
        let valid = self.is_int()
            || self.is_float()
            || self.is_ptr()
            || matches!(self.kind(), TypeKind::Byte | TypeKind::TargetExt);

        assert!(valid && len > 0, "invalid vector of {len} `{self}`");
    }

    /// Returns the width of an integer or byte type.
    #[track_caller]
    pub fn bits(self) -> u32 {
        if self.kind() == TypeKind::Byte {
            // SAFETY: this is a byte type.
            return unsafe { LLVMGetByteTypeWidth(self.raw) };
        }

        self.expect(TypeKind::Integer);

        // SAFETY: this is an integer type.
        unsafe { LLVMGetIntTypeWidth(self.raw) }
    }

    /// Returns the length of an array or vector, or the member count of a struct.
    #[track_caller]
    pub fn len(self) -> u64 {
        // SAFETY: each accessor matches the kind.
        unsafe {
            match self.kind() {
                TypeKind::Array => LLVMGetArrayLength2(self.raw),
                TypeKind::Vector | TypeKind::ScalableVector => LLVMGetVectorSize(self.raw).into(),
                TypeKind::Struct => LLVMCountStructElementTypes(self.raw).into(),
                _ => panic!("`{self}` has no length"),
            }
        }
    }

    /// Reports whether an aggregate has no elements.
    #[track_caller]
    pub fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// Returns the element type of an array or vector.
    #[track_caller]
    pub fn elem(self) -> Type<'c> {
        assert!(
            self.is_vector() || self.kind() == TypeKind::Array,
            "`{self}` has no element type"
        );

        // SAFETY: arrays and vectors have an element type.
        unsafe { Self::from_raw(LLVMGetElementType(self.raw)) }
    }

    /// Returns every type directly contained in this one.
    pub fn subtypes(self) -> Vec<Type<'c>> {
        // SAFETY: the buffer has the length LLVM writes, which is initialized.
        unsafe {
            fill(LLVMGetNumContainedTypes(self.raw), |p| {
                LLVMGetSubtypes(self.raw, p)
            })
        }
    }

    /// Returns the return type of a function type.
    #[track_caller]
    pub fn ret(self) -> Type<'c> {
        self.expect(TypeKind::Function);

        // SAFETY: this is a function type.
        unsafe { Self::from_raw(LLVMGetReturnType(self.raw)) }
    }

    /// Returns the number of parameters of a function type.
    #[track_caller]
    pub fn param_count(self) -> u32 {
        self.expect(TypeKind::Function);

        // SAFETY: this is a function type.
        unsafe { LLVMCountParamTypes(self.raw) }
    }

    /// Returns the parameters of a function type.
    #[track_caller]
    pub fn params(self) -> Vec<Type<'c>> {
        // SAFETY: the buffer has the length LLVM writes, which is initialized.
        unsafe { fill(self.param_count(), |p| LLVMGetParamTypes(self.raw, p)) }
    }

    /// Reports whether a function type is variadic.
    #[track_caller]
    pub fn is_variadic(self) -> bool {
        self.expect(TypeKind::Function);

        // SAFETY: this is a function type.
        unsafe { LLVMIsFunctionVarArg(self.raw) != 0 }
    }

    /// Returns the address space of a pointer type.
    #[track_caller]
    pub fn space(self) -> u32 {
        self.expect(TypeKind::Pointer);

        // SAFETY: this is a pointer type.
        unsafe { LLVMGetPointerAddressSpace(self.raw) }
    }

    /// Reports whether a pointer type is opaque, which holds for all of them.
    #[track_caller]
    pub fn is_opaque_ptr(self) -> bool {
        self.expect(TypeKind::Pointer);

        // SAFETY: this is a pointer type.
        unsafe { LLVMPointerTypeIsOpaque(self.raw) != 0 }
    }

    /// Sets the body of a named struct that has none.
    ///
    /// # Panics
    ///
    /// Panics if this is not an opaque struct, or if the body would contain it.
    #[track_caller]
    pub fn set_body(self, elems: &[Type<'c>], packed: bool) {
        assert!(self.is_opaque(), "`{self}` already has a body");

        for ty in elems {
            ty.expect_elem(self.raw_ctx());
        }

        assert!(!self.is_in(elems), "a struct cannot contain itself");

        // SAFETY: this is an opaque struct, and the elements are valid members.
        unsafe {
            LLVMStructSetBody(
                self.raw,
                Self::raw_slice(elems),
                elems.len() as c_uint,
                packed as c_int,
            )
        }
    }

    /// Reports whether one of the types is or contains this one.
    fn is_in(self, types: &[Type<'c>]) -> bool {
        let mut todo = types.to_vec();
        let mut seen = HashSet::new();

        while let Some(ty) = todo.pop() {
            if ty == self {
                return true;
            }

            match ty.kind() {
                TypeKind::Struct if seen.insert(ty) => todo.extend(ty.fields()),
                TypeKind::Array => todo.push(ty.elem()),
                _ => {}
            }
        }

        false
    }

    /// Copies the name of a named struct, which linking may change.
    #[track_caller]
    pub fn name(self) -> Option<String> {
        self.expect(TypeKind::Struct);

        // SAFETY: the name is null, or copied before anything can change it.
        unsafe {
            let name = LLVMGetStructName(self.raw);
            (!name.is_null()).then(|| ctext(name).to_owned())
        }
    }

    /// Returns the members of a struct.
    #[track_caller]
    pub fn fields(self) -> Vec<Type<'c>> {
        self.expect(TypeKind::Struct);

        // SAFETY: the buffer has the length LLVM writes, which is initialized.
        unsafe {
            fill(LLVMCountStructElementTypes(self.raw), |p| {
                LLVMGetStructElementTypes(self.raw, p)
            })
        }
    }

    /// Returns one member of a struct.
    #[track_caller]
    pub fn field(self, idx: u32) -> Option<Type<'c>> {
        self.expect(TypeKind::Struct);

        // SAFETY: the index is checked.
        unsafe {
            (idx < LLVMCountStructElementTypes(self.raw))
                .then(|| Self::from_raw(LLVMStructGetTypeAtIndex(self.raw, idx)))
        }
    }

    /// Returns the member of a struct or the element of an array.
    pub(crate) fn field_at(self, idx: u32) -> Type<'c> {
        match self.kind() {
            TypeKind::Array => self.elem(),
            _ => self.field(idx).expect("the member exists"),
        }
    }

    /// Reports whether a struct is packed.
    #[track_caller]
    pub fn is_packed(self) -> bool {
        self.expect(TypeKind::Struct);

        // SAFETY: this is a struct.
        unsafe { LLVMIsPackedStruct(self.raw) != 0 }
    }

    /// Reports whether this is a struct without a body.
    pub fn is_opaque(self) -> bool {
        // SAFETY: the kind is checked first.
        self.kind() == TypeKind::Struct && unsafe { LLVMIsOpaqueStruct(self.raw) != 0 }
    }

    /// Reports whether this is an anonymous struct.
    pub fn is_literal(self) -> bool {
        // SAFETY: the kind is checked first.
        self.kind() == TypeKind::Struct && unsafe { LLVMIsLiteralStruct(self.raw) != 0 }
    }

    /// Returns the name of a target extension type.
    #[track_caller]
    pub fn target_name(self) -> &'c str {
        self.expect(TypeKind::TargetExt);

        // SAFETY: the name is owned by the context.
        unsafe { ctext(LLVMGetTargetExtTypeName(self.raw)) }
    }

    /// Returns the type parameters of a target extension type.
    #[track_caller]
    pub fn target_types(self) -> impl Iterator<Item = Type<'c>> {
        self.expect(TypeKind::TargetExt);

        // SAFETY: the indices are in range.
        let len = unsafe { LLVMGetTargetExtTypeNumTypeParams(self.raw) };
        (0..len).map(move |i| unsafe { Self::from_raw(LLVMGetTargetExtTypeTypeParam(self.raw, i)) })
    }

    /// Returns the integer parameters of a target extension type.
    #[track_caller]
    pub fn target_ints(self) -> impl Iterator<Item = u32> {
        self.expect(TypeKind::TargetExt);

        // SAFETY: the indices are in range.
        let len = unsafe { LLVMGetTargetExtTypeNumIntParams(self.raw) };
        (0..len).map(move |i| unsafe { LLVMGetTargetExtTypeIntParam(self.raw, i) })
    }

    /// Prints the type to stderr.
    pub fn dump(self) {
        // SAFETY: the type is valid.
        unsafe { LLVMDumpType(self.raw) }
    }
}

/// Constants of a type.
impl<'c> Type<'c> {
    #[track_caller]
    fn expect_first_class(self) {
        assert!(
            self.is_sized() || self.kind() == TypeKind::TargetExt,
            "`{self}` has no constants"
        );
    }

    /// The zero value.
    #[track_caller]
    pub fn null(self) -> Value<'c> {
        self.expect_first_class();

        // SAFETY: the type has a zero value.
        unsafe { Value::from_raw(LLVMConstNull(self.raw)) }
    }

    /// The null pointer.
    #[track_caller]
    pub fn null_ptr(self) -> Value<'c> {
        self.expect(TypeKind::Pointer);

        // SAFETY: this is a pointer type.
        unsafe { Value::from_raw(LLVMConstPointerNull(self.raw)) }
    }

    /// The value with every bit set, for integers, floats and their vectors.
    #[track_caller]
    pub fn ones(self) -> Value<'c> {
        let elem = self.scalar();
        assert!(elem.is_int() || elem.is_float(), "`{self}` has no all-ones");

        // SAFETY: the type has an all-ones value.
        unsafe { Value::from_raw(LLVMConstAllOnes(self.raw)) }
    }

    /// The undefined value.
    #[track_caller]
    pub fn undef(self) -> Value<'c> {
        self.expect_first_class();

        // SAFETY: the type is first class.
        unsafe { Value::from_raw(LLVMGetUndef(self.raw)) }
    }

    /// The poison value.
    #[track_caller]
    pub fn poison(self) -> Value<'c> {
        self.expect_first_class();

        // SAFETY: the type is first class.
        unsafe { Value::from_raw(LLVMGetPoison(self.raw)) }
    }

    /// An integer constant, truncated to the width. Vectors are splatted.
    #[track_caller]
    pub fn val(self, v: u64) -> Value<'c> {
        self.expect_int();

        // SAFETY: the scalar type is an integer.
        unsafe { Value::from_raw(LLVMConstInt(self.raw, v, 0)) }
    }

    /// A sign-extended integer constant. Vectors are splatted.
    #[track_caller]
    pub fn sval(self, v: i64) -> Value<'c> {
        self.expect_int();

        // SAFETY: the scalar type is an integer.
        unsafe { Value::from_raw(LLVMConstInt(self.raw, v as u64, 1)) }
    }

    #[track_caller]
    fn expect_int(self) {
        assert!(self.scalar().is_int(), "expected an integer, got `{self}`");
    }

    #[track_caller]
    fn expect_float(self) {
        assert!(self.scalar().is_float(), "expected a float, got `{self}`");
    }

    /// An integer constant from little-endian words.
    #[track_caller]
    pub fn words(self, words: &[u64]) -> Value<'c> {
        self.expect(TypeKind::Integer);
        assert!(!words.is_empty(), "an integer needs at least one word");

        // SAFETY: LLVM copies the words.
        unsafe {
            Value::from_raw(LLVMConstIntOfArbitraryPrecision(
                self.raw,
                words.len() as c_uint,
                words.as_ptr(),
            ))
        }
    }

    /// Parses an integer constant. The radix is 2, 8, 10, 16 or 36.
    pub fn parse_int(self, text: &str, radix: u8) -> Option<Value<'c>> {
        let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
        let valid = self.is_int()
            && matches!(radix, 2 | 8 | 10 | 16 | 36)
            && !digits.is_empty()
            && digits.chars().all(|c| c.is_digit(radix.into()))
            && fits(digits, radix, self.bits());

        // SAFETY: the digits are valid for the radix and fit the width.
        valid.then(|| unsafe {
            Value::from_raw(LLVMConstIntOfStringAndSize(
                self.raw,
                text.as_ptr().cast(),
                text.len() as c_uint,
                radix,
            ))
        })
    }

    /// A byte constant.
    #[track_caller]
    pub fn byte_val(self, v: u64) -> Value<'c> {
        self.expect(TypeKind::Byte);

        // SAFETY: this is a byte type.
        unsafe { Value::from_raw(LLVMConstByte(self.raw, v)) }
    }

    /// A byte constant from little-endian words.
    #[track_caller]
    pub fn byte_words(self, words: &[u64]) -> Value<'c> {
        self.expect(TypeKind::Byte);
        assert!(!words.is_empty(), "a byte constant needs at least one word");

        // SAFETY: LLVM copies the words.
        unsafe {
            Value::from_raw(LLVMConstByteOfArbitraryPrecision(
                self.raw,
                words.len() as c_uint,
                words.as_ptr(),
            ))
        }
    }

    /// Parses a byte constant. The radix is 2, 8, 10, 16 or 36.
    pub fn parse_byte(self, text: &str, radix: u8) -> Option<Value<'c>> {
        let valid = self.kind() == TypeKind::Byte
            && matches!(radix, 2 | 8 | 10 | 16 | 36)
            && !text.is_empty()
            && text.chars().all(|c| c.is_digit(radix.into()))
            && fits(text, radix, self.bits());

        // SAFETY: the digits are valid for the radix and fit the width.
        valid.then(|| unsafe {
            Value::from_raw(LLVMConstByteOfStringAndSize(
                self.raw,
                text.as_ptr().cast(),
                text.len(),
                radix,
            ))
        })
    }

    /// A floating-point constant, rounded to the type. Vectors are splatted.
    #[track_caller]
    pub fn real(self, v: f64) -> Value<'c> {
        self.expect_float();

        // SAFETY: the scalar type is a float.
        unsafe { Value::from_raw(LLVMConstReal(self.raw, v)) }
    }

    /// Parses a decimal floating-point constant.
    ///
    /// The text is validated with Rust's grammar, then rounded by LLVM.
    pub fn parse_real(self, text: &str) -> Option<Value<'c>> {
        let valid = self.scalar().is_float()
            && text.bytes().any(|b| b.is_ascii_digit())
            && text.parse::<f64>().is_ok();

        // SAFETY: the text is a valid decimal number.
        valid.then(|| unsafe {
            Value::from_raw(LLVMConstRealOfStringAndSize(
                self.raw,
                text.as_ptr().cast(),
                text.len() as c_uint,
            ))
        })
    }

    /// A floating-point constant from its bits, in little-endian words.
    #[track_caller]
    pub fn from_bits(self, words: &[u64]) -> Value<'c> {
        self.expect_float();

        let need = match self.scalar().kind() {
            TypeKind::X86Fp80 | TypeKind::Fp128 | TypeKind::PpcFp128 => 2,
            _ => 1,
        };
        assert!(words.len() == need, "expected {need} words");

        // SAFETY: the slice has the number of words LLVM reads.
        unsafe { Value::from_raw(LLVMConstFPFromBits(self.raw, words.as_ptr())) }
    }

    /// A constant array of this element type.
    #[track_caller]
    pub fn const_array<'a>(self, vals: &[Value<'a>]) -> Value<'a>
    where
        'c: 'a,
    {
        for v in vals {
            v.expect_const(self.raw_ctx());
            assert!(v.ty() == self, "expected `{self}`, got `{}`", v.ty());
        }

        // SAFETY: the elements are constants of this type.
        unsafe {
            Value::from_raw(LLVMConstArray2(
                self.raw,
                Value::raw_slice(vals),
                vals.len() as u64,
            ))
        }
    }

    /// A constant array of this element type from native-endian bytes.
    ///
    /// The element must be an integer or float of 8, 16, 32 or 64 bits.
    #[track_caller]
    pub fn data_array(self, bytes: &[u8]) -> Value<'c> {
        let size = match self.kind() {
            TypeKind::Integer if matches!(self.bits(), 8 | 16 | 32 | 64) => self.bits() / 8,
            TypeKind::Half | TypeKind::BFloat => 2,
            TypeKind::Float => 4,
            TypeKind::Double => 8,
            _ => panic!("`{self}` is not a data element"),
        };
        assert!(bytes.len().is_multiple_of(size as usize), "partial element");

        // SAFETY: the bytes hold whole elements, and LLVM copies them.
        unsafe {
            Value::from_raw(LLVMConstDataArray(
                self.raw,
                bytes.as_ptr().cast(),
                bytes.len(),
            ))
        }
    }

    /// A constant of this named struct type.
    #[track_caller]
    pub fn const_named<'a>(self, vals: &[Value<'a>]) -> Value<'a>
    where
        'c: 'a,
    {
        let fields = self.fields();
        assert!(
            !self.is_opaque() && fields.len() == vals.len(),
            "`{self}` expects {} values",
            fields.len()
        );

        for (v, ty) in vals.iter().zip(fields) {
            v.expect_const(self.raw_ctx());
            assert!(v.ty() == ty, "expected `{ty}`, got `{}`", v.ty());
        }

        // SAFETY: the values match the fields.
        unsafe {
            Value::from_raw(LLVMConstNamedStruct(
                self.raw,
                Value::raw_slice(vals),
                vals.len() as c_uint,
            ))
        }
    }

    /// The size in bytes as a constant expression.
    #[track_caller]
    pub fn size_of(self) -> Value<'c> {
        assert!(self.is_sized(), "`{self}` has no size");

        // SAFETY: the type is sized.
        unsafe { Value::from_raw(LLVMSizeOf(self.raw)) }
    }

    /// The ABI alignment in bytes as a constant expression.
    #[track_caller]
    pub fn align_of(self) -> Value<'c> {
        assert!(self.is_sized(), "`{self}` has no alignment");

        // SAFETY: the type is sized.
        unsafe { Value::from_raw(LLVMAlignOf(self.raw)) }
    }

    /// An inline assembly value of this function type.
    #[track_caller]
    pub fn asm(self, code: &str, constraints: &str, opts: Asm) -> Value<'c> {
        self.expect(TypeKind::Function);

        // SAFETY: the strings are valid; the verifier checks the constraints.
        unsafe {
            Value::from_raw(LLVMGetInlineAsm(
                self.raw,
                code.as_ptr().cast(),
                code.len(),
                constraints.as_ptr().cast(),
                constraints.len(),
                opts.effects as c_int,
                opts.align_stack as c_int,
                opts.dialect.into(),
                opts.can_throw as c_int,
            ))
        }
    }
}

/// Options of an inline assembly value.
#[derive(Clone, Copy, Debug)]
pub struct Asm {
    /// The code has side effects that are not visible in its constraints.
    pub effects: bool,
    /// The code needs an aligned stack.
    pub align_stack: bool,
    /// The code may unwind.
    pub can_throw: bool,
    /// The assembly dialect.
    pub dialect: crate::AsmDialect,
}

impl Default for Asm {
    fn default() -> Self {
        Self {
            effects: false,
            align_stack: false,
            can_throw: false,
            dialect: crate::AsmDialect::Att,
        }
    }
}

/// Conservatively reports whether digits fit in a number of bits.
fn fits(digits: &str, radix: u8, bits: u32) -> bool {
    let digits = digits.trim_start_matches('0');
    let need = (digits.len() as f64 * f64::from(radix).log2()).floor() as u32;

    // A 64-bit value can be checked exactly; longer ones need spare room
    // because LLVM asserts on overflow.
    match u64::from_str_radix(if digits.is_empty() { "0" } else { digits }, radix.into()) {
        Ok(v) => 64 - v.leading_zeros() <= bits,
        Err(_) => need < bits,
    }
}

/// Collects `len` types written by `f`.
///
/// # Safety
///
/// `f` must initialize `len` valid types.
unsafe fn fill<'c>(len: u32, f: impl FnOnce(*mut LLVMTypeRef)) -> Vec<Type<'c>> {
    let mut out = Vec::<Type<'c>>::with_capacity(len as usize);
    f(out.as_mut_ptr().cast());

    // SAFETY: guaranteed by the caller.
    unsafe { out.set_len(len as usize) };

    out
}

impl fmt::Display for Type<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // SAFETY: the type is valid and the string is owned.
        f.write_str(&unsafe { Message::from_raw(LLVMPrintTypeToString(self.raw)) })
    }
}

impl fmt::Debug for Type<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Type({self})")
    }
}
