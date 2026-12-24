//! Sessions, libraries, names and lookups.

use std::collections::HashSet;
use std::ffi::c_void;
use std::fmt;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::sync::mpsc;

use llvm_sys::error::LLVMErrorRef;
use llvm_sys::orc2::lljit::*;
use llvm_sys::orc2::*;
use llvr_core::raw::{ctext, with_cstr};
use llvr_core::{Buffer, Error, Result};
use llvr_exec::Symbol;

use crate::{Generator, LLJIT, SafeModule, Unit};

llvr_core::mirror! {
    /// How a lookup treats missing symbols.
    LookupKind = LLVMOrcLookupKind {
        Static = LLVMOrcLookupKindStatic,
        DlSym = LLVMOrcLookupKindDLSym,
    }
}

/// The linkage of a symbol.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SymbolFlags {
    /// The properties that every target has.
    pub generic: u8,
    /// The properties that the target defines.
    pub target: u8,
}

impl SymbolFlags {
    /// Visible to other libraries.
    pub const EXPORTED: Self =
        Self::of(LLVMJITSymbolGenericFlags::LLVMJITSymbolGenericFlagsExported);
    /// Overridden by a definition that is not weak.
    pub const WEAK: Self = Self::of(LLVMJITSymbolGenericFlags::LLVMJITSymbolGenericFlagsWeak);
    /// A function.
    pub const CALLABLE: Self =
        Self::of(LLVMJITSymbolGenericFlags::LLVMJITSymbolGenericFlagsCallable);
    /// Has no address: looking it up only runs its materializer. Lookups must
    /// not require it.
    pub const SIDE_EFFECTS: Self = Self::of(
        LLVMJITSymbolGenericFlags::LLVMJITSymbolGenericFlagsMaterializationSideEffectsOnly,
    );
    /// None of the properties.
    pub const NONE: Self = Self::of(LLVMJITSymbolGenericFlags::LLVMJITSymbolGenericFlagsNone);

    const fn of(flag: LLVMJITSymbolGenericFlags) -> Self {
        Self {
            generic: flag as u8,
            target: 0,
        }
    }

    /// Reports whether every property of `other` is set.
    pub const fn has(self, other: Self) -> bool {
        self.generic & other.generic == other.generic && self.target & other.target == other.target
    }

    pub(super) fn raw(self) -> LLVMJITSymbolFlags {
        LLVMJITSymbolFlags {
            GenericFlags: self.generic,
            TargetFlags: self.target,
        }
    }
}

impl From<&LLVMJITSymbolFlags> for SymbolFlags {
    fn from(raw: &LLVMJITSymbolFlags) -> Self {
        Self {
            generic: raw.GenericFlags,
            target: raw.TargetFlags,
        }
    }
}

impl std::ops::BitOr for SymbolFlags {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self {
            generic: self.generic | other.generic,
            target: self.target | other.target,
        }
    }
}

/// An interned linker name, which is compared by address.
///
/// It is reference counted by the session.
pub struct Name<'j> {
    raw: LLVMOrcSymbolStringPoolEntryRef,
    /// The owner, to reject names of other sessions.
    session: LLVMOrcExecutionSessionRef,
    life: PhantomData<&'j LLJIT>,
}

// SAFETY: the reference count is atomic, and the text never changes.
unsafe impl Send for Name<'_> {}
// SAFETY: as above.
unsafe impl Sync for Name<'_> {}

impl<'j> Name<'j> {
    /// Takes ownership of a reference to a raw name.
    ///
    /// # Safety
    ///
    /// `raw` must be a retained name of the session, which must outlive the
    /// inferred lifetime.
    pub unsafe fn from_raw(
        raw: LLVMOrcSymbolStringPoolEntryRef,
        session: LLVMOrcExecutionSessionRef,
    ) -> Self {
        Self {
            raw,
            session,
            life: PhantomData,
        }
    }

