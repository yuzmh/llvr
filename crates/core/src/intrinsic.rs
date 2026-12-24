//! LLVM intrinsics.
//!
//! The constants name every intrinsic, those of targets in one module each:
//!
//! ```
//! use llvr_core::{Context, Module, intrinsic};
//!
//! let ctx = Context::new();
//! let module = Module::new(&ctx, "m");
//!
//! let sqrt = module.intrinsic(intrinsic::SQRT, &[ctx.f32()])?;
//! assert_eq!(sqrt.name(), "llvm.sqrt.f32");
//!
//! let same = module.intrinsic("llvm.sqrt", &[ctx.f32()])?;
//! assert_eq!(same, sqrt);
//! # Ok::<_, llvr_core::Error>(())
//! ```
//!
//! They are plain strings, so names computed at run time work as well.

use std::ffi::c_uint;

use llvm_sys::{core::*, prelude::*};

use crate::{
    builder::Builder,
    ctx::Context,
    error::{Error, Message, Result, text},
    func::Function,
    kind::TypeKind,
    module::Module,
    ty::Type,
    val::Value,
};

include!(concat!(env!("OUT_DIR"), "/intrinsics.rs"));

/// The overloaded types of each overloaded intrinsic, sorted by name.
///
/// `gen/intrinsics.py` documents the notation.
static OVERLOADS: &str = include_str!(concat!(env!("OUT_DIR"), "/overloads.txt"));

/// The width of the widest integer type.
const MAX_BITS: u32 = 1 << 23;

/// Returns the identifier of an intrinsic in the linked LLVM.
pub fn id(name: &str) -> Option<u32> {
    // SAFETY: the pointer and length describe `name`.
    let id = unsafe { LLVMLookupIntrinsicID(name.as_ptr().cast(), name.len()) };

    // LLVM also accepts names that end with overloaded types.
    (id != 0 && name_of(id) == name).then_some(id)
}

fn name_of(id: c_uint) -> &'static str {
    let mut len = 0;

    // SAFETY: the identifier comes from LLVM, and the name is static.
    unsafe { text(LLVMIntrinsicGetName(id, &mut len), len) }
}

/// Reports whether an intrinsic is overloaded, or `None` if it does not exist.
pub fn is_overloaded(name: &str) -> Option<bool> {
    // SAFETY: the identifier is valid.
    id(name).map(|id| unsafe { LLVMIntrinsicIsOverloaded(id) != 0 })
}

/// Finds the overloads of an intrinsic by binary search over the lines.
fn overloads(name: &str) -> Option<&'static str> {
    let mut rest = OVERLOADS;

    while !rest.is_empty() {
        let mid = rest.len() / 2;
        let start = rest[..mid].rfind('\n').map_or(0, |i| i + 1);
        let end = start + rest[start..].find('\n')?;
        let (key, types) = rest[start..end].split_once(' ')?;

        match key.cmp(name) {
            std::cmp::Ordering::Equal => return Some(types),
            std::cmp::Ordering::Less => rest = &rest[end + 1..],
            std::cmp::Ordering::Greater => rest = &rest[..start],
        }
    }

    None
}

/// Reports whether LLVM can derive the other types of an intrinsic from `ty`.
fn fits(ty: Type<'_>, spec: &str) -> bool {
    let scalar = ty.scalar();
    let bits = scalar.is_int().then(|| scalar.bits());
    let len = ty.is_vector().then(|| ty.len());

    let mut rules = spec.chars();
    let kind = match rules.next() {
        Some('i') => scalar.is_int(),
        Some('f') => scalar.is_float(),
        Some('p') => scalar.is_ptr(),
        _ => !matches!(
            ty.kind(),
            TypeKind::Void | TypeKind::Function | TypeKind::Label
        ),
    };

    // Each split halves the elements and doubles their number.
    let split = |by: u32| {
        let elem = match scalar.kind() {
            TypeKind::Double => true,
            TypeKind::Float => by == 2,
            _ => bits.is_some_and(|b| b % by == 0),
        };

        elem && len.is_some_and(|n| n * u64::from(by) <= u32::MAX.into())
    };

    kind && loop {
        let ok = match rules.next() {
            None => break true,
            Some('v' | 'V') => len.is_some(),
            Some('s') => len.is_none(),
            Some('E') => bits.is_some_and(|b| b <= MAX_BITS / 2),
            Some('T') if len.is_some() => split(2),
            Some('T') => bits.is_some_and(|b| b % 2 == 0),
            Some('D') => split(2),
            Some('Q') => split(4),
            Some('B') => len.is_some() && (bits.is_some() || scalar.is_float()),
            Some('/') => rules
                .next()
                .and_then(|c| c.to_digit(10))
                .is_some_and(|by| len.is_some_and(|n| n % u64::from(by) == 0)),
            Some(_) => false,
        };

        if !ok {
            break false;
        }
    }
}

