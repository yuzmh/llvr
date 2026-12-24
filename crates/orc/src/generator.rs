//! Generators, which define missing symbols on demand.

use std::{
    ffi::{c_int, c_void},
    fmt,
    marker::PhantomData,
    mem::ManuallyDrop,
};

use llvm_sys::{
    error::LLVMErrorRef,
    orc2::{lljit::*, *},
};
use llvr_core::{Error, Result, raw::with_cstr};

use crate::{Dylib, LLJIT, LookupKind, Name, jit::State};

/// Defines symbols that a library lacks when they are looked up.
pub struct Generator<'j> {
    raw: LLVMOrcDefinitionGeneratorRef,
    jit: LLVMOrcLLJITRef,
    life: PhantomData<&'j LLJIT>,
}

type Filter = Box<dyn Fn(&Name<'_>) -> bool + Send + Sync>;

extern "C" fn filter(data: *mut c_void, name: LLVMOrcSymbolStringPoolEntryRef) -> c_int {
    // SAFETY: the JIT keeps the filter, and LLVM lends the name.
    unsafe {
        let state = &*data.cast::<State<Filter>>();
        let session = LLVMOrcLLJITGetExecutionSession(state.jit);

        (state.f)(&Name::retain(name, session)) as c_int
    }
}

impl<'j> Generator<'j> {
    /// Takes ownership of a raw generator.
    ///
    /// # Contract
    ///
    /// `raw` must be a valid generator that nothing else disposes, and that only
    /// refers to `jit`.
    pub fn from_raw(raw: LLVMOrcDefinitionGeneratorRef, jit: &'j LLJIT) -> Self {
        Self {
            raw,
            jit: jit.as_raw(),
            life: PhantomData,
        }
    }

    /// Calls a function for the missing symbols.
    ///
    /// The function may add modules, objects and units to the library of the
    /// request. It need not define every symbol.
    pub fn new(
        jit: &'j LLJIT,
        f: impl Fn(Request<'_>) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        extern "C" fn call<F: Fn(Request<'_>) -> Result<()>>(
            _: LLVMOrcDefinitionGeneratorRef,
            data: *mut c_void,
            state: *mut LLVMOrcLookupStateRef,
            kind: LLVMOrcLookupKind,
            lib: LLVMOrcJITDylibRef,
            flags: LLVMOrcJITDylibLookupFlags,
            set: LLVMOrcCLookupSet,
            len: usize,
        ) -> LLVMErrorRef {
            // SAFETY: the state is alive until `dispose`, and the other arguments
            // are valid during the call.
            unsafe {
                let this = &*data.cast::<State<F>>();
                let session = LLVMOrcLLJITGetExecutionSession(this.jit);
                let names = (0..len)
                    .map(|i| {
                        let e = &*set.add(i);
                        let required = matches!(
                            e.LookupFlags,
                            LLVMOrcSymbolLookupFlags::LLVMOrcSymbolLookupFlagsRequiredSymbol
                        );

                        (Name::retain(e.Name, session), required)
                    })
                    .collect();
                let request = Request {
                    kind: kind.into(),
                    dylib: Dylib::from_raw(lib, this.jit),
                    all: matches!(
                        flags,
                        LLVMOrcJITDylibLookupFlags::LLVMOrcJITDylibLookupFlagsMatchAllSymbols
                    ),
                    names,
                    state,
                };
                let out = (this.f)(request);

                match out {
                    // A suspended lookup must not fail here as well.
                    Err(e) if (*state).is_null() => {
                        drop(e);
                        std::ptr::null_mut()
                    }
                    Err(e) => e.into_raw(),
                    Ok(()) => std::ptr::null_mut(),
                }
            }
        }

        extern "C" fn dispose<F>(data: *mut c_void) {
            // SAFETY: LLVM passes ownership of the state.
            drop(unsafe { Box::from_raw(data.cast::<State<F>>()) });
        }

        fn create<F: Fn(Request<'_>) -> Result<()>>(
            f: F,
            jit: LLVMOrcLLJITRef,
        ) -> LLVMOrcDefinitionGeneratorRef {
            let data = Box::into_raw(Box::new(State { f, jit }));

            // SAFETY: LLVM disposes the state with the generator.
            unsafe {
                LLVMOrcCreateCustomCAPIDefinitionGenerator(call::<F>, data.cast(), dispose::<F>)
            }
        }

        Self {
            raw: create(f, jit.as_raw()),
            jit: jit.as_raw(),
            life: PhantomData,
        }
    }

    /// Finds the symbols of this process that a filter accepts.
    ///
    /// The filter gets linker names, as [`LLJIT::mangle`] makes them.
    ///
    /// # Errors
    ///
    /// Fails if the process cannot be searched.
    pub fn process(
        jit: &'j LLJIT,
        accept: impl Fn(&Name<'_>) -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        let data = Self::keep_filter(jit, Box::new(accept));
        let mut raw = std::ptr::null_mut();

        // SAFETY: LLVM sets the result on success. The JIT keeps the filter.
        unsafe {
            Error::check(LLVMOrcCreateDynamicLibrarySearchGeneratorForProcess(
                &mut raw,
                jit.raw_prefix(),
                Some(filter),
                data,
            ))?;

            Ok(Self::from_raw(raw, jit))
        }
    }

    /// Finds the symbols of a dynamic library that a filter accepts.
    ///
    /// The filter gets linker names, as [`LLJIT::mangle`] makes them.
    ///
    /// # Contract
    ///
    /// Loading the library must be sound: this runs its initializers.
    ///
    /// # Errors
    ///
    /// Fails if the library cannot be loaded.
    pub fn library(
        jit: &'j LLJIT,
        path: &str,
        accept: impl Fn(&Name<'_>) -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        let data = Self::keep_filter(jit, Box::new(accept));
        let mut raw = std::ptr::null_mut();

        // SAFETY: LLVM sets the result on success. The JIT keeps the filter.
        with_cstr(path, |p| unsafe {
            Error::check(LLVMOrcCreateDynamicLibrarySearchGeneratorForPath(
                &mut raw,
                p,
                jit.raw_prefix(),
                Some(filter),
                data,
            ))?;

            Ok(Self::from_raw(raw, jit))
        })
    }

    fn keep_filter(jit: &LLJIT, f: Filter) -> *mut c_void {
        jit.keep(State {
            f,
            jit: jit.as_raw(),
        })
    }

    /// Links the members of a static library that define missing symbols.
    ///
    /// # Errors
    ///
    /// Fails if the file is not a static library of the target.
    pub fn archive(jit: &'j LLJIT, path: &str) -> Result<Self> {
        let mut raw = std::ptr::null_mut();

        // SAFETY: LLVM sets the result on success. The JIT owns the layer.
        with_cstr(path, |p| unsafe {
            let layer = LLVMOrcLLJITGetObjLinkingLayer(jit.as_raw());
            Error::check(LLVMOrcCreateStaticLibrarySearchGeneratorForPath(
                &mut raw, layer, p,
            ))?;

            Ok(Self::from_raw(raw, jit))
        })
    }

    /// Returns the raw generator.
    pub fn as_raw(&self) -> LLVMOrcDefinitionGeneratorRef {
        self.raw
    }

    pub(super) fn into_raw(self) -> LLVMOrcDefinitionGeneratorRef {
        ManuallyDrop::new(self).raw
    }

    #[track_caller]
    pub(super) fn expect_jit(&self, jit: LLVMOrcLLJITRef) {
        assert!(self.jit == jit, "the generator belongs to another JIT");
    }
}

impl Drop for Generator<'_> {
    fn drop(&mut self) {
        // SAFETY: the generator is owned.
        unsafe { LLVMOrcDisposeDefinitionGenerator(self.raw) }
    }
}

impl fmt::Debug for Generator<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Generator({:p})", self.raw)
    }
}