    /// Retains a name that is only borrowed.
    pub(super) unsafe fn retain(
        raw: LLVMOrcSymbolStringPoolEntryRef,
        session: LLVMOrcExecutionSessionRef,
    ) -> Self {
        // SAFETY: guaranteed by the caller.
        unsafe {
            LLVMOrcRetainSymbolStringPoolEntry(raw);
            Self::from_raw(raw, session)
        }
    }

    /// Releases ownership of a reference that a session is about to take.
    #[track_caller]
    pub(super) fn expect(
        self,
        session: LLVMOrcExecutionSessionRef,
    ) -> LLVMOrcSymbolStringPoolEntryRef {
        assert!(self.session == session, "`{self}` belongs to another JIT");

        self.into_raw()
    }

    /// Releases ownership of the reference.
    pub fn into_raw(self) -> LLVMOrcSymbolStringPoolEntryRef {
        ManuallyDrop::new(self).raw
    }

    /// Returns the raw name.
    pub fn as_raw(&self) -> LLVMOrcSymbolStringPoolEntryRef {
        self.raw
    }

    /// Returns the text.
    pub fn as_str(&self) -> &str {
        // SAFETY: the text lives as long as the reference.
        unsafe { ctext(LLVMOrcSymbolStringPoolEntryStr(self.raw)) }
    }
}

impl Clone for Name<'_> {
    fn clone(&self) -> Self {
        // SAFETY: the name is valid.
        unsafe { Self::retain(self.raw, self.session) }
    }
}

impl Drop for Name<'_> {
    fn drop(&mut self) {
        // SAFETY: the reference is owned.
        unsafe { LLVMOrcReleaseSymbolStringPoolEntry(self.raw) }
    }
}

impl PartialEq for Name<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}

impl Eq for Name<'_> {}

impl fmt::Display for Name<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for Name<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Name({:?})", self.as_str())
    }
}

/// Owns the libraries and names of a [`LLJIT`].
#[derive(Clone, Copy)]
pub struct Session<'j> {
    raw: LLVMOrcExecutionSessionRef,
    life: PhantomData<&'j LLJIT>,
}

impl<'j> Session<'j> {
    /// Wraps a raw session.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid session that outlives the inferred lifetime.
    pub unsafe fn from_raw(raw: LLVMOrcExecutionSessionRef) -> Self {
        Self {
            raw,
            life: PhantomData,
        }
    }

    /// Returns the raw session.
    pub fn as_raw(self) -> LLVMOrcExecutionSessionRef {
        self.raw
    }

