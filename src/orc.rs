//! On-request compilation.
//!
//! [`Jit`] compiles modules when their symbols are first looked up:
//!
//! ```
//! use ollvm::orc::{Jit, SafeModule};
//! use ollvm::{Builder, Context, Module};
//!
//! let module = SafeModule::new(Context::new(), |ctx| {
//!     let module = Module::new(ctx, "m");
//!     let i32 = ctx.i32();
//!     let f = module.add_func("double", i32.func(&[i32], false));
//!     let mut b = Builder::new(&module);
//!     b.position_at_end(f.append_block(""));
//!     let x = f.param(0)?;
//!     b.ret(b.add(x, x, ""));
//!     drop(b);
//!
//!     Ok(module)
//! })?;
//!
//! let jit = Jit::new()?;
//! jit.main().add_module(module)?;
//!
//! // SAFETY: the type is that of `double`, which has no undefined behavior.
//! let double = unsafe { jit.get::<extern "C" fn(i32) -> i32>("double")? };
//! assert_eq!(double(21), 42);
//! # Ok::<_, ollvm::Error>(())
//! ```
//!
//! Adding and compiling code is safe. Running it is not, which is why
//! [`Jit::get`] is unsafe: its caller vouches for the code and for every address
//! and memory manager that the code relies on.
//!
//! Callbacks run on whichever thread needs a symbol. A panic in one aborts the
//! process.

use std::any::Any;
use std::ffi::{c_char, c_void};
use std::fmt;
use std::mem::ManuallyDrop;
use std::sync::{Mutex, PoisonError};

use llvm_sys::error::LLVMErrorRef;
use llvm_sys::orc2::lljit::*;
use llvm_sys::orc2::*;
use llvm_sys::prelude::*;

use crate::buf::Buffer;
use crate::err::{Error, Message, Result, ctext, with_cstr};
use crate::symbol::Symbol;
use crate::target::{Machine, Target};

mod generator;
mod layer;
mod lazy;
mod module;
mod session;
mod unit;

pub use generator::{Generator, Request, Suspended};
pub use layer::Layer;
pub use lazy::Lazy;
pub use module::{Locked, SafeModule};
pub use session::{Dylib, Found, LookupKind, Name, Session, SymbolFlags, Tracker};
pub use unit::{DependenceGroup, Materializer, Responsibility, Unit};

/// Describes the machine that a [`Jit`] compiles for.
pub struct MachineBuilder(LLVMOrcJITTargetMachineBuilderRef);

impl MachineBuilder {
    /// Describes the host.
    ///
    /// # Errors
    ///
    /// Fails if LLVM does not support the host.
    pub fn host() -> Result<Self> {
        Target::init_native()?;
        let mut raw = std::ptr::null_mut();

        // SAFETY: LLVM sets the result on success.
        unsafe { Error::check(LLVMOrcJITTargetMachineBuilderDetectHost(&mut raw))? };

        Ok(Self(raw))
    }

    /// Returns the target triple.
    pub fn triple(&self) -> Message {
        // SAFETY: the builder is valid, and the string is owned.
        unsafe { Message::from_raw(LLVMOrcJITTargetMachineBuilderGetTargetTriple(self.0)) }
    }

    /// Sets the target triple.
    pub fn set_triple(&mut self, triple: &str) {
        // SAFETY: LLVM copies the string.
        with_cstr(triple, |p| unsafe {
            LLVMOrcJITTargetMachineBuilderSetTargetTriple(self.0, p)
        })
    }

    fn into_raw(self) -> LLVMOrcJITTargetMachineBuilderRef {
        ManuallyDrop::new(self).0
    }
}

impl From<Machine> for MachineBuilder {
    fn from(machine: Machine) -> Self {
        // SAFETY: LLVM takes ownership of the machine.
        Self(unsafe { LLVMOrcJITTargetMachineBuilderCreateFromTargetMachine(machine.into_raw()) })
    }
}

impl Drop for MachineBuilder {
    fn drop(&mut self) {
        // SAFETY: the builder is owned.
        unsafe { LLVMOrcDisposeJITTargetMachineBuilder(self.0) }
    }
}

impl fmt::Debug for MachineBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MachineBuilder({:?})", &*self.triple())
    }
}

type LayerFn = Box<dyn for<'s> Fn(Session<'s>, &str) -> Layer<'s>>;

/// Configures a [`Jit`].
#[derive(Default)]
pub struct JitBuilder {
    machine: Option<MachineBuilder>,
    layer: Option<LayerFn>,
}

impl JitBuilder {
    /// Compiles for a machine instead of the host.
    pub fn machine(mut self, machine: impl Into<MachineBuilder>) -> Self {
        self.machine = Some(machine.into());

        self
    }

