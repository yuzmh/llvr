//! Definitions that callbacks materialize.

use std::ffi::c_void;
use std::fmt;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;

use llvm_sys::orc2::lljit::*;
use llvm_sys::orc2::*;
use llvr_core::raw::with_cstr;
use llvr_core::{Buffer, Error, Result};

use crate::{Dylib, LLJIT, Name, SafeModule, SymbolFlags};

/// Provides the definitions of a [`Unit`] when one of them is looked up.
pub trait Materializer: Send + 'static {
    /// Defines every symbol of the responsibility, or fails.
    ///
    /// It runs on the thread that needs a symbol.
    fn materialize(self: Box<Self>, resp: Responsibility<'_>);

    /// Drops a weak symbol, because another definition overrides it.
    fn discard(&mut self, name: &Name<'_>) {
        let _ = name;
    }
}

impl<F: FnOnce(Responsibility<'_>) + Send + 'static> Materializer for F {
    fn materialize(self: Box<Self>, resp: Responsibility<'_>) {
        self(resp);
    }
}

/// The materializer with the JIT that calls it.
struct State {
    run: Box<dyn Materializer>,
    jit: LLVMOrcLLJITRef,
}

/// Defines symbols of one JIT.
pub struct Unit<'j> {
    raw: LLVMOrcMaterializationUnitRef,
    jit: LLVMOrcLLJITRef,
    names: Vec<LLVMOrcSymbolStringPoolEntryRef>,
    life: PhantomData<&'j LLJIT>,
}

impl<'j> Unit<'j> {
    /// Defines symbols with fixed addresses.
    #[track_caller]
    pub fn absolute(jit: &'j LLJIT, symbols: Vec<(Name<'j>, u64, SymbolFlags)>) -> Self {
        let mut raw: Vec<_> = symbols
            .into_iter()
            .map(|(name, addr, flags)| pair(name.expect(jit.session().as_raw()), addr, flags))
            .collect();
        let names = raw.iter().map(|p| p.Name).collect();

        // SAFETY: LLVM takes the retained names, but not the array.
        let unit = unsafe { LLVMOrcAbsoluteSymbols(raw.as_mut_ptr(), raw.len()) };

        // SAFETY: the unit is owned and defines the names.
        unsafe { Self::from_parts(unit, jit, names) }
    }

    /// Defines symbols that a materializer provides on demand.
    ///
    /// `init` runs static initializers. It must be one of the symbols, with
    /// [`SymbolFlags::SIDE_EFFECTS`].
    #[track_caller]
    pub fn new(
        jit: &'j LLJIT,
        name: &str,
        symbols: Vec<(Name<'j>, SymbolFlags)>,
        init: Option<Name<'j>>,
        run: impl Materializer,
    ) -> Self {
        extern "C" fn materialize(data: *mut c_void, raw: LLVMOrcMaterializationResponsibilityRef) {
            // SAFETY: LLVM passes ownership of the state and the responsibility.
            unsafe {
                let state = Box::from_raw(data.cast::<State>());
                let resp = Responsibility::from_raw(raw, state.jit);
                state.run.materialize(resp);
            }
        }

        extern "C" fn discard(
            data: *mut c_void,
            _: LLVMOrcJITDylibRef,
            name: LLVMOrcSymbolStringPoolEntryRef,
        ) {
            // SAFETY: the state is alive until it is materialized or destroyed,
            // and LLVM only lends the name.
            unsafe {
                let state = &mut *data.cast::<State>();
                let session = LLVMOrcLLJITGetExecutionSession(state.jit);
                state.run.discard(&Name::retain(name, session));
            }
        }

        extern "C" fn destroy(data: *mut c_void) {
            // SAFETY: LLVM passes ownership of the state.
            drop(unsafe { Box::from_raw(data.cast::<State>()) });
        }

        if let Some(init) = &init {
            assert!(
                symbols
                    .iter()
                    .any(|(n, f)| n == init && f.has(SymbolFlags::SIDE_EFFECTS)),
                "the initializer must be a symbol with side effects"
            );
        }

        let session = jit.session().as_raw();
        let mut raw: Vec<_> = symbols
            .into_iter()
            .map(|(name, flags)| LLVMOrcCSymbolFlagsMapPair {
                Name: name.expect(session),
                Flags: flags.raw(),
            })
            .collect();
        let names = raw.iter().map(|p| p.Name).collect();
        let init = init.map_or(std::ptr::null_mut(), |n| n.expect(session));
        let state = Box::new(State {
            run: Box::new(run),
            jit: jit.as_raw(),
        });

        // SAFETY: LLVM takes the retained names but not the array, and passes the
        // state to exactly one of `materialize` and `destroy`.
        let unit = with_cstr(name, |p| unsafe {
            LLVMOrcCreateCustomMaterializationUnit(
                p,
                Box::into_raw(state).cast(),
                raw.as_mut_ptr(),
                raw.len(),
                init,
                materialize,
                discard,
                destroy,
            )
        });

        // SAFETY: the unit is owned and defines the names.
        unsafe { Self::from_parts(unit, jit, names) }
    }

    /// Wraps an owned unit that defines the names.
    pub(super) unsafe fn from_parts(
        raw: LLVMOrcMaterializationUnitRef,
        jit: &'j LLJIT,
        names: Vec<LLVMOrcSymbolStringPoolEntryRef>,
    ) -> Self {
        Self {
            raw,
            jit: jit.as_raw(),
            names,
            life: PhantomData,
        }
    }

    /// Returns the raw unit.
    pub fn as_raw(&self) -> LLVMOrcMaterializationUnitRef {
        self.raw
    }

    pub(super) fn into_raw(self) -> LLVMOrcMaterializationUnitRef {
        let mut this = ManuallyDrop::new(self);
        this.names = Vec::new();

        this.raw
    }

    #[track_caller]
    pub(super) fn expect_jit(&self, jit: LLVMOrcLLJITRef) {
        assert!(self.jit == jit, "the unit belongs to another JIT");
    }
}