    /// Interns a linker name. [`LLJIT::mangle`] makes one from a C name.
    pub fn intern(self, name: &str) -> Name<'j> {
        // SAFETY: the result is retained.
        with_cstr(name, |p| unsafe {
            Name::from_raw(LLVMOrcExecutionSessionIntern(self.raw, p), self.raw)
        })
    }

    /// Releases the names that nothing refers to.
    pub fn clear_names(self) {
        // SAFETY: the session owns the pool, which locks itself.
        unsafe {
            LLVMOrcSymbolStringPoolClearDeadEntries(LLVMOrcExecutionSessionGetSymbolStringPool(
                self.raw,
            ))
        }
    }

    /// Looks up names in several libraries, in order.
    ///
    /// The flag of a library includes symbols that are not exported. The flag of
    /// a name makes it required: others may be absent from the result. `f` is
    /// called once, possibly before this returns, or by the thread that finishes
    /// the last symbol.
    #[track_caller]
    pub fn lookup<F>(
        self,
        kind: LookupKind,
        order: &[(Dylib<'_>, bool)],
        names: Vec<(Name<'_>, bool)>,
        f: F,
    ) where
        F: FnOnce(Result<Vec<Found<'_>>>) + Send + 'static,
    {
        struct Lookup<F> {
            f: F,
            session: LLVMOrcExecutionSessionRef,
        }

        extern "C" fn call<F>(
            err: LLVMErrorRef,
            pairs: LLVMOrcCSymbolMapPairs,
            len: usize,
            data: *mut c_void,
        ) where
            F: FnOnce(Result<Vec<Found<'_>>>) + Send + 'static,
        {
            // SAFETY: LLVM calls this once with the boxed state, even if the
            // lookup failed, with an owned error, and symbols that are valid during the call.
            unsafe {
                let Lookup { f, session } = *Box::from_raw(data.cast::<Lookup<F>>());

                f(Error::check(err).map(|()| {
                    (0..len)
                        .map(|i| {
                            let pair = &*pairs.add(i);

                            Found {
                                name: Name::retain(pair.Name, session),
                                addr: pair.Sym.Address,
                                flags: (&pair.Sym.Flags).into(),
                            }
                        })
                        .collect()
                }));
            }
        }

        let mut order: Vec<_> = order
            .iter()
            .map(|(lib, all)| {
                assert!(
                    lib.session().raw == self.raw,
                    "the library belongs to another JIT"
                );

                LLVMOrcCJITDylibSearchOrderElement {
                    JD: lib.raw,
                    JDLookupFlags: lookup_flags(*all),
                }
            })
            .collect();
        let mut seen = HashSet::new();
        let mut names: Vec<_> = names
            .into_iter()
            // LLVM requires distinct names.
            .filter(|(name, _)| seen.insert(name.raw))
            .map(|(name, required)| LLVMOrcCLookupSetElement {
                Name: name.expect(self.raw),
                LookupFlags: if required {
                    LLVMOrcSymbolLookupFlags::LLVMOrcSymbolLookupFlagsRequiredSymbol
                } else {
                    LLVMOrcSymbolLookupFlags::LLVMOrcSymbolLookupFlagsWeaklyReferencedSymbol
                },
            })
            .collect();

        // SAFETY: the libraries belong to this session. LLVM takes the retained
        // names but not the arrays, and calls the function once.
        unsafe {
            LLVMOrcExecutionSessionLookup(
                self.raw,
                kind.into(),
                order.as_mut_ptr(),
                order.len(),
                names.as_mut_ptr(),
                names.len(),
                call::<F>,
                Box::into_raw(Box::new(Lookup {
                    f,
                    session: self.raw,
                }))
                .cast(),
            );
        }
    }

    pub(super) fn dylib(self, name: &str) -> Option<LLVMOrcJITDylibRef> {
        // SAFETY: the result is null if there is no such library.
        let raw = with_cstr(name, |p| unsafe {
            LLVMOrcExecutionSessionGetJITDylibByName(self.raw, p)
        });

        (!raw.is_null()).then_some(raw)
    }

    pub(super) fn add_dylib(self, name: &str) -> Result<LLVMOrcJITDylibRef> {
        self.expect_unused(name)?;
        let mut raw = std::ptr::null_mut();

        // SAFETY: LLVM sets the result on success.
        with_cstr(name, |p| unsafe {
            Error::check(LLVMOrcExecutionSessionCreateJITDylib(self.raw, &mut raw, p))
        })?;

        Ok(raw)
    }
}

impl Session<'_> {
    pub(super) fn add_bare_dylib(self, name: &str) -> Result<LLVMOrcJITDylibRef> {
        self.expect_unused(name)?;

        // SAFETY: no library has the name, as LLVM requires.
        Ok(with_cstr(name, |p| unsafe {
            LLVMOrcExecutionSessionCreateBareJITDylib(self.raw, p)
        }))
    }

    fn expect_unused(self, name: &str) -> Result<()> {
        if self.dylib(name).is_some() {
            return Err(Error::new(format!("a library is named `{name}`")));
        }

        Ok(())
    }
}

impl fmt::Debug for Session<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Session({:p})", self.raw)
    }
}

/// A symbol that a lookup has found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found<'j> {
    /// The linker name.
    pub name: Name<'j>,
    /// The address.
    pub addr: u64,
    /// The linkage.
    pub flags: SymbolFlags,
}