    /// Links objects with a layer made for the session and target triple.
    pub fn layer(mut self, f: impl for<'s> Fn(Session<'s>, &str) -> Layer<'s> + 'static) -> Self {
        self.layer = Some(Box::new(f));

        self
    }

    /// Creates the JIT.
    ///
    /// # Errors
    ///
    /// Fails if LLVM does not support the machine.
    pub fn build(self) -> Result<Jit> {
        extern "C" fn create(
            data: *mut c_void,
            session: LLVMOrcExecutionSessionRef,
            triple: *const c_char,
        ) -> LLVMOrcObjectLayerRef {
            // SAFETY: the function outlives `LLVMOrcCreateLLJIT`, the only caller,
            // and the session and triple are valid during the call.
            unsafe {
                let f = &*data.cast::<LayerFn>();
                f(Session::from_raw(session), ctext(triple)).into_raw()
            }
        }

        Target::init_native()?;
        let mut raw = std::ptr::null_mut();

        // SAFETY: LLVM takes ownership of the builder and the machine, and only
        // calls the layer function before it returns.
        unsafe {
            let builder = LLVMOrcCreateLLJITBuilder();

            if let Some(machine) = self.machine {
                LLVMOrcLLJITBuilderSetJITTargetMachineBuilder(builder, machine.into_raw());
            }

            if let Some(f) = &self.layer {
                let data = (&raw const *f).cast_mut().cast();
                LLVMOrcLLJITBuilderSetObjectLinkingLayerCreator(builder, create, data);
            }

            Error::check(LLVMOrcCreateLLJIT(&mut raw, builder))?;
        }

        Ok(Jit {
            raw,
            lazy: Mutex::default(),
            keep: Mutex::default(),
        })
    }
}

impl fmt::Debug for JitBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JitBuilder")
            .field("machine", &self.machine)
            .finish_non_exhaustive()
    }
}

/// A callback with the JIT that calls it.
struct State<F> {
    f: F,
    jit: LLVMOrcLLJITRef,
}

// SAFETY: the JIT is only an address here, which may be used on any thread.
unsafe impl<F: Send> Send for State<F> {}
// SAFETY: as above.
unsafe impl<F: Sync> Sync for State<F> {}

type Kept = Box<dyn Any + Send + Sync>;

/// Compiles, links and stores code in this process.
///
/// Dropping it releases all of the code.
pub struct Jit {
    raw: LLVMOrcLLJITRef,
    /// Stubs hold names of the session, so they are disposed before it.
    lazy: Mutex<Vec<lazy::Parts>>,
    /// State of callbacks that LLVM uses until the JIT is disposed.
    keep: Mutex<Vec<Kept>>,
}

// SAFETY: the execution session synchronizes every operation, and the callbacks
// are `Send` and `Sync`.
unsafe impl Send for Jit {}
// SAFETY: as above.
unsafe impl Sync for Jit {}

impl Jit {
    /// Creates a JIT for the host.
    ///
    /// # Errors
    ///
    /// Fails if LLVM does not support the host.
    pub fn new() -> Result<Self> {
        Self::builder().build()
    }

    /// Configures a JIT.
    pub fn builder() -> JitBuilder {
        JitBuilder::default()
    }

    /// Returns the raw JIT.
    pub fn as_raw(&self) -> LLVMOrcLLJITRef {
        self.raw
    }

    /// Keeps a value until the JIT is disposed, and returns its address.
    fn keep<T: Send + Sync + 'static>(&self, v: T) -> *mut c_void {
        let v = Box::new(v);
        let ptr = (&raw const *v).cast_mut().cast();
        self.keep
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(v);

