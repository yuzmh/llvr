//! Merging of modules.

use std::ffi::{c_char, c_void};
use std::fmt;

use llvm_sys::lto::*;
use llvr_core::raw::{ctext, with_cstr};
use llvr_core::{Result, Severity};
use llvr_target::Target;

use crate::lock::{checked, created, locked, owned, with_strs};
use crate::{LtoModule, PicModel};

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
        Target::init_all();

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
