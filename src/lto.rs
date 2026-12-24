//! Link-time optimization with libLTO, behind the feature `lto`.
//!
//! [`CodeGen`] merges bitcode modules and compiles them as one. [`ThinCodeGen`]
//! compiles them separately, but imports functions between them.
//!
//! ```
//! use ollvm::lto::CodeGen;
//! use ollvm::{Context, Module};
//!
//! let ctx = Context::new();
//! let mut a = Module::parse_str(&ctx, "declare i32 @g()\ndefine i32 @f() {\n  \
//!     %x = call i32 @g()\n  ret i32 %x\n}")?;
//! let mut b = Module::parse_str(&ctx, "define i32 @g() {\n  ret i32 1\n}")?;
//!
//! for m in [&mut a, &mut b] {
//!     m.set_triple(&ollvm::Target::default_triple());
//! }
//!
//! let mut cg = CodeGen::new()?;
//! cg.add(cg.module(&a.bitcode(), "a.bc")?)?;
//! cg.add(cg.module(&b.bitcode(), "b.bc")?)?;
//! cg.preserve("f");
//! assert!(cg.compile()?.starts_with(b"\x7fELF") || !cfg!(target_os = "linux"));
//! # Ok::<_, ollvm::Error>(())
//! ```
//!
//! libLTO reports errors through one global string. A global lock therefore
//! serializes its use, and diagnostic handlers must not call this module.

use std::ffi::{CString, c_char, c_int, c_uint, c_void};
use std::fmt;
use std::marker::PhantomData;
use std::sync::{Mutex, PoisonError};

use llvm_sys::lto::*;

use crate::err::{Error, Result, ctext, text, with_cstr};
use crate::kind::Severity;

mod input;
mod thin;

pub use input::{Definition, LtoInput, LtoModule, Permissions, Scope, SymbolAttrs};
pub use thin::{Cache, ThinCodeGen, ThinObjects};

mirror! {
    /// Whether generated code can be loaded at any address.
    PicModel = lto_codegen_model {
        Static = LTO_CODEGEN_PIC_MODEL_STATIC,
        Dynamic = LTO_CODEGEN_PIC_MODEL_DYNAMIC,
        DynamicNoPic = LTO_CODEGEN_PIC_MODEL_DYNAMIC_NO_PIC,
        Default = LTO_CODEGEN_PIC_MODEL_DEFAULT,
    }
}

static LOCK: Mutex<()> = Mutex::new(());

/// Uses libLTO, which reads and writes global state.
fn locked<R>(f: impl FnOnce() -> R) -> R {
    let _lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);

    f()
}

/// Returns the last error. The caller must hold the lock.
fn last_error() -> Error {
    // SAFETY: the string is null or valid until the next error.
    let msg = unsafe { ctext(lto_get_error_message()) };

    Error::new(if msg.is_empty() { "libLTO failed" } else { msg })
}

/// Runs a function that returns true on failure.
fn checked(f: impl FnOnce() -> lto_bool_t) -> Result<()> {
    locked(|| if f() == 0 { Ok(()) } else { Err(last_error()) })
}

/// Runs a function that returns null on failure.
fn created<T>(f: impl FnOnce() -> *mut T) -> Result<*mut T> {
    locked(|| {
        let raw = f();

        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(raw)
        }
    })
}

/// Copies a name or path that libLTO refers to for longer than the call.
fn owned(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// Passes strings as an array, which LLVM only reads during the call.
fn with_strs<R>(list: &[&str], f: impl FnOnce(*const *const c_char, c_int) -> R) -> R {
    let list: Vec<_> = list.iter().map(|s| owned(s)).collect();
    let ptrs: Vec<_> = list.iter().map(|s| s.as_ptr()).collect();

    f(ptrs.as_ptr(), ptrs.len() as c_int)
}

/// Returns the version of libLTO as text.
pub fn version() -> &'static str {
    // SAFETY: the string is constant.
    unsafe { ctext(lto_get_version()) }
}

