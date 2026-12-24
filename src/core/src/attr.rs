//! Attributes of functions, parameters, results and calls.

use std::{ffi::c_uint, fmt, marker::PhantomData};

use llvm_sys::{core::*, prelude::*};

use crate::{
    ctx::Context,
    error::{Error, Result, text, with_cstr},
    func::Function,
    inst::Instruction,
    kind::Denormal,
    ty::Type,
};

/// Attributes that hold a type.
const TYPED: [&str; 6] = [
    "byref",
    "byval",
    "elementtype",
    "inalloca",
    "preallocated",
    "sret",
];

/// Attributes that hold an integer.
const VALUED: [&str; 13] = [
    "align",
    "allockind",
    "allocsize",
    "captures",
    "dead_on_return",
    "denormal_fpenv",
    "dereferenceable",
    "dereferenceable_or_null",
    "memory",
    "nofpclass",
    "alignstack",
    "uwtable",
    "vscale_range",
];

/// Attributes that hold one range, or a list of ranges.
const RANGED: [&str; 2] = ["range", "initializes"];

/// The largest alignment.
const MAX_ALIGN: u64 = 1 << 32;

/// Where an attribute applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum At {
    /// The function or call itself.
    Function,
    /// The returned value.
    Ret,
    /// A parameter or argument, counted from zero.
    Param(u32),
}

impl At {
    fn index(self) -> c_uint {
        match self {
            Self::Function => llvm_sys::LLVMAttributeFunctionIndex,
            Self::Ret => llvm_sys::LLVMAttributeReturnIndex,
            Self::Param(i) => i + 1,
        }
    }
}

/// A uniqued attribute owned by a context.
///
/// LLVM-C cannot tell which context owns an attribute, so the handle also
/// carries the context.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Attr<'c> {
    raw: LLVMAttributeRef,
    ctx: LLVMContextRef,
    life: PhantomData<&'c Context>,
}

impl<'c> Attr<'c> {
    /// Wraps a raw attribute.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid attribute of `ctx`, which must outlive the
    /// inferred lifetime.
    pub unsafe fn from_raw(raw: LLVMAttributeRef, ctx: LLVMContextRef) -> Self {
        Self {
            raw,
            ctx,
            life: PhantomData,
        }
    }

    unsafe fn wrap(raw: LLVMAttributeRef, ctx: LLVMContextRef) -> Option<Self> {
        // SAFETY: guaranteed by the caller.
        (!raw.is_null()).then(|| unsafe { Self::from_raw(raw, ctx) })
    }

    /// Returns the raw attribute.
    pub fn as_raw(self) -> LLVMAttributeRef {
        self.raw
    }

    /// Returns the identifier of a named attribute such as `"nounwind"`.
    pub fn kind_id(name: &str) -> Option<u32> {
        // SAFETY: the pointer and length describe `name`.
        let id = unsafe { LLVMGetEnumAttributeKindForName(name.as_ptr().cast(), name.len()) };

        (id != 0).then_some(id)
    }

    /// Returns the end of the identifier range of named attributes.
    pub fn end_kind_id() -> u32 {
        // SAFETY: always valid.
        unsafe { LLVMGetLastEnumAttributeKind() }
    }

    fn known(name: &str) -> Result<u32> {
        Self::kind_id(name).ok_or_else(|| Error::new(format!("unknown attribute `{name}`")))
    }

    /// Creates an attribute without a value, such as `"convergent"`.
    ///
    /// # Errors
    ///
    /// Fails if the attribute is unknown or needs a value.
    pub fn flag(ctx: &'c Context, name: &str) -> Result<Self> {
        let id = Self::known(name)?;

        if TYPED.contains(&name) || VALUED.contains(&name) || RANGED.contains(&name) {
            return Err(Error::new(format!("attribute `{name}` needs a value")));
        }

        // SAFETY: the attribute takes no value.
        Ok(unsafe { Self::create(ctx, id, 0) })
    }

    /// Creates an attribute with an integer value, such as `"align"`.
    ///
    /// # Errors
    ///
    /// Fails if the attribute is unknown or does not take an integer, or if an
    /// alignment is not a power of two up to 2³².
    pub fn int(ctx: &'c Context, name: &str, v: u64) -> Result<Self> {
        let id = Self::known(name)?;

        if !VALUED.contains(&name) {
            return Err(Error::new(format!("attribute `{name}` takes no integer")));
        }

        if name.starts_with("align") && !(v.is_power_of_two() && v <= MAX_ALIGN) {
            return Err(Error::new(format!("invalid alignment {v}")));
        }

        // SAFETY: the attribute takes an integer.
        Ok(unsafe { Self::create(ctx, id, v) })
    }

    unsafe fn create(ctx: &'c Context, id: u32, v: u64) -> Self {
        // SAFETY: guaranteed by the caller.
        unsafe { Self::from_raw(LLVMCreateEnumAttribute(ctx.as_raw(), id, v), ctx.as_raw()) }
    }