impl LLJIT {
    /// Reports errors that no caller can receive, instead of printing them.
    pub fn on_error(&mut self, f: impl Fn(Error) + Send + Sync + 'static) {
        extern "C" fn call<F: Fn(Error)>(data: *mut c_void, err: LLVMErrorRef) {
            // SAFETY: the JIT keeps the function, and the error is owned.
            unsafe {
                if let Err(e) = Error::check(err) {
                    (*data.cast::<F>())(e);
                }
            }
        }

        fn erase<F: Fn(Error)>(_: &F) -> LLVMOrcErrorReporterFunction {
            call::<F>
        }

        let raw = erase(&f);
        let data = self.keep(f);

        // SAFETY: the JIT keeps the function until it is disposed.
        unsafe { LLVMOrcExecutionSessionSetErrorReporter(self.session().raw, raw, data) }
    }
}

fn lookup_flags(all: bool) -> LLVMOrcJITDylibLookupFlags {
    if all {
        LLVMOrcJITDylibLookupFlags::LLVMOrcJITDylibLookupFlagsMatchAllSymbols
    } else {
        LLVMOrcJITDylibLookupFlags::LLVMOrcJITDylibLookupFlagsMatchExportedSymbolsOnly
    }
}

/// A set of symbols that link against each other, as in a dynamic library.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Dylib<'j> {
    raw: LLVMOrcJITDylibRef,
    jit: LLVMOrcLLJITRef,
    life: PhantomData<&'j LLJIT>,
}

impl<'j> Dylib<'j> {
    /// Wraps a raw library.
    ///
    /// # Safety
    ///
    /// `raw` must be a library of `jit`, which must outlive the inferred
    /// lifetime.
    pub unsafe fn from_raw(raw: LLVMOrcJITDylibRef, jit: LLVMOrcLLJITRef) -> Self {
        Self {
            raw,
            jit,
            life: PhantomData,
        }
    }

    /// Returns the raw library.
    pub fn as_raw(self) -> LLVMOrcJITDylibRef {
        self.raw
    }