        ptr
    }

    /// Returns the session, which owns the dynamic libraries.
    pub fn session(&self) -> Session<'_> {
        // SAFETY: the JIT owns the session.
        unsafe { Session::from_raw(LLVMOrcLLJITGetExecutionSession(self.raw)) }
    }

    /// Returns the library that [`Jit::lookup`] searches.
    pub fn main(&self) -> Dylib<'_> {
        // SAFETY: the JIT owns the library.
        unsafe { Dylib::from_raw(LLVMOrcLLJITGetMainJITDylib(self.raw), self.raw) }
    }

    /// Creates a library, which starts without any symbols.
    ///
    /// # Errors
    ///
    /// Fails if a library has this name.
    pub fn add_dylib(&self, name: &str) -> Result<Dylib<'_>> {
        let raw = self.session().add_dylib(name)?;

        // SAFETY: the session owns the library.
        Ok(unsafe { Dylib::from_raw(raw, self.raw) })
    }

    /// Creates a library without the symbols that the platform adds to others.
    ///
    /// # Errors
    ///
    /// Fails if a library has this name.
    pub fn add_bare_dylib(&self, name: &str) -> Result<Dylib<'_>> {
        let raw = self.session().add_bare_dylib(name)?;

        // SAFETY: the session owns the library.
        Ok(unsafe { Dylib::from_raw(raw, self.raw) })
    }

    /// Looks up a library by name.
    pub fn dylib(&self, name: &str) -> Option<Dylib<'_>> {
        let raw = self.session().dylib(name)?;

        // SAFETY: the session owns the library.
        Some(unsafe { Dylib::from_raw(raw, self.raw) })
    }

    /// Returns the target triple.
    pub fn triple(&self) -> &str {
        // SAFETY: the JIT owns the string.
        unsafe { ctext(LLVMOrcLLJITGetTripleString(self.raw)) }
    }

    /// Returns the data layout, which modules must use or leave empty.
    pub fn layout(&self) -> &str {
        // SAFETY: the JIT owns the string.
        unsafe { ctext(LLVMOrcLLJITGetDataLayoutStr(self.raw)) }
    }

    /// Returns the character in front of C symbols, if the target has one.
    pub fn global_prefix(&self) -> Option<char> {
        match self.raw_prefix() {
            0 => None,
            c => Some(char::from(c as u8)),
        }
    }

    fn raw_prefix(&self) -> c_char {
        // SAFETY: the JIT is valid.
        unsafe { LLVMOrcLLJITGetGlobalPrefix(self.raw) }
    }

    /// Returns the linker name of a C symbol.
    pub fn mangle(&self, name: &str) -> Name<'_> {
        // SAFETY: the result is retained.
        with_cstr(name, |p| unsafe {
            Name::from_raw(
                LLVMOrcLLJITMangleAndIntern(self.raw, p),
                self.session().as_raw(),
            )
        })
    }

    /// Returns the address of a C symbol of the main library, compiling it if
    /// needed.
    ///
    /// # Errors
    ///
    /// Fails if there is no such symbol, or if it cannot be compiled or linked.
    pub fn lookup(&self, name: &str) -> Result<u64> {
        let mut addr = 0;

        // SAFETY: LLVM sets the address on success.
        with_cstr(name, |p| unsafe {
            Error::check(LLVMOrcLLJITLookup(self.raw, &mut addr, p))
        })?;

        Ok(addr)
    }

    /// Returns a function or variable of the main library, compiling it if
    /// needed.
    ///
    /// `T` is a function pointer such as `extern "C" fn(i32) -> i32`, or a raw
    /// pointer to a variable.
    ///
    /// # Safety
    ///
    /// `T` must match the symbol. Calling a function must not cause undefined
    /// behavior, nor may anything it refers to: other symbols, addresses, memory
    /// managers. The code must not be removed while the result is in use.
    ///
    /// # Errors
    ///
    /// Fails as [`Jit::lookup`] does.
    pub unsafe fn get<T: Copy>(&self, name: &str) -> Result<Symbol<'_, T>> {
        let addr = self.lookup(name)?;

        // SAFETY: guaranteed by the caller. The JIT keeps the code.
        unsafe { Symbol::new(addr) }
    }

    /// Transforms every module before it is compiled.
    ///
    /// It replaces the previous transformation.
    pub fn on_module(
        &mut self,
        f: impl Fn(SafeModule, &Responsibility<'_>) -> Result<SafeModule> + Send + Sync + 'static,
    ) {
        extern "C" fn call<F>(
            data: *mut c_void,
            module: *mut LLVMOrcThreadSafeModuleRef,
            resp: LLVMOrcMaterializationResponsibilityRef,
        ) -> LLVMErrorRef
        where
            F: Fn(SafeModule, &Responsibility<'_>) -> Result<SafeModule> + Send + Sync + 'static,
        {
            // SAFETY: the JIT keeps the function. LLVM passes an owned module and
            // expects one back, or null with an error. It keeps the
            // responsibility.
            unsafe {
                let state = &*data.cast::<State<F>>();
                let resp = ManuallyDrop::new(Responsibility::from_raw(resp, state.jit));
                let out = (state.f)(SafeModule::from_raw(*module), &resp);
                *module = std::ptr::null_mut();

                match out {
                    Ok(new) => {
                        *module = new.into_raw();
                        std::ptr::null_mut()
                    }
                    Err(e) => e.into_raw(),
                }
            }
        }

        fn erase<F>(_: &F) -> LLVMOrcIRTransformLayerTransformFunction
        where
            F: Fn(SafeModule, &Responsibility<'_>) -> Result<SafeModule> + Send + Sync + 'static,
        {
            call::<F>
        }

        let raw = erase(&f);
        let data = self.keep(State { f, jit: self.raw });

        // SAFETY: the JIT keeps the function until it is disposed.
        unsafe {
            let layer = LLVMOrcLLJITGetIRTransformLayer(self.raw);
            LLVMOrcIRTransformLayerSetTransform(layer, raw, data);
        }
    }

    /// Transforms every object before it is linked.
    ///
    /// It replaces the previous transformation.
    pub fn on_object(&mut self, f: impl Fn(Buffer) -> Result<Buffer> + Send + Sync + 'static) {
        extern "C" fn call<F>(data: *mut c_void, obj: *mut LLVMMemoryBufferRef) -> LLVMErrorRef
        where
            F: Fn(Buffer) -> Result<Buffer> + Send + Sync + 'static,
        {
            // SAFETY: the JIT keeps the function. LLVM passes an owned buffer and
            // expects one back, or null with an error.
            unsafe {
                let f = &*data.cast::<F>();
                let out = f(Buffer::from_raw(*obj));
                *obj = std::ptr::null_mut();

                match out {
                    Ok(new) => {
                        *obj = new.into_raw();
                        std::ptr::null_mut()
                    }
                    Err(e) => e.into_raw(),
                }
            }
        }

        fn erase<F>(_: &F) -> LLVMOrcObjectTransformLayerTransformFunction
        where
            F: Fn(Buffer) -> Result<Buffer> + Send + Sync + 'static,
        {
            call::<F>
        }

        let raw = erase(&f);
        let data = self.keep(f);

        // SAFETY: the JIT keeps the function until it is disposed.
        unsafe {
            let layer = LLVMOrcLLJITGetObjTransformLayer(self.raw);
            LLVMOrcObjectTransformLayerSetTransform(layer, raw, data);
        }
    }

    /// Writes every object to a directory before it is linked.
    pub fn dump_objects(&mut self, dir: &str) {
        let dump = Mutex::new(Dump::new(dir, ""));

        self.on_object(move |obj| {
            dump.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .write(obj)
        });
    }

    /// Lets debuggers find the code.
    ///
    /// # Errors
    ///
    /// Fails if the target or object layer has no such support.
    pub fn enable_debug(&mut self) -> Result<()> {
        // SAFETY: the JIT is valid.
        unsafe { Error::check(LLVMOrcLLJITEnableDebugSupport(self.raw)) }
    }

    /// Releases all of the code, and reports errors that dropping would ignore.
    ///
    /// # Errors
    ///
    /// Fails if a part of the code cannot be released.
    pub fn close(self) -> Result<()> {
        let mut this = ManuallyDrop::new(self);

        // SAFETY: the JIT is owned, and neither it nor its fields are used again.
        // The callbacks are released after it.
        unsafe {
            let out = Error::check(this.dispose());
            std::ptr::drop_in_place(&mut this.lazy);
            std::ptr::drop_in_place(&mut this.keep);

            out
        }
    }

    /// Disposes the stubs and then the JIT.
    ///
    /// # Safety
    ///
    /// The JIT must not be used again.
    unsafe fn dispose(&mut self) -> LLVMErrorRef {
        self.lazy
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();

        // SAFETY: the JIT is owned.
        unsafe { LLVMOrcDisposeLLJIT(self.raw) }
    }
}

impl Drop for Jit {
    fn drop(&mut self) {
        // SAFETY: the JIT is not used again. The callbacks are dropped after this.
        unsafe { Error::discard(self.dispose()) }
    }
}

impl fmt::Debug for Jit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Jit({:?})", self.triple())
    }
}