/// A lookup of symbols that a library lacks.
#[derive(Debug)]
pub struct Request<'a> {
    /// How the lookup treats missing symbols.
    pub kind: LookupKind,
    /// The library that should define the symbols.
    pub dylib: Dylib<'a>,
    /// Whether symbols that are not exported match.
    pub all: bool,
    /// The names, and whether each is required.
    pub names: Vec<(Name<'a>, bool)>,
    state: *mut LLVMOrcLookupStateRef,
}

impl Request<'_> {
    /// Suspends the lookup, so that another thread can define the symbols.
    ///
    /// The generator must return success afterwards: an error is ignored.
    ///
    /// # Contract
    ///
    /// The result must be resumed or dropped before the JIT is.
    pub fn suspend(self) -> Suspended {
        // SAFETY: the pointer is valid during the callback, which `self` cannot
        // outlive. Null tells LLVM that the state has moved.
        unsafe { Suspended(std::ptr::replace(self.state, std::ptr::null_mut())) }
    }
}

/// A suspended lookup. Dropping it makes the lookup fail.
pub struct Suspended(LLVMOrcLookupStateRef);

// SAFETY: LLVM allows any thread to continue a lookup.
unsafe impl Send for Suspended {}

impl Suspended {
    /// Continues the lookup, or makes it fail.
    pub fn resume(self, out: Result<()>) {
        let raw = ManuallyDrop::new(self).0;
        let err = out.map_or_else(Error::into_raw, |()| std::ptr::null_mut());

        // SAFETY: the state is owned, and LLVM takes ownership of the error.
        unsafe { LLVMOrcLookupStateContinueLookup(raw, err) }
    }
}

impl Drop for Suspended {
    fn drop(&mut self) {
        let err = Error::new("the lookup was abandoned").into_raw();

        // SAFETY: the state is owned, and LLVM takes ownership of the error.
        unsafe { LLVMOrcLookupStateContinueLookup(self.0, err) }
    }
}

impl fmt::Debug for Suspended {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Suspended({:p})", self.0)
    }
}