    /// Returns the session that owns the library.
    pub fn session(self) -> Session<'j> {
        // SAFETY: the JIT owns the session.
        unsafe { Session::from_raw(LLVMOrcLLJITGetExecutionSession(self.jit)) }
    }

    #[track_caller]
    pub(super) fn expect_jit(self, jit: &LLJIT) {
        assert!(
            self.jit == jit.as_raw(),
            "the library belongs to another JIT"
        );
    }

    /// Adds a module, to be compiled when one of its symbols is looked up.
    ///
    /// # Errors
    ///
    /// Fails if a symbol is defined twice or the data layout is wrong.
    pub fn add_module(self, module: SafeModule) -> Result<()> {
        // SAFETY: LLVM takes ownership of the module even if it fails.
        unsafe {
            Error::check(LLVMOrcLLJITAddLLVMIRModule(
                self.jit,
                self.raw,
                module.into_raw(),
            ))
        }
    }

    /// Adds an object file, to be linked when one of its symbols is looked up.
    ///
    /// # Errors
    ///
    /// Fails if a symbol is defined twice or the file is malformed.
    pub fn add_object(self, obj: Buffer) -> Result<()> {
        // SAFETY: LLVM takes ownership of the buffer even if it fails.
        unsafe {
            Error::check(LLVMOrcLLJITAddObjectFile(
                self.jit,
                self.raw,
                obj.into_raw(),
            ))
        }
    }

    /// Adds an object file that [`LLJIT::on_object`] does not see.
    ///
    /// # Errors
    ///
    /// Fails as [`Dylib::add_object`] does.
    pub fn link_object(self, obj: Buffer) -> Result<()> {
        // SAFETY: the JIT owns the layer, which takes ownership of the buffer even
        // if it fails.
        unsafe {
            let layer = LLVMOrcLLJITGetObjLinkingLayer(self.jit);
            Error::check(LLVMOrcObjectLayerAddObjectFile(
                layer,
                self.raw,
                obj.into_raw(),
            ))
        }
    }

    /// Defines the symbols of a unit.
    ///
    /// # Errors
    ///
    /// Fails if a symbol is defined twice.
    #[track_caller]
    pub fn define(self, unit: Unit<'_>) -> Result<()> {
        unit.expect_jit(self.jit);
        let raw = unit.into_raw();

        // SAFETY: LLVM takes ownership of the unit only if it succeeds.
        unsafe {
            Error::check(LLVMOrcJITDylibDefine(self.raw, raw))
                .inspect_err(|_| LLVMOrcDisposeMaterializationUnit(raw))
        }
    }

    /// Asks a generator for symbols that have no definition.
    #[track_caller]
    pub fn attach(self, generator: Generator<'_>) {
        generator.expect_jit(self.jit);

        // SAFETY: LLVM takes ownership of the generator.
        unsafe { LLVMOrcJITDylibAddGenerator(self.raw, generator.into_raw()) }
    }

    /// Creates a tracker, whose code can be removed separately.
    pub fn tracker(self) -> Tracker<'j> {
        // SAFETY: the library is valid, and the result is retained.
        let raw = unsafe { LLVMOrcJITDylibCreateResourceTracker(self.raw) };

        Tracker {
            raw: Some(raw),
            lib: self,
        }
    }

    /// Returns the tracker of code that was added without one.
    pub fn default_tracker(self) -> Tracker<'j> {
        Tracker {
            raw: None,
            lib: self,
        }
    }

    /// Removes all code.
    ///
    /// # Safety
    ///
    /// The code must not be running, and no symbol from it may be used again. No
    /// other thread may use a tracker of the library during the call.
    ///
    /// # Errors
    ///
    /// Fails if a part of the code cannot be released.
    pub unsafe fn clear(self) -> Result<()> {
        // SAFETY: guaranteed by the caller.
        unsafe { Error::check(LLVMOrcJITDylibClear(self.raw)) }
    }
}

impl<'j> Dylib<'j> {
    /// Returns the address of a C symbol of this library, compiling it if needed.
    ///
    /// # Errors
    ///
    /// Fails if there is no such symbol, or if it cannot be compiled or linked.
    pub fn lookup(self, name: &str) -> Result<u64> {
        let session = self.session();
        let (send, recv) = mpsc::channel();

        // SAFETY: the result is retained.
        let name = with_cstr(name, |p| unsafe {
            Name::from_raw(LLVMOrcLLJITMangleAndIntern(self.jit, p), session.raw)
        });
        let names = vec![(name, true)];

        session.lookup(LookupKind::Static, &[(self, true)], names, move |found| {
            // The receiver waits until this is called.
            let _ = send.send(found.map(|list| list.first().map_or(0, |f| f.addr)));
        });

        recv.recv()
            .unwrap_or_else(|_| Err(Error::new("the lookup was abandoned")))
    }

    /// Returns a function or variable of this library, as [`LLJIT::get`] does.
    ///
    /// # Safety
    ///
    /// As for [`LLJIT::get`].
    ///
    /// # Errors
    ///
    /// Fails as [`Dylib::lookup`] does.
    pub unsafe fn get<T: Copy>(self, name: &str) -> Result<Symbol<'j, T>> {
        let addr = self.lookup(name)?;

        // SAFETY: guaranteed by the caller. The JIT keeps the code.
        unsafe { Symbol::new(addr) }
    }
}

impl fmt::Debug for Dylib<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Dylib({:p})", self.raw)
    }
}