/// Writes objects to files with unique names.
pub struct Dump(LLVMOrcDumpObjectsRef);

// SAFETY: the object only holds paths.
unsafe impl Send for Dump {}

impl Dump {
    /// Writes to a directory. An empty stem uses the identifier of each object.
    pub fn new(dir: &str, stem: &str) -> Self {
        // SAFETY: LLVM copies both strings.
        with_cstr(dir, |d| {
            with_cstr(stem, |s| unsafe { Self(LLVMOrcCreateDumpObjects(d, s)) })
        })
    }

    /// Writes an object and returns it.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be written.
    pub fn write(&mut self, obj: Buffer) -> Result<Buffer> {
        let mut raw = obj.into_raw();

        // SAFETY: LLVM borrows the buffer, or sets it to null on failure.
        unsafe {
            let out = Error::check(LLVMOrcDumpObjects_CallOperator(self.0, &mut raw));

            if raw.is_null() {
                return Err(out.err().unwrap_or_else(|| Error::new("no object")));
            }

            let obj = Buffer::from_raw(raw);
            out.map(|()| obj)
        }
    }
}

impl Drop for Dump {
    fn drop(&mut self) {
        // SAFETY: the object is owned.
        unsafe { LLVMOrcDisposeDumpObjects(self.0) }
    }
}

impl fmt::Debug for Dump {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Dump({:p})", self.0)
    }
}