impl Drop for Unit<'_> {
    fn drop(&mut self) {
        // SAFETY: the unit is owned.
        unsafe { LLVMOrcDisposeMaterializationUnit(self.raw) }
    }
}

impl fmt::Debug for Unit<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Unit({:p})", self.raw)
    }
}

fn pair(
    name: LLVMOrcSymbolStringPoolEntryRef,
    addr: u64,
    flags: SymbolFlags,
) -> LLVMOrcCSymbolMapPair {
    LLVMOrcCSymbolMapPair {
        Name: name,
        Sym: LLVMJITEvaluatedSymbol {
            Address: addr,
            Flags: flags.raw(),
        },
    }
}

/// Symbols that depend on the same symbols.
#[derive(Clone, Debug, Default)]
pub struct DependenceGroup<'a> {
    /// The symbols of the responsibility.
    pub symbols: Vec<Name<'a>>,
    /// What each of them needs before it can be used.
    pub needs: Vec<(Dylib<'a>, Vec<Name<'a>>)>,
}

/// The duty to define symbols.
///
/// Dropping it without emitting the symbols makes their lookups fail.
pub struct Responsibility<'a> {
    raw: LLVMOrcMaterializationResponsibilityRef,
    jit: LLVMOrcLLJITRef,
    /// Names that have an address.
    done: Vec<LLVMOrcSymbolStringPoolEntryRef>,
    life: PhantomData<&'a LLJIT>,
}

// SAFETY: the session synchronizes every operation, and `done` only holds
// addresses for comparison.
unsafe impl Send for Responsibility<'_> {}

impl<'a> Responsibility<'a> {
    /// Takes ownership of a raw responsibility.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid responsibility of `jit`, without resolved symbols,
    /// that nothing else disposes. The JIT must outlive the inferred lifetime.
    pub unsafe fn from_raw(
        raw: LLVMOrcMaterializationResponsibilityRef,
        jit: LLVMOrcLLJITRef,
    ) -> Self {
        Self {
            raw,
            jit,
            done: Vec::new(),
            life: PhantomData,
        }
    }