/// Owns a part of the code of a library.
///
/// Dropping it keeps the code: only [`Tracker::remove`] releases it.
pub struct Tracker<'j> {
    /// A retained tracker, or `None` for the default of the library.
    ///
    /// LLVM documents that it retains the default tracker for the caller, but it
    /// does not, and LLVM-C cannot do so. It is looked up for each use instead.
    raw: Option<LLVMOrcResourceTrackerRef>,
    lib: Dylib<'j>,
}

impl Tracker<'_> {
    /// Returns the raw tracker.
    ///
    /// The one of a default tracker is only valid until the library is cleared or
    /// its default tracker is removed. It must not be released.
    pub fn as_raw(&self) -> LLVMOrcResourceTrackerRef {
        // SAFETY: the library is valid.
        self.raw
            .unwrap_or_else(|| unsafe { LLVMOrcJITDylibGetDefaultResourceTracker(self.lib.raw) })
    }

    /// Adds a module, as [`Dylib::add_module`] does.
    ///
    /// # Errors
    ///
    /// Fails if a symbol is defined twice or the data layout is wrong.
    pub fn add_module(&self, module: SafeModule) -> Result<()> {
        // SAFETY: LLVM takes ownership of the module even if it fails.
        unsafe {
            Error::check(LLVMOrcLLJITAddLLVMIRModuleWithRT(
                self.lib.jit,
                self.as_raw(),
                module.into_raw(),
            ))
        }
    }

    /// Adds an object file, as [`Dylib::add_object`] does.
    ///
    /// # Errors
    ///
    /// Fails if a symbol is defined twice or the file is malformed.
    pub fn add_object(&self, obj: Buffer) -> Result<()> {
        // SAFETY: LLVM takes ownership of the buffer even if it fails.
        unsafe {
            Error::check(LLVMOrcLLJITAddObjectFileWithRT(
                self.lib.jit,
                self.as_raw(),
                obj.into_raw(),
            ))
        }
    }

    /// Adds an object file, as [`Dylib::link_object`] does.
    ///
    /// # Errors
    ///
    /// Fails as [`Dylib::add_object`] does.
    pub fn link_object(&self, obj: Buffer) -> Result<()> {
        // SAFETY: as for the library.
        unsafe {
            let layer = LLVMOrcLLJITGetObjLinkingLayer(self.lib.jit);
            Error::check(LLVMOrcObjectLayerAddObjectFileWithRT(
                layer,
                self.as_raw(),
                obj.into_raw(),
            ))
        }
    }

    /// Moves all of the code to another tracker of the same library.
    ///
    /// # Panics
    ///
    /// Panics if the trackers belong to different libraries, or if this is the
    /// default tracker. LLVM would leave the library without a working one, and
    /// lookups of code that is added later would never finish.
    #[track_caller]
    pub fn transfer(self, to: &Tracker<'_>) {
        assert!(
            self.lib.raw == to.lib.raw,
            "the trackers belong to different libraries"
        );
        assert!(
            self.raw.is_some(),
            "the default tracker cannot be transferred"
        );

        // SAFETY: both trackers are valid and belong to one library.
        unsafe { LLVMOrcResourceTrackerTransferTo(self.as_raw(), to.as_raw()) }
    }

    /// Removes the code.
    ///
    /// # Safety
    ///
    /// The code must not be running, and no symbol from it may be used again. No
    /// other thread may use the same tracker during the call.
    ///
    /// # Errors
    ///
    /// Fails if a part of the code cannot be released.
    pub unsafe fn remove(self) -> Result<()> {
        // SAFETY: guaranteed by the caller.
        unsafe { Error::check(LLVMOrcResourceTrackerRemove(self.as_raw())) }
    }
}

impl Drop for Tracker<'_> {
    fn drop(&mut self) {
        if let Some(raw) = self.raw {
            // SAFETY: the reference is owned.
            unsafe { LLVMOrcReleaseResourceTracker(raw) }
        }
    }
}

impl fmt::Debug for Tracker<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Tracker({:p})", self.as_raw())
    }
}