/// Returns the version of the libLTO interface.
pub fn api_version() -> u32 {
    // SAFETY: always valid.
    unsafe { lto_api_version() }
}

/// Lists runtime functions that code generation may call, although no bitcode
/// mentions them. The list of LLVM 23 is empty.
pub fn runtime_symbols() -> impl Iterator<Item = &'static str> {
    let mut len = 0;

    // SAFETY: LLVM returns a constant array of constant strings.
    let list = locked(|| unsafe {
        let raw = lto_runtime_lib_symbols_list(&mut len);

        if raw.is_null() {
            return &[][..];
        }

        std::slice::from_raw_parts(raw, len)
    });

    // SAFETY: as above.
    list.iter().map(|p| unsafe { ctext(*p) })
}

/// Reports whether the bytes are bitcode, optionally only for triples with a
/// prefix.
pub fn is_bitcode(bytes: &[u8], prefix: Option<&str>) -> bool {
    let (ptr, len) = (bytes.as_ptr().cast(), bytes.len());

    // SAFETY: LLVM only reads the bytes during the call.
    locked(|| unsafe {
        match prefix {
            Some(prefix) => with_cstr(prefix, |p| {
                lto_module_is_object_file_in_memory_for_target(ptr, len, p)
            }),
            None => lto_module_is_object_file_in_memory(ptr, len),
        }
    }) != 0
}

/// Reports whether a file is bitcode, optionally only for triples with a prefix.
pub fn is_bitcode_file(path: &str, prefix: Option<&str>) -> bool {
    // SAFETY: the strings are valid.
    locked(|| {
        with_cstr(path, |path| unsafe {
            match prefix {
                Some(prefix) => {
                    with_cstr(prefix, |p| lto_module_is_object_file_for_target(path, p))
                }
                None => lto_module_is_object_file(path),
            }
        })
    }) != 0
}

/// Reports whether bitcode has Objective-C classes or categories.
pub fn has_objc_category(bytes: &[u8]) -> bool {
    // SAFETY: LLVM only reads the bytes during the call.
    locked(|| unsafe { lto_module_has_objc_category(bytes.as_ptr().cast(), bytes.len()) }) != 0
}

/// Sets LLVM command line options for every code generator.
///
/// # Safety
///
/// Options are global and unsynchronized: no other thread may use LLVM during
/// the call, which may only happen once, and not together with
/// [`CodeGen::set_options`]. An invalid option terminates the process.
pub unsafe fn set_options(options: &[&str]) {
    // SAFETY: guaranteed by the caller. LLVM only reads the array.
    locked(|| {
        with_strs(options, |p, n| unsafe {
            lto_set_debug_options(p.cast_mut(), n)
        })
    })
}

type Handler = dyn FnMut(Severity, &str);

/// Merges modules and compiles them together.
pub struct CodeGen {
    raw: lto_code_gen_t,
    /// The installed handler, which LLVM refers to.
    handler: Option<Box<Box<Handler>>>,
}

impl CodeGen {
    /// Creates a code generator without modules.
    ///
    /// This registers every target.
    ///
    /// # Errors
    ///
    /// Fails if libLTO does.
    pub fn new() -> Result<Self> {
        crate::Target::init_all();

        // SAFETY: always valid; the result is owned.
        let raw = created(|| unsafe { lto_codegen_create_in_local_context() })?;

        Ok(Self { raw, handler: None })
    }

    /// Returns the raw code generator.
    pub fn as_raw(&self) -> lto_code_gen_t {
        self.raw
    }