/// Finds an intrinsic and checks its overloaded types.
fn resolve(ctx: LLVMContextRef, name: &str, types: &[Type<'_>]) -> Result<c_uint> {
    let id = id(name).ok_or_else(|| Error::new(format!("unknown intrinsic `{name}`")))?;

    // SAFETY: the identifier is valid.
    let spec = if unsafe { LLVMIntrinsicIsOverloaded(id) } == 0 {
        ""
    } else {
        overloads(name)
            .ok_or_else(|| Error::new(format!("the catalogue does not describe `{name}`")))?
    };
    let count = spec.split(',').filter(|s| !s.is_empty()).count();

    if types.len() != count {
        return Err(Error::new(format!(
            "`{name}` expects {count} overloaded types, got {}",
            types.len()
        )));
    }

    for (ty, spec) in types.iter().zip(spec.split(',')) {
        if ty.raw_ctx() != ctx || !fits(*ty, spec) {
            return Err(Error::new(format!("`{name}` cannot use `{ty}`")));
        }
    }

    Ok(id)
}

/// The LLVM-C functions take the types as a mutable array but only read it.
fn raw_types(types: &[Type<'_>]) -> *mut LLVMTypeRef {
    types.as_ptr().cast::<LLVMTypeRef>().cast_mut()
}

/// Returns the function type of an intrinsic.
///
/// # Errors
///
/// Fails if the intrinsic does not exist or cannot use the types.
pub fn ty<'c>(ctx: &'c Context, name: &str, types: &[Type<'c>]) -> Result<Type<'c>> {
    let id = resolve(ctx.as_raw(), name, types)?;

    // SAFETY: the number and kinds of the types are checked.
    Ok(unsafe {
        Type::from_raw(LLVMIntrinsicGetType(
            ctx.as_raw(),
            id,
            raw_types(types),
            types.len(),
        ))
    })
}

/// Declares an intrinsic in a module.
fn declare<'m>(module: LLVMModuleRef, name: &str, types: &[Type<'_>]) -> Result<Function<'m>> {
    // SAFETY: the module is valid.
    let id = resolve(unsafe { LLVMGetModuleContext(module) }, name, types)?;
    let full;

    let symbol = if types.is_empty() {
        name
    } else {
        let mut len = 0;

        // SAFETY: the number and kinds of the types are checked, and the result
        // is owned.
        full = unsafe {
            Message::from_raw(LLVMIntrinsicCopyOverloadedName2(
                module,
                id,
                raw_types(types),
                types.len(),
                &mut len,
            ))
        };

        &full
    };

    let (ptr, len) = (symbol.as_ptr().cast(), symbol.len());

    // LLVM assumes that whatever has this name is a function.
    //
    // SAFETY: the pointer and length describe `symbol`.
    let taken = unsafe {
        !LLVMGetNamedGlobalWithLength(module, ptr, len).is_null()
            || !LLVMGetNamedGlobalAlias(module, ptr, len).is_null()
            || !LLVMGetNamedGlobalIFunc(module, ptr, len).is_null()
    };

    if taken {
        return Err(Error::new(format!("`{symbol}` is not a function")));
    }

    // SAFETY: the number and kinds of the types are checked, and the result is a
    // function of the module.
    Ok(unsafe {
        Function::from_raw(LLVMGetIntrinsicDeclaration(
            module,
            id,
            raw_types(types),
            types.len(),
        ))
    })
}

impl<'c> Module<'c> {
    /// Declares an intrinsic, or returns the existing declaration.
    ///
    /// `types` holds one type for each overloaded type of the intrinsic.
    ///
    /// # Errors
    ///
    /// Fails if the intrinsic does not exist, cannot use the types, or if a
    /// variable or alias has its name.
    pub fn intrinsic<'m>(&'m self, name: &str, types: &[Type<'c>]) -> Result<Function<'m>> {
        declare(self.as_raw(), name, types)
    }
}

impl Function<'_> {
    /// Returns the name of the intrinsic, without overloaded types, if this is
    /// one.
    pub fn intrinsic(self) -> Option<&'static str> {
        // SAFETY: this is a function.
        let id = unsafe { LLVMGetIntrinsicID(self.as_raw()) };

        (id != 0).then(|| name_of(id))
    }
}

impl<'m> Builder<'m> {
    /// Calls an intrinsic, declaring it if needed.
    ///
    /// # Errors
    ///
    /// Fails as [`Module::intrinsic`] does.
    ///
    /// # Panics
    ///
    /// Panics if the arguments do not match, as [`Builder::call`] does.
    #[track_caller]
    pub fn intrinsic(
        &self,
        intrinsic: &str,
        types: &[Type<'m>],
        args: &[Value<'m>],
        name: &str,
    ) -> Result<Value<'m>> {
        let func = self.func().expect("the builder has no insertion point");
        let intrinsic = declare(func.raw_module(), intrinsic, types)?;

        Ok(self.call(intrinsic, args, name))
    }
}
