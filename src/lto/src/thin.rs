//! ThinLTO, which compiles modules separately after a joint analysis.

use std::collections::HashSet;
use std::ffi::{CString, c_int, c_uint};
use std::fmt;
use std::marker::PhantomData;

use llvm_sys::lto::*;
use llvr_core::raw::{ctext, with_cstr};
use llvr_core::{Buffer, Context, Error, Result};
use llvr_target::Target;

use crate::fix::thinlto_module_get_object;
use crate::lock::{checked, created, locked, owned, with_strs};
use crate::{LtoModule, PicModel};

/// Limits of the cache directory. Zero and `None` select the defaults of LLVM.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cache {
    /// The seconds between two searches for old entries. A negative number keeps
    /// all entries, and `Some(0)` always searches.
    pub interval: Option<i32>,
    /// The seconds until an unused entry is removed.
    pub expiration: u32,
    /// The part of the available disk space to use, from 1 to 100.
    pub percent: u32,
    /// The size of all entries in bytes.
    pub bytes: u32,
    /// The size of all entries in units of 2^20 bytes. It overrides `bytes`.
    pub megabytes: u32,
    /// The number of entries.
    pub files: u32,
}

/// Compiles modules in parallel, importing functions between them.
///
/// It borrows the bitcode of its modules.
pub struct ThinCodeGen<'b> {
    raw: thinlto_code_gen_t,
    /// The names of the modules, which libLTO refers to.
    names: HashSet<CString>,
    life: PhantomData<&'b [u8]>,
}

