//! The LLVM context.

use std::ffi::{c_int, c_uint, c_void};
use std::fmt;

use llvm_sys::core::*;
use llvm_sys::prelude::*;

use crate::diag::Diagnostic;
use crate::error::with_cstr;
use crate::ty::Type;
use crate::val::Value;

type Handler = dyn FnMut(Diagnostic<'_>) + Send;

/// Owns the types, constants and metadata shared by a set of modules.
///
/// Types and simple constants live as long as the context, so their handles
/// borrow it. A context may move between threads but must not be shared:
/// LLVM mutates it without synchronization, even when creating a type.
pub struct Context {
    raw: LLVMContextRef,
    handler: Option<Box<Box<Handler>>>,
}

// SAFETY: a context has no thread affinity. It is `!Sync`, and every handle
// derived from it borrows it and is `!Send`, so moving it moves all access.
unsafe impl Send for Context {}

impl Context {
    /// Creates an empty context.
    pub fn new() -> Self {
        // SAFETY: always valid; the result is owned.
        let raw = unsafe { LLVMContextCreate() };

        Self { raw, handler: None }
    }

    /// Takes ownership of a raw context.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid context that nothing else disposes or uses from
    /// another thread. It must not be the global context.
    pub unsafe fn from_raw(raw: LLVMContextRef) -> Self {
        Self { raw, handler: None }
    }

    /// Releases ownership of the raw context.
    ///
    /// An installed diagnostic handler is removed first.
    pub fn into_raw(mut self) -> LLVMContextRef {
        self.clear_handler();

        let raw = self.raw;
        std::mem::forget(self);

        raw
    }

    /// Returns the raw context.
    pub fn as_raw(&self) -> LLVMContextRef {
        self.raw
    }

    /// Installs a handler that receives every diagnostic of this context.
    ///
    /// Without a handler LLVM prints diagnostics to stderr and terminates the
    /// process on errors. A panic in the handler aborts the process.
    pub fn on_diagnostic(&mut self, f: impl FnMut(Diagnostic<'_>) + Send + 'static) {
        extern "C" fn call(info: LLVMDiagnosticInfoRef, data: *mut c_void) {
            // SAFETY: `data` is the boxed handler, owned by the context for as long
            // as it is installed. LLVM reports diagnostics from the calling thread.
            let f = unsafe { &mut *data.cast::<Box<Handler>>() };

            // SAFETY: `info` is valid for the duration of this call.
            f(unsafe { Diagnostic::from_raw(info) });
        }

        let mut handler: Box<Box<Handler>> = Box::new(Box::new(f));
        let data: *mut Box<Handler> = &mut *handler;

        // SAFETY: `handler` has a stable address and outlives its registration.
        unsafe { LLVMContextSetDiagnosticHandler(self.raw, Some(call), data.cast()) };

        self.handler = Some(handler);
    }

    /// Removes the installed diagnostic handler.
    pub fn clear_handler(&mut self) {
        // SAFETY: restores the default handler before the boxed one is dropped.
        unsafe { LLVMContextSetDiagnosticHandler(self.raw, None, std::ptr::null_mut()) };

        self.handler = None;
    }

    /// Returns the raw diagnostic handler and its data.
    pub fn raw_handler(&self) -> (llvm_sys::LLVMDiagnosticHandler, *mut c_void) {
        // SAFETY: plain accessors.
        unsafe {
            (
                LLVMContextGetDiagnosticHandler(self.raw),
                LLVMContextGetDiagnosticContext(self.raw),
            )
        }
    }

    /// Installs a callback that LLVM may call periodically while compiling.
    ///
    /// # Safety
    ///
    /// `data` must be valid for every call until the callback is replaced, and
    /// the callback must not touch the context.
    pub unsafe fn set_yield(&mut self, f: llvm_sys::LLVMYieldCallback, data: *mut c_void) {
        // SAFETY: guaranteed by the caller.
        unsafe { LLVMContextSetYieldCallback(self.raw, f, data) }
    }

    /// Reports whether names of values other than globals are discarded.
    pub fn discards_names(&self) -> bool {
        // SAFETY: plain accessor.
        unsafe { LLVMContextShouldDiscardValueNames(self.raw) != 0 }
    }

    /// Discards or keeps the names of values other than globals.
    ///
    /// Discarding them makes construction faster.
    pub fn discard_names(&self, on: bool) {
        // SAFETY: plain setter.
        unsafe { LLVMContextSetDiscardValueNames(self.raw, on as c_int) }
    }

    /// Returns the identifier of a metadata kind, registering it if needed.
    pub fn meta_kind(&self, name: &str) -> u32 {
        // SAFETY: the pointer and length describe `name`.
        unsafe { LLVMGetMDKindIDInContext(self.raw, name.as_ptr().cast(), name.len() as c_uint) }
    }

    /// Returns the identifier of a synchronization scope, registering it if needed.
    pub fn sync_scope(&self, name: &str) -> u32 {
        // SAFETY: the pointer and length describe `name`.
        unsafe { LLVMGetSyncScopeID(self.raw, name.as_ptr().cast(), name.len()) }
    }

    /// Looks up a named struct type.
    pub fn named_type(&self, name: &str) -> Option<Type<'_>> {
        // SAFETY: the result is null or a type of this context.
        with_cstr(name, |p| unsafe {
            Type::wrap(LLVMGetTypeByName2(self.raw, p))
        })
    }

    /// Creates a constant string, with a trailing NUL if `nul` is set.
    pub fn str(&self, text: impl AsRef<[u8]>, nul: bool) -> Value<'_> {
        let bytes = text.as_ref();

        // SAFETY: the pointer and length describe `bytes`, which LLVM copies.
        unsafe {
            Value::from_raw(LLVMConstStringInContext2(
                self.raw,
                bytes.as_ptr().cast(),
                bytes.len(),
                !nul as c_int,
            ))
        }
    }

    /// Creates an anonymous constant struct.
    ///
    /// # Panics
    ///
    /// Panics if a value is not a constant of this context.
    #[track_caller]
    pub fn const_struct<'a>(&'a self, vals: &[Value<'a>], packed: bool) -> Value<'a> {
        for v in vals {
            v.expect_const(self.raw);
        }

        // SAFETY: the operands are constants of this context.
        unsafe {
            Value::from_raw(LLVMConstStructInContext(
                self.raw,
                Value::raw_slice(vals),
                vals.len() as c_uint,
                packed as c_int,
            ))
        }
    }
}

macro_rules! types {
    ($($(#[$doc:meta])* $name:ident = $f:ident;)*) => {
        impl Context {
            $(
                $(#[$doc])*
                pub fn $name(&self) -> Type<'_> {
                    // SAFETY: the result is a type owned by this context.
                    unsafe { Type::from_raw($f(self.raw)) }
                }
            )*
        }
    };
}

types! {
    /// The 1-bit integer type.
    i1 = LLVMInt1TypeInContext;
    /// The 8-bit integer type.
    i8 = LLVMInt8TypeInContext;
    /// The 16-bit integer type.
    i16 = LLVMInt16TypeInContext;
    /// The 32-bit integer type.
    i32 = LLVMInt32TypeInContext;
    /// The 64-bit integer type.
    i64 = LLVMInt64TypeInContext;
    /// The 128-bit integer type.
    i128 = LLVMInt128TypeInContext;
    /// The IEEE half precision type.
    f16 = LLVMHalfTypeInContext;
    /// The brain floating-point type.
    bf16 = LLVMBFloatTypeInContext;
    /// The IEEE single precision type.
    f32 = LLVMFloatTypeInContext;
    /// The IEEE double precision type.
    f64 = LLVMDoubleTypeInContext;
    /// The x87 extended precision type.
    x86_fp80 = LLVMX86FP80TypeInContext;
    /// The IEEE quadruple precision type.
    f128 = LLVMFP128TypeInContext;
    /// The PowerPC double-double type.
    ppc_f128 = LLVMPPCFP128TypeInContext;
    /// The void type.
    void = LLVMVoidTypeInContext;
    /// The label type.
    label = LLVMLabelTypeInContext;
    /// The x86 AMX tile type.
    x86_amx = LLVMX86AMXTypeInContext;
    /// The token type.
    token = LLVMTokenTypeInContext;
    /// The metadata type.
    metadata = LLVMMetadataTypeInContext;
}

impl Context {
    /// An integer type of `bits` bits, from 1 to 2^23.
    #[track_caller]
    pub fn int(&self, bits: u32) -> Type<'_> {
        assert!(
            (1..=1 << 23).contains(&bits),
            "invalid integer width {bits}"
        );

        // SAFETY: the width is valid.
        unsafe { Type::from_raw(LLVMIntTypeInContext(self.raw, bits)) }
    }

    /// A byte type of `bits` bits, from 1 to 2^23.
    #[track_caller]
    pub fn byte(&self, bits: u32) -> Type<'_> {
        assert!((1..=1 << 23).contains(&bits), "invalid byte width {bits}");

        // SAFETY: the width is valid.
        unsafe { Type::from_raw(LLVMByteTypeInContext(self.raw, bits)) }
    }

    /// The pointer type of an address space, below 2^24.
    #[track_caller]
    pub fn ptr(&self, space: u32) -> Type<'_> {
        assert!(space < 1 << 24, "invalid address space {space}");

        // SAFETY: the address space is valid.
        unsafe { Type::from_raw(LLVMPointerTypeInContext(self.raw, space)) }
    }

    /// An anonymous struct type.
    #[track_caller]
    pub fn struct_type<'a>(&'a self, elems: &[Type<'a>], packed: bool) -> Type<'a> {
        for ty in elems {
            ty.expect_elem(self.raw);
        }

        // SAFETY: the elements are valid member types of this context.
        unsafe {
            Type::from_raw(LLVMStructTypeInContext(
                self.raw,
                Type::raw_slice(elems),
                elems.len() as c_uint,
                packed as c_int,
            ))
        }
    }

    /// A new named struct type without a body.
    ///
    /// LLVM appends a suffix if the name is taken.
    pub fn named_struct(&self, name: &str) -> Type<'_> {
        // SAFETY: LLVM copies the NUL-terminated name.
        with_cstr(name, |p| unsafe {
            Type::from_raw(LLVMStructCreateNamed(self.raw, p))
        })
    }

    /// A target extension type such as `target("spirv.VulkanBuffer", ...)`.
    ///
    /// # Safety
    ///
    /// LLVM terminates the process if a known extension type receives
    /// parameters that do not match its definition.
    pub unsafe fn target_type<'a>(
        &'a self,
        name: &str,
        types: &[Type<'a>],
        ints: &[u32],
    ) -> Type<'a> {
        // SAFETY: the slices are valid and LLVM does not modify them; the
        // parameters match the definition by contract.
        with_cstr(name, |p| unsafe {
            Type::from_raw(LLVMTargetExtTypeInContext(
                self.raw,
                p,
                Type::raw_slice(types),
                types.len() as c_uint,
                ints.as_ptr().cast_mut(),
                ints.len() as c_uint,
            ))
        })
    }
}

impl Default for Context {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the context is owned, and every borrower is gone.
        unsafe { LLVMContextDispose(self.raw) }
    }
}

impl fmt::Debug for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Context({:p})", self.raw)
    }
}