    /// Creates an attribute with a type, such as `"byval"`.
    ///
    /// # Errors
    ///
    /// Fails if the attribute is unknown or does not take a type.
    #[track_caller]
    pub fn typed(ctx: &'c Context, name: &str, ty: Type<'c>) -> Result<Self> {
        let id = Self::known(name)?;
        ty.expect_ctx(ctx.as_raw());

        if !TYPED.contains(&name) {
            return Err(Error::new(format!("attribute `{name}` takes no type")));
        }

        // SAFETY: the attribute takes a type, which belongs to the context.
        Ok(unsafe {
            Self::from_raw(
                LLVMCreateTypeAttribute(ctx.as_raw(), id, ty.as_raw()),
                ctx.as_raw(),
            )
        })
    }

    /// Creates a `range` attribute for integers of `bits` bits.
    ///
    /// The bounds are little-endian words of the half-open range from `lower`
    /// to `upper`, which may wrap.
    ///
    /// # Errors
    ///
    /// Fails if the bounds are equal or have the wrong length.
    pub fn range(ctx: &'c Context, bits: u32, lower: &[u64], upper: &[u64]) -> Result<Self> {
        let words = bits.div_ceil(64) as usize;

        if bits == 0 || lower.len() != words || upper.len() != words || lower == upper {
            return Err(Error::new("invalid range"));
        }

        let id = Self::known("range")?;

        // SAFETY: each bound has the number of words LLVM reads.
        Ok(unsafe {
            Self::from_raw(
                LLVMCreateConstantRangeAttribute(
                    ctx.as_raw(),
                    id,
                    bits,
                    lower.as_ptr(),
                    upper.as_ptr(),
                ),
                ctx.as_raw(),
            )
        })
    }

    /// Creates a `denormal_fpenv` attribute from the output and input modes of
    /// all types, then of `float`.
    pub fn denormal(
        ctx: &'c Context,
        all: (Denormal, Denormal),
        single: (Denormal, Denormal),
    ) -> Self {
        // SAFETY: every mode is valid.
        unsafe {
            Self::from_raw(
                LLVMCreateDenormalFPEnvAttribute(
                    ctx.as_raw(),
                    all.0.into(),
                    all.1.into(),
                    single.0.into(),
                    single.1.into(),
                ),
                ctx.as_raw(),
            )
        }
    }

    /// Creates a target-dependent attribute from two strings.
    pub fn str(ctx: &'c Context, key: &str, val: &str) -> Self {
        // SAFETY: the pointers and lengths describe the strings.
        unsafe {
            Self::from_raw(
                LLVMCreateStringAttribute(
                    ctx.as_raw(),
                    key.as_ptr().cast(),
                    key.len() as c_uint,
                    val.as_ptr().cast(),
                    val.len() as c_uint,
                ),
                ctx.as_raw(),
            )
        }
    }

    /// Reports whether this is a named attribute, with or without an integer.
    pub fn is_enum(self) -> bool {
        // SAFETY: the attribute is valid.
        unsafe { LLVMIsEnumAttribute(self.raw) != 0 }
    }

    /// Reports whether this is a string attribute.
    pub fn is_str(self) -> bool {
        // SAFETY: the attribute is valid.
        unsafe { LLVMIsStringAttribute(self.raw) != 0 }
    }

    /// Reports whether this attribute holds a type.
    pub fn is_typed(self) -> bool {
        // SAFETY: the attribute is valid.
        unsafe { LLVMIsTypeAttribute(self.raw) != 0 }
    }

    /// Returns the identifier of a named or typed attribute.
    pub fn id(self) -> Option<u32> {
        // SAFETY: the class is checked.
        (self.is_enum() || self.is_typed()).then(|| unsafe { LLVMGetEnumAttributeKind(self.raw) })
    }

    /// Returns the integer of a named attribute, which is zero for flags.
    pub fn value(self) -> Option<u64> {
        // SAFETY: the class is checked.
        self.is_enum()
            .then(|| unsafe { LLVMGetEnumAttributeValue(self.raw) })
    }

    /// Returns the type of a typed attribute.
    pub fn ty(self) -> Option<Type<'c>> {
        // SAFETY: the class is checked, and the type is null if it is absent.
        self.is_typed()
            .then(|| unsafe { Type::wrap(LLVMGetTypeAttributeValue(self.raw)) })?
    }

    /// Returns the key and value of a string attribute.
    pub fn as_str(self) -> Option<(&'c str, &'c str)> {
        if !self.is_str() {
            return None;
        }

        let (mut klen, mut vlen) = (0, 0);

        // SAFETY: the class is checked, and the context owns both strings.
        unsafe {
            let key = LLVMGetStringAttributeKind(self.raw, &mut klen);
            let val = LLVMGetStringAttributeValue(self.raw, &mut vlen);

            Some((text(key, klen as usize), text(val, vlen as usize)))
        }
    }
}

impl fmt::Debug for Attr<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.as_str(), self.ty(), self.id()) {
            (Some((key, val)), ..) => write!(f, "Attr({key:?} = {val:?})"),
            (_, Some(ty), Some(id)) => write!(f, "Attr(#{id}({ty}))"),
            (_, _, Some(id)) => write!(f, "Attr(#{id} = {})", self.value().unwrap_or(0)),
            _ => f.write_str("Attr(range)"),
        }
    }
}