    /// Installs a function that receives every diagnostic.
    ///
    /// It must not call this module. A panic in it aborts the process.
    pub fn on_diagnostic(&mut self, f: impl FnMut(Severity, &str) + 'static) {
        extern "C" fn call(
            severity: lto_codegen_diagnostic_severity_t,
            msg: *const c_char,
            data: *mut c_void,
        ) {
            use lto_codegen_diagnostic_severity_t::*;

            let severity = match severity {
                LTO_DS_ERROR => Severity::Error,
                LTO_DS_WARNING => Severity::Warning,
                LTO_DS_REMARK => Severity::Remark,
                LTO_DS_NOTE => Severity::Note,
            };

            // SAFETY: the code generator owns the handler, and only one method
            // runs at a time. The message is valid during the call.
            unsafe { (*data.cast::<Box<Handler>>())(severity, ctext(msg)) }
        }

        let mut handler: Box<Box<Handler>> = Box::new(Box::new(f));
        let data: *mut Box<Handler> = &mut *handler;

        // SAFETY: the handler has a stable address and outlives its registration.
        locked(|| unsafe { lto_codegen_set_diagnostic_handler(self.raw, Some(call), data.cast()) });

        self.handler = Some(handler);
    }

    /// Reads bitcode into the context of this code generator.
    ///
    /// The path only appears in messages.
    ///
    /// # Errors
    ///
    /// Fails if the bytes are not valid bitcode.
    pub fn module<'a>(&'a self, bytes: &'a [u8], path: &str) -> Result<LtoModule<'a>> {
        let path = owned(path);

        // SAFETY: the module borrows the bytes and this context, and keeps the
        // path.
        let raw = created(|| unsafe {
            lto_module_create_in_codegen_context(
                bytes.as_ptr().cast(),
                bytes.len(),
                path.as_ptr(),
                self.raw,
            )
        })?;

        // SAFETY: the module is owned.
        Ok(unsafe { LtoModule::from_raw(raw, self.raw, path) })
    }

    /// Links a module of this code generator into the merged module.
    ///
    /// # Errors
    ///
    /// Fails if a symbol is defined twice.
    #[track_caller]
    pub fn add(&self, module: LtoModule<'_>) -> Result<()> {
        self.expect(&module);

        // SAFETY: both share a context, and `module` is dropped unused.
        checked(|| unsafe { lto_codegen_add_module(self.raw, module.as_raw()) })
    }

    /// Replaces the merged module by a module of this code generator.
    #[track_caller]
    pub fn set_module(&self, module: LtoModule<'_>) {
        self.expect(&module);

        // SAFETY: both share a context, and LLVM takes ownership of the module,
        // which was read completely.
        locked(|| unsafe { lto_codegen_set_module(self.raw, module.into_raw()) });
    }

    #[track_caller]
    fn expect(&self, module: &LtoModule<'_>) {
        assert!(
            module.owner() == self.raw,
            "the module was not read by this code generator"
        );
    }

    /// Generates debug information in the DWARF format, or none.
    ///
    /// # Errors
    ///
    /// Fails if libLTO does.
    pub fn set_debug(&mut self, on: bool) -> Result<()> {
        let model = if on {
            lto_debug_model::LTO_DEBUG_MODEL_DWARF
        } else {
            lto_debug_model::LTO_DEBUG_MODEL_NONE
        };

        // SAFETY: the code generator is valid.
        checked(|| unsafe { lto_codegen_set_debug_model(self.raw, model) })
    }

    /// Sets whether the code can be loaded at any address.
    ///
    /// # Errors
    ///
    /// Fails if libLTO does.
    pub fn set_pic(&mut self, model: PicModel) -> Result<()> {
        // SAFETY: the code generator is valid.
        checked(|| unsafe { lto_codegen_set_pic_model(self.raw, model.into()) })
    }

    /// Sets the processor.
    pub fn set_cpu(&mut self, cpu: &str) {
        // SAFETY: LLVM copies the string.
        locked(|| with_cstr(cpu, |p| unsafe { lto_codegen_set_cpu(self.raw, p) }))
    }