macro_rules! paths {
    ($($(#[$doc:meta])* $name:ident = $f:ident;)*) => {
        $(
            $(#[$doc])*
            pub fn $name(&mut self, text: &str) {
                // SAFETY: LLVM copies the string.
                locked(|| with_cstr(text, |p| unsafe { $f(self.raw, p) }))
            }
        )*
    };
}

impl<'b> ThinCodeGen<'b> {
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
        let raw = created(|| unsafe { thinlto_create_codegen() })?;

        Ok(Self {
            raw,
            names: HashSet::new(),
            life: PhantomData,
        })
    }

    /// Returns the raw code generator.
    pub fn as_raw(&self) -> thinlto_code_gen_t {
        self.raw
    }

    /// Adds bitcode under a unique name.
    ///
    /// The bitcode needs a summary, which LLVM-C cannot write: use
    /// `clang -flto=thin` or `opt -module-summary`.
    ///
    /// # Errors
    ///
    /// Fails if the bytes are not valid bitcode, if the module has no summary or
    /// data layout, or if the name is in use.
    pub fn add(&mut self, name: &str, bytes: &'b [u8]) -> Result<()> {
        let len =
            c_int::try_from(bytes.len()).map_err(|_| Error::new("the module is too large"))?;

        // LLVM would terminate the process for such modules.
        if !LtoModule::new(bytes, name)?.is_thin() {
            return Err(Error::new(format!("`{name}` has no summary")));
        }

        let ctx = Context::new();

        if llvr_bit::read_lazy(&ctx, Buffer::new(bytes, name))?
            .layout()
            .is_empty()
        {
            return Err(Error::new(format!("`{name}` has no data layout")));
        }

        let name = owned(name);
        let ptr = name.as_ptr();

        if !self.names.insert(name) {
            return Err(Error::new("another module has the same name"));
        }

        // SAFETY: the bytes outlive the code generator, which keeps the name. The
        // set may move the name, but not its text.
        locked(|| unsafe { thinlto_codegen_add_module(self.raw, ptr, bytes.as_ptr().cast(), len) });

        Ok(())
    }

    /// Sets whether the code can be loaded at any address.
    ///
    /// # Errors
    ///
    /// Fails if libLTO does.
    pub fn set_pic(&mut self, model: PicModel) -> Result<()> {
        // SAFETY: the code generator is valid.
        checked(|| unsafe { thinlto_codegen_set_pic_model(self.raw, model.into()) })
    }

    paths! {
        /// Sets the processor.
        set_cpu = thinlto_codegen_set_cpu;
        /// Writes the bitcode after each stage to a directory.
        set_temps_dir = thinlto_codegen_set_savetemps_dir;
        /// Writes objects to a directory instead of keeping them in memory.
        set_objects_dir = thinlto_set_generated_objects_dir;
    }

    /// Reuses objects from a directory, which must exist.
    pub fn set_cache(&mut self, dir: &str, cache: Cache) {
        // SAFETY: LLVM copies the string and ignores limits that are zero.
        locked(|| unsafe {
            with_cstr(dir, |p| thinlto_codegen_set_cache_dir(self.raw, p));

            if let Some(interval) = cache.interval {
                thinlto_codegen_set_cache_pruning_interval(self.raw, interval);
            }

            thinlto_codegen_set_cache_entry_expiration(self.raw, cache.expiration);
            thinlto_codegen_set_final_cache_size_relative_to_available_space(
                self.raw,
                cache.percent,
            );
            thinlto_codegen_set_cache_size_bytes(self.raw, cache.bytes);

            if cache.megabytes != 0 {
                thinlto_codegen_set_cache_size_megabytes(self.raw, cache.megabytes);
            }

            thinlto_codegen_set_cache_size_files(self.raw, cache.files);
        })
    }

    /// Keeps a symbol that code outside of the modules needs.
    pub fn preserve(&mut self, symbol: &str) {
        // SAFETY: LLVM copies the text.
        locked(|| unsafe {
            thinlto_codegen_add_must_preserve_symbol(
                self.raw,
                symbol.as_ptr().cast(),
                symbol.len() as c_int,
            )
        })
    }

    /// Keeps a symbol that other modules need, unless every use is optimized
    /// away.
    pub fn cross_reference(&mut self, symbol: &str) {
        // SAFETY: LLVM copies the text.
        locked(|| unsafe {
            thinlto_codegen_add_cross_referenced_symbol(
                self.raw,
                symbol.as_ptr().cast(),
                symbol.len() as c_int,
            )
        })
    }

    /// Returns optimized bitcode instead of objects.
    pub fn set_bitcode_only(&mut self, on: bool) {
        // SAFETY: the code generator is valid.
        locked(|| unsafe { thinlto_codegen_disable_codegen(self.raw, on.into()) })
    }

    /// Only generates code, without optimizing before.
    pub fn set_codegen_only(&mut self, on: bool) {
        // SAFETY: the code generator is valid.
        locked(|| unsafe { thinlto_codegen_set_codegen_only(self.raw, on.into()) })
    }

    /// Sets LLVM command line options for the process.
    ///
    /// # Safety
    ///
    /// As for [`set_options`](super::set_options).
    pub unsafe fn set_options(options: &[&str]) {
        // SAFETY: guaranteed by the caller. LLVM only reads the array.
        locked(|| with_strs(options, |p, n| unsafe { thinlto_debug_options(p, n) }))
    }

    /// Compiles every module.
    ///
    /// The process is terminated if a module cannot be compiled.
    pub fn compile(self) -> ThinObjects<'b> {
        // SAFETY: the code generator is valid and only used once.
        locked(|| unsafe { thinlto_codegen_process(self.raw) });

        ThinObjects(self)
    }
}

impl Drop for ThinCodeGen<'_> {
    fn drop(&mut self) {
        // SAFETY: the code generator is owned.
        locked(|| unsafe { thinlto_codegen_dispose(self.raw) })
    }
}

impl fmt::Debug for ThinCodeGen<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ThinCodeGen({:p})", self.raw)
    }
}

/// The results of [`ThinCodeGen::compile`].
#[derive(Debug)]
pub struct ThinObjects<'b>(ThinCodeGen<'b>);

impl ThinObjects<'_> {
    /// Iterates over the objects or bitcode files in memory.
    pub fn objects(&self) -> impl Iterator<Item = &[u8]> {
        // SAFETY: the code generator is valid.
        let len = unsafe { thinlto_module_get_num_objects(self.0.raw) } as c_uint;

        // SAFETY: the index is in range, and the code generator owns the bytes.
        (0..len).map(|i| unsafe {
            let obj = thinlto_module_get_object(self.0.raw, i);

            if obj.Buffer.is_null() {
                return &[][..];
            }

            std::slice::from_raw_parts(obj.Buffer.cast(), obj.Size)
        })
    }

    /// Iterates over the paths from [`ThinCodeGen::set_objects_dir`].
    pub fn files(&self) -> impl Iterator<Item = &str> {
        // SAFETY: the code generator is valid.
        let len = unsafe { thinlto_module_get_num_object_files(self.0.raw) };

        // SAFETY: as for `objects`.
        (0..len).map(|i| unsafe { ctext(thinlto_module_get_object_file(self.0.raw, i)) })
    }
}