/// Attribute access for functions and calls.
macro_rules! attrs {
    ($name:ident, $check:ident, $count:ident, $test:expr;
     $add:ident $len:ident $all:ident $get:ident $get_str:ident $del:ident $del_str:ident) => {
        impl<'m> $name<'m> {
            #[track_caller]
            fn $check(self, at: At) -> LLVMValueRef {
                assert!($test(self), "`{self}` has no attributes");

                if let At::Param(i) = at {
                    assert!(i < self.$count(), "parameter {i} is out of range");
                }

                self.as_raw()
            }

            /// Adds an attribute, replacing one of the same kind.
            #[track_caller]
            pub fn add_attr(self, at: At, attr: Attr<'m>) {
                let raw = self.$check(at);
                assert!(
                    attr.ctx == self.raw_ctx(),
                    "the attribute belongs to another context"
                );

                // SAFETY: the position and context are checked.
                unsafe { $add(raw, at.index(), attr.raw) }
            }

            /// Returns the attributes at a position.
            #[track_caller]
            pub fn attrs(self, at: At) -> Vec<Attr<'m>> {
                let raw = self.$check(at);

                // SAFETY: the buffer has the length LLVM writes.
                let raws = unsafe {
                    let len = $len(raw, at.index()) as usize;
                    let mut out: Vec<LLVMAttributeRef> = Vec::with_capacity(len);
                    $all(raw, at.index(), out.as_mut_ptr());
                    out.set_len(len);

                    out
                };

                // SAFETY: the attributes belong to the context of the value.
                raws.into_iter()
                    .map(|a| unsafe { Attr::from_raw(a, self.raw_ctx()) })
                    .collect()
            }

            /// Looks up a named attribute.
            #[track_caller]
            pub fn attr(self, at: At, name: &str) -> Option<Attr<'m>> {
                let raw = self.$check(at);
                let id = Attr::kind_id(name)?;

                // SAFETY: the result is null if there is no such attribute.
                unsafe { Attr::wrap($get(raw, at.index(), id), self.raw_ctx()) }
            }

            /// Looks up a string attribute.
            #[track_caller]
            pub fn str_attr(self, at: At, key: &str) -> Option<Attr<'m>> {
                let raw = self.$check(at);

                // SAFETY: the result is null if there is no such attribute.
                unsafe {
                    Attr::wrap(
                        $get_str(raw, at.index(), key.as_ptr().cast(), key.len() as c_uint),
                        self.raw_ctx(),
                    )
                }
            }

            /// Removes a named attribute, if present.
            #[track_caller]
            pub fn remove_attr(self, at: At, name: &str) {
                let raw = self.$check(at);

                if let Some(id) = Attr::kind_id(name) {
                    // SAFETY: the position and kind are valid.
                    unsafe { $del(raw, at.index(), id) }
                }
            }

            /// Removes a string attribute, if present.
            #[track_caller]
            pub fn remove_str_attr(self, at: At, key: &str) {
                let raw = self.$check(at);

                // SAFETY: the pointer and length describe `key`.
                unsafe { $del_str(raw, at.index(), key.as_ptr().cast(), key.len() as c_uint) }
            }
        }
    };
}

attrs!(Function, attr_site, param_count, |_: Self| true;
    LLVMAddAttributeAtIndex LLVMGetAttributeCountAtIndex LLVMGetAttributesAtIndex
    LLVMGetEnumAttributeAtIndex LLVMGetStringAttributeAtIndex
    LLVMRemoveEnumAttributeAtIndex LLVMRemoveStringAttributeAtIndex);

attrs!(Instruction, call_site, arg_count, Instruction::is_call;
    LLVMAddCallSiteAttribute LLVMGetCallSiteAttributeCount LLVMGetCallSiteAttributes
    LLVMGetCallSiteEnumAttribute LLVMGetCallSiteStringAttribute
    LLVMRemoveCallSiteEnumAttribute LLVMRemoveCallSiteStringAttribute);

impl Function<'_> {
    /// Sets a target-dependent string attribute of the function.
    pub fn set_attr(self, key: &str, val: &str) {
        // SAFETY: LLVM copies both strings.
        with_cstr(key, |k| {
            with_cstr(val, |v| unsafe {
                LLVMAddTargetDependentFunctionAttr(self.as_raw(), k, v)
            })
        })
    }

    /// Sets an attribute without a value, such as `"convergent"`.
    ///
    /// # Errors
    ///
    /// Fails if the attribute is unknown or needs a value.
    pub fn set_flag(self, name: &str) -> Result<()> {
        let id = Attr::known(name)?;

        if TYPED.contains(&name) || VALUED.contains(&name) || RANGED.contains(&name) {
            return Err(Error::new(format!("attribute `{name}` needs a value")));
        }

        // SAFETY: the attribute takes no value and belongs to the context.
        unsafe {
            let attr = LLVMCreateEnumAttribute(self.raw_ctx(), id, 0);
            LLVMAddAttributeAtIndex(self.as_raw(), At::Function.index(), attr);
        }

        Ok(())
    }
}