    /// Sets LLVM command line options, which are parsed when compiling.
    ///
    /// # Safety
    ///
    /// Options are global and unsynchronized: no other thread may use LLVM while
    /// this compiles, and the options may only be set once in a process. An
    /// invalid option terminates the process.
    pub unsafe fn set_options(&mut self, options: &[&str]) {
        // SAFETY: guaranteed by the caller. LLVM copies the strings.
        locked(|| {
            with_strs(options, |p, n| unsafe {
                lto_codegen_debug_options_array(self.raw, p, n)
            })
        })
    }

    /// Keeps a symbol that code outside of the modules needs.
    ///
    /// All others may be inlined and removed.
    pub fn preserve(&mut self, symbol: &str) {
        // SAFETY: LLVM copies the string.
        locked(|| {
            with_cstr(symbol, |p| unsafe {
                lto_codegen_add_must_preserve_symbol(self.raw, p)
            })
        })
    }

    /// Makes symbols internal unless they are preserved. This is the default.
    pub fn set_internalize(&mut self, on: bool) {
        // SAFETY: the code generator is valid.
        locked(|| unsafe { lto_codegen_set_should_internalize(self.raw, on.into()) })
    }

    /// Writes the order of uses into merged bitcode, to reproduce optimizations.
    pub fn set_embed_use_lists(&mut self, on: bool) {
        // SAFETY: the code generator is valid.
        locked(|| unsafe { lto_codegen_set_should_embed_uselists(self.raw, on.into()) })
    }

    /// Writes the merged module as bitcode.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be written.
    pub fn write_merged(&mut self, path: &str) -> Result<()> {
        // SAFETY: the code generator is valid.
        with_cstr(path, |p| {
            checked(|| unsafe { lto_codegen_write_merged_modules(self.raw, p) })
        })
    }

    /// Optimizes the merged module.
    ///
    /// # Errors
    ///
    /// Fails if the module is invalid.
    pub fn optimize(&mut self) -> Result<()> {
        // SAFETY: the code generator is valid.
        checked(|| unsafe { lto_codegen_optimize(self.raw) })
    }

    /// Optimizes the merged module and returns an object file.
    ///
    /// # Errors
    ///
    /// Fails if the module is invalid or the target is unknown.
    pub fn compile(&mut self) -> Result<&[u8]> {
        // SAFETY: guaranteed by `object`.
        self.object(|cg, len| unsafe { lto_codegen_compile(cg, len) })
    }

    /// Returns an object file without optimizing the merged module.
    ///
    /// # Errors
    ///
    /// Fails if the module is invalid or the target is unknown.
    pub fn compile_optimized(&mut self) -> Result<&[u8]> {
        // SAFETY: guaranteed by `object`.
        self.object(|cg, len| unsafe { lto_codegen_compile_optimized(cg, len) })
    }

    fn object(
        &mut self,
        f: impl FnOnce(lto_code_gen_t, *mut usize) -> *const c_void,
    ) -> Result<&[u8]> {
        let mut len = 0;

        // SAFETY: the code generator owns the result until it compiles again,
        // which needs a mutable borrow.
        unsafe {
            let raw = created(|| f(self.raw, &mut len).cast_mut())?;

            Ok(std::slice::from_raw_parts(raw.cast_const().cast(), len))
        }
    }

    /// Optimizes the merged module, writes a temporary object file and returns
    /// its path.
    ///
    /// # Errors
    ///
    /// Fails if the module is invalid, the target is unknown or the file cannot
    /// be written.
    pub fn compile_file(&mut self) -> Result<String> {
        let mut path = std::ptr::null();

        // SAFETY: LLVM sets a valid path on success, which is copied.
        unsafe {
            checked(|| lto_codegen_compile_to_file(self.raw, &mut path))?;

            Ok(ctext(path).to_owned())
        }
    }
}

impl Drop for CodeGen {
    fn drop(&mut self) {
        // SAFETY: the code generator is owned, and its modules borrow it.
        locked(|| unsafe { lto_codegen_dispose(self.raw) })
    }
}

impl fmt::Debug for CodeGen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CodeGen({:p})", self.raw)
    }
}