    /// Releases ownership of the raw responsibility.
    pub fn into_raw(self) -> LLVMOrcMaterializationResponsibilityRef {
        let mut this = ManuallyDrop::new(self);
        this.done = Vec::new();

        this.raw
    }

    /// Returns the raw responsibility.
    pub fn as_raw(&self) -> LLVMOrcMaterializationResponsibilityRef {
        self.raw
    }

    fn session(&self) -> LLVMOrcExecutionSessionRef {
        // SAFETY: the responsibility is valid.
        unsafe { LLVMOrcMaterializationResponsibilityGetExecutionSession(self.raw) }
    }

    fn name(&self, raw: LLVMOrcSymbolStringPoolEntryRef) -> Name<'a> {
        // SAFETY: callers pass a valid name of the session.
        unsafe { Name::retain(raw, self.session()) }
    }

    /// Returns the library that gets the symbols.
    pub fn dylib(&self) -> Dylib<'a> {
        // SAFETY: the JIT owns the library.
        unsafe {
            Dylib::from_raw(
                LLVMOrcMaterializationResponsibilityGetTargetDylib(self.raw),
                self.jit,
            )
        }
    }

    /// Returns the symbols that are left to define.
    pub fn symbols(&self) -> Vec<(Name<'a>, SymbolFlags)> {
        let mut len = 0;

        // SAFETY: LLVM returns an owned array of borrowed names.
        unsafe {
            let raw = LLVMOrcMaterializationResponsibilityGetSymbols(self.raw, &mut len);
            let out = (0..len)
                .map(|i| {
                    let pair = &*raw.add(i);
                    (self.name(pair.Name), (&pair.Flags).into())
                })
                .collect();
            LLVMOrcDisposeCSymbolFlagsMap(raw);

            out
        }
    }

    /// Returns the symbols that a lookup waits for.
    pub fn requested(&self) -> Vec<Name<'a>> {
        let mut len = 0;

        // SAFETY: LLVM returns an owned array of borrowed names.
        unsafe {
            let raw = LLVMOrcMaterializationResponsibilityGetRequestedSymbols(self.raw, &mut len);
            let out = (0..len).map(|i| self.name(*raw.add(i))).collect();
            LLVMOrcDisposeSymbols(raw);

            out
        }
    }

    /// Returns the symbol that runs static initializers.
    pub fn initializer(&self) -> Option<Name<'a>> {
        // SAFETY: the result is null or a borrowed name.
        let raw = unsafe { LLVMOrcMaterializationResponsibilityGetInitializerSymbol(self.raw) };

        (!raw.is_null()).then(|| self.name(raw))
    }

    /// Sets the addresses of symbols.
    ///
    /// # Panics
    ///
    /// Panics if a symbol is not part of the responsibility, already has an
    /// address, or only has side effects.
    ///
    /// # Errors
    ///
    /// Fails if the library was cleared in the meantime.
    #[track_caller]
    pub fn resolve(&mut self, addrs: &[(&Name<'_>, u64)]) -> Result<()> {
        let symbols = self.symbols();
        let mut raw = Vec::with_capacity(addrs.len());

        for (name, _) in addrs {
            let flags = self.expect_open(&symbols, name);
            assert!(
                !flags.has(SymbolFlags::SIDE_EFFECTS),
                "`{name}` has no address"
            );
            self.done.push(name.as_raw());
        }

        for (name, addr) in addrs {
            let flags = self.expect_flags(&symbols, name);
            raw.push(pair((*name).clone().into_raw(), *addr, flags));
        }

        // SAFETY: the symbols belong to the responsibility and have no address.
        // LLVM takes the retained names, but not the array.
        unsafe {
            Error::check(LLVMOrcMaterializationResponsibilityNotifyResolved(
                self.raw,
                raw.as_mut_ptr(),
                raw.len(),
            ))
        }
    }

    #[track_caller]
    fn expect_flags(&self, symbols: &[(Name<'_>, SymbolFlags)], name: &Name<'_>) -> SymbolFlags {
        symbols
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, f)| *f)
            .unwrap_or_else(|| panic!("`{name}` is not part of the responsibility"))
    }

    /// Checks that a symbol has no address yet and returns its flags.
    #[track_caller]
    fn expect_open(&self, symbols: &[(Name<'_>, SymbolFlags)], name: &Name<'_>) -> SymbolFlags {
        assert!(
            !self.done.contains(&name.as_raw()),
            "`{name}` already has an address"
        );

        self.expect_flags(symbols, name)
    }

    /// Completes the symbols, which need nothing else.
    ///
    /// # Panics
    ///
    /// Panics if a symbol has no address.
    ///
    /// # Errors
    ///
    /// Fails if the library was cleared in the meantime.
    #[track_caller]
    pub fn emit(self) -> Result<()> {
        // SAFETY: there are no groups.
        unsafe { self.emit_with(Vec::new()) }
    }

    /// Completes the symbols, which become usable with everything they need.
    ///
    /// # Panics
    ///
    /// Panics if a symbol has no address.
    ///
    /// # Safety
    ///
    /// Every symbol of the groups must be part of the responsibility and in one
    /// group only. Everything they need must have been looked up, and must not
    /// have been removed.
    ///
    /// # Errors
    ///
    /// Fails if a needed symbol has failed, or if the library was cleared in the
    /// meantime.
    #[track_caller]
    pub unsafe fn emit_with(self, groups: Vec<DependenceGroup<'_>>) -> Result<()> {
        for (name, flags) in self.symbols() {
            assert!(
                flags.has(SymbolFlags::SIDE_EFFECTS) || self.done.contains(&name.as_raw()),
                "`{name}` has no address"
            );
        }

        // The arrays stay alive until LLVM has read them.
        let mut lists: Vec<_> = groups
            .into_iter()
            .map(|g| {
                let symbols = raw_names(g.symbols);
                let needs: Vec<_> = g
                    .needs
                    .into_iter()
                    .map(|(lib, names)| (lib.as_raw(), raw_names(names)))
                    .collect();

                (symbols, needs)
            })
            .collect();
        let mut needs: Vec<Vec<_>> = lists
            .iter_mut()
            .map(|(_, needs)| {
                needs
                    .iter_mut()
                    .map(|(lib, names)| LLVMOrcCDependenceMapPair {
                        JD: *lib,
                        Names: list(names),
                    })
                    .collect()
            })
            .collect();
        let mut raw: Vec<_> = lists
            .iter_mut()
            .zip(&mut needs)
            .map(|((symbols, _), needs)| LLVMOrcCSymbolDependenceGroup {
                Symbols: list(symbols),
                Dependencies: needs.as_mut_ptr(),
                NumDependencies: needs.len(),
            })
            .collect();

        // SAFETY: every symbol is resolved, and the caller vouches for the groups.
        // LLVM takes the retained names, but not the arrays.
        unsafe {
            Error::check(LLVMOrcMaterializationResponsibilityNotifyEmitted(
                self.raw,
                raw.as_mut_ptr(),
                raw.len(),
            ))?;
            LLVMOrcDisposeMaterializationResponsibility(self.into_raw());
        }

        Ok(())
    }

    /// Links an object that defines the symbols.
    ///
    /// # Safety
    ///
    /// The object must define exactly the symbols of the responsibility, and none
    /// of them may have an address yet.
    pub unsafe fn emit_object(self, obj: Buffer) {
        // SAFETY: the layer takes ownership of the responsibility and the buffer.
        unsafe {
            let layer = LLVMOrcLLJITGetObjLinkingLayer(self.jit);
            LLVMOrcObjectLayerEmit(layer, self.into_raw(), obj.into_raw());
        }
    }

    /// Compiles a module that defines the symbols.
    ///
    /// # Safety
    ///
    /// The module must define exactly the symbols of the responsibility, and none
    /// of them may have an address yet.
    pub unsafe fn emit_module(self, module: SafeModule) {
        // SAFETY: the layer takes ownership of the responsibility and the module.
        unsafe {
            let layer = LLVMOrcLLJITGetIRTransformLayer(self.jit);
            LLVMOrcIRTransformLayerEmit(layer, self.into_raw(), module.into_raw());
        }
    }

    /// Makes every lookup of the symbols fail.
    pub fn fail(self) {
        drop(self);
    }

    /// Takes over symbols that were not declared, such as generated constants.
    ///
    /// Weak symbols that are already defined are ignored.
    ///
    /// # Errors
    ///
    /// Fails if a symbol is defined twice.
    #[track_caller]
    pub fn claim(&self, symbols: Vec<(Name<'_>, SymbolFlags)>) -> Result<()> {
        let mut raw: Vec<_> = symbols
            .into_iter()
            .map(|(name, flags)| LLVMOrcCSymbolFlagsMapPair {
                Name: name.expect(self.session()),
                Flags: flags.raw(),
            })
            .collect();

        // SAFETY: LLVM takes the retained names, but not the array.
        unsafe {
            Error::check(LLVMOrcMaterializationResponsibilityDefineMaterializing(
                self.raw,
                raw.as_mut_ptr(),
                raw.len(),
            ))
        }
    }

    /// Leaves the symbols of a unit to that unit.
    ///
    /// # Panics
    ///
    /// Panics if a symbol of the unit is not part of the responsibility or
    /// already has an address.
    ///
    /// # Errors
    ///
    /// Fails if the library was cleared in the meantime.
    #[track_caller]
    pub fn replace(&mut self, unit: Unit<'_>) -> Result<()> {
        unit.expect_jit(self.jit);
        let symbols = self.symbols();

        for raw in &unit.names {
            self.expect_open(&symbols, &self.name(*raw));
        }

        // SAFETY: the symbols belong to the responsibility and have no address.
        // LLVM takes ownership of the unit.
        unsafe {
            Error::check(LLVMOrcMaterializationResponsibilityReplace(
                self.raw,
                unit.into_raw(),
            ))
        }
    }

    /// Splits off the responsibility for some symbols.
    ///
    /// # Panics
    ///
    /// Panics if a symbol is not part of the responsibility or already has an
    /// address.
    ///
    /// # Errors
    ///
    /// Fails if the library was cleared in the meantime.
    #[track_caller]
    pub fn delegate(&mut self, names: Vec<Name<'_>>) -> Result<Self> {
        let symbols = self.symbols();

        for name in &names {
            self.expect_open(&symbols, name);
        }

        let mut names = raw_names(names);
        let mut raw = std::ptr::null_mut();

        // SAFETY: the symbols belong to the responsibility and have no address.
        // LLVM takes the retained names, but not the array.
        unsafe {
            Error::check(LLVMOrcMaterializationResponsibilityDelegate(
                self.raw,
                names.as_mut_ptr(),
                names.len(),
                &mut raw,
            ))?;

            Ok(Self::from_raw(raw, self.jit))
        }
    }
}

fn raw_names(names: Vec<Name<'_>>) -> Vec<LLVMOrcSymbolStringPoolEntryRef> {
    names.into_iter().map(Name::into_raw).collect()
}

fn list(names: &mut [LLVMOrcSymbolStringPoolEntryRef]) -> LLVMOrcCSymbolsList {
    LLVMOrcCSymbolsList {
        Symbols: names.as_mut_ptr(),
        Length: names.len(),
    }
}

impl Drop for Responsibility<'_> {
    fn drop(&mut self) {
        // SAFETY: the responsibility is owned, and its symbols are not emitted.
        // LLVM requires them to fail before it is disposed.
        unsafe {
            LLVMOrcMaterializationResponsibilityFailMaterialization(self.raw);
            LLVMOrcDisposeMaterializationResponsibility(self.raw);
        }
    }
}

impl fmt::Debug for Responsibility<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Responsibility({:p})", self.raw)
    }
}
