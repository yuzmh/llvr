//! Execution engines: MCJIT and the interpreter.
//!
//! ORC replaces them for new code, because it reports errors,
//! compiles lazily and removes code. The engines terminate the process if a
//! symbol cannot be resolved.

use std::cell::RefCell;
use std::ffi::{CString, c_char};
use std::fmt;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::ops::Deref;

use crate::{GenericValue, MemoryManager, Symbol, memory};
use llvm_sys::core::*;
use llvm_sys::execution_engine::*;
use llvm_sys::prelude::*;
use llvm_sys::target::LLVMCopyStringRepOfTargetData;
use llvr_core::raw::with_cstr;
use llvr_core::{Context, Error, Message, Module, Result};
use llvr_target::{CodeModel, Target, TargetMachine};

/// Settings of [`Engine::jit`].
#[derive(Clone, Copy, Debug)]
pub struct EngineOpts {
    /// The optimization level of the code generator, from 0 to 3.
    pub opt: u32,
    /// The distance that code may have from its symbols.
    pub code_model: CodeModel,
    /// Keeps the frame pointer in every function.
    pub frame_pointer: bool,
    /// Selects instructions faster, but less well.
    pub fast_isel: bool,
}

impl Default for EngineOpts {
    fn default() -> Self {
        Self {
            opt: 2,
            code_model: CodeModel::Jit,
            frame_pointer: false,
            fast_isel: false,
        }
    }
}

/// Runs the code of its modules.
///
/// It owns the modules. Generating code changes them, so they are only available
/// again once they are removed.
pub struct Engine<'c> {
    raw: LLVMExecutionEngineRef,
    modules: RefCell<Vec<LLVMModuleRef>>,
    life: PhantomData<&'c Context>,
}

impl<'c> Engine<'c> {
    /// Compiles a module for the host with MCJIT.
    ///
    /// # Errors
    ///
    /// Fails if LLVM does not support the host.
    pub fn jit(module: Module<'c>, opts: &EngineOpts) -> Result<Self> {
        Self::create_jit(module, opts, std::ptr::null_mut())
    }

    /// Compiles a module for the host into memory that a manager allocates.
    ///
    /// # Errors
    ///
    /// Fails if LLVM does not support the host.
    pub fn jit_with(
        module: Module<'c>,
        opts: &EngineOpts,
        memory: impl MemoryManager,
    ) -> Result<Self> {
        // SAFETY: the callbacks match the state, which LLVM destroys.
        let memory = unsafe {
            let calls = memory::callbacks();

            LLVMCreateSimpleMCJITMemoryManager(
                memory::into_raw(memory),
                calls.code,
                calls.data,
                calls.finalize,
                Some(calls.destroy),
            )
        };

        Self::create_jit(module, opts, memory)
    }

    fn create_jit(
        module: Module<'c>,
        opts: &EngineOpts,
        memory: LLVMMCJITMemoryManagerRef,
    ) -> Result<Self> {
        if let Err(e) = Target::init_native() {
            if !memory.is_null() {
                // SAFETY: the manager is owned and was not passed on.
                unsafe { LLVMDisposeMCJITMemoryManager(memory) };
            }

            return Err(e);
        }

        // SAFETY: LLVM initializes the options, and takes ownership of the memory
        // manager.
        Self::create(module, |out, raw, msg| unsafe {
            LLVMLinkInMCJIT();

            let mut o = std::mem::MaybeUninit::<LLVMMCJITCompilerOptions>::uninit();
            let size = size_of::<LLVMMCJITCompilerOptions>();
            LLVMInitializeMCJITCompilerOptions(o.as_mut_ptr(), size);

            let mut o = o.assume_init();
            o.OptLevel = opts.opt.min(3);
            o.CodeModel = opts.code_model.into();
            o.NoFramePointerElim = opts.frame_pointer.into();
            o.EnableFastISel = opts.fast_isel.into();
            o.MCJMM = memory;

            LLVMCreateMCJITCompilerForModule(out, raw, &mut o, size, msg)
        })
    }

    /// Interprets a module.
    ///
    /// # Errors
    ///
    /// Fails if the module cannot be read, or if LLVM does not support the host.
    pub fn interpreter(module: Module<'c>) -> Result<Self> {
        // LLVM looks up the target of the host, so it must be registered before,
        // not halfway by another thread.
        Target::init_native()?;

        // SAFETY: the arguments are valid.
        Self::create(module, |out, raw, msg| unsafe {
            LLVMLinkInInterpreter();
            LLVMCreateInterpreterForModule(out, raw, msg)
        })
    }

    fn create(
        module: Module<'c>,
        f: impl FnOnce(*mut LLVMExecutionEngineRef, LLVMModuleRef, *mut *mut c_char) -> LLVMBool,
    ) -> Result<Self> {
        let module = module.into_raw();
        let mut raw = std::ptr::null_mut();
        let mut msg = std::ptr::null_mut();

        // LLVM takes ownership of the module even if it fails.
        if f(&mut raw, module, &mut msg) != 0 {
            // SAFETY: LLVM sets an owned message on failure.
            let msg = unsafe { Message::from_raw(msg) };

            return Err(Error::new(msg.to_string()));
        }

        Ok(Self {
            raw,
            modules: RefCell::new(vec![module]),
            life: PhantomData,
        })
    }

    /// Returns the raw engine.
    pub fn as_raw(&self) -> LLVMExecutionEngineRef {
        self.raw
    }

    /// Returns the data layout, which added modules must use or leave empty.
    pub fn layout(&self) -> Message {
        // SAFETY: the engine owns the layout, and the string is owned.
        unsafe {
            Message::from_raw(LLVMCopyStringRepOfTargetData(
                LLVMGetExecutionEngineTargetData(self.raw),
            ))
        }
    }

    /// Returns the machine that code is generated for, unless this interprets.
    pub fn machine(&self) -> Option<impl Deref<Target = TargetMachine> + '_> {
        // SAFETY: the engine owns the machine, so it is never dropped here.
        unsafe {
            let raw = LLVMGetExecutionEngineTargetMachine(self.raw);

            (!raw.is_null()).then(|| Borrowed {
                machine: ManuallyDrop::new(TargetMachine::from_raw(raw)),
                life: PhantomData,
            })
        }
    }

    /// Adds a module.
    ///
    /// # Errors
    ///
    /// Fails if the data layout differs.
    pub fn add_module(&self, module: Module<'c>) -> Result<()> {
        let layout = module.layout();

        if !layout.is_empty() && *self.layout() != *layout {
            return Err(Error::new("the module has another data layout"));
        }

        let raw = module.into_raw();
        self.modules.borrow_mut().push(raw);

        // SAFETY: LLVM takes ownership of the module.
        unsafe { LLVMAddModule(self.raw, raw) };

        Ok(())
    }

    /// Removes the first module with a name and returns it.
    ///
    /// Code that was generated from it stays valid.
    ///
    /// # Errors
    ///
    /// Fails if there is no such module.
    pub fn remove_module(&self, name: &str) -> Result<Module<'c>> {
        let mut modules = self.modules.borrow_mut();
        let index = modules
            .iter()
            .position(|raw| {
                // SAFETY: the module is valid and only borrowed.
                let module = ManuallyDrop::new(unsafe { Module::from_raw(*raw) });

                module.name() == name
            })
            .ok_or_else(|| Error::new(format!("no module is named `{name}`")))?;
        let raw = modules.remove(index);
        let mut out = std::ptr::null_mut();

        // SAFETY: the engine owns the module. It always succeeds, and passes
        // ownership to the caller.
        unsafe {
            LLVMRemoveModule(self.raw, raw, &mut out, std::ptr::null_mut());

            Ok(Module::from_raw(out))
        }
    }

    /// Sets the address of a global value instead of resolving it.
    ///
    /// # Errors
    ///
    /// Fails if no module has a function or variable with the name.
    pub fn map(&self, name: &str, addr: u64) -> Result<()> {
        let addr = std::ptr::with_exposed_provenance_mut(addr as usize);
        let modules = self.modules.borrow();

        // SAFETY: the modules are valid, and LLVM only stores the address.
        let found = with_cstr(name, |p| unsafe {
            modules
                .iter()
                .flat_map(|m| [LLVMGetNamedFunction(*m, p), LLVMGetNamedGlobal(*m, p)])
                .find(|v| !v.is_null())
                .map(|v| LLVMAddGlobalMapping(self.raw, v, addr))
        });

        found.ok_or_else(|| Error::new(format!("no global is named `{name}`")))
    }

    /// Returns the definition of a function.
    fn find(&self, name: &str) -> Result<LLVMValueRef> {
        let mut raw = std::ptr::null_mut();

        // SAFETY: LLVM sets the result on success.
        let failed = with_cstr(name, |p| unsafe { LLVMFindFunction(self.raw, p, &mut raw) });

        if failed != 0 {
            return Err(Error::new(format!("no definition of `{name}`")));
        }

        Ok(raw)
    }

    /// Returns the address of a function or variable, compiling it if needed.
    ///
    /// The interpreter has no code, so it only knows variables.
    ///
    /// The process is terminated if the code refers to an unknown symbol.
    pub fn address(&self, name: &str) -> Option<u64> {
        if self.machine().is_some() {
            // SAFETY: the engine is valid. Both lookups yield zero on failure.
            let addr = with_cstr(name, |p| unsafe {
                match LLVMGetFunctionAddress(self.raw, p) {
                    0 => LLVMGetGlobalValueAddress(self.raw, p),
                    addr => addr,
                }
            });

            return (addr != 0).then_some(addr);
        }

        let modules = self.modules.borrow();

        // SAFETY: the interpreter allocates every variable that is defined when
        // its module is added.
        with_cstr(name, |p| unsafe {
            let raw = modules
                .iter()
                .map(|m| LLVMGetNamedGlobal(*m, p))
                .find(|v| !v.is_null() && LLVMIsDeclaration(*v) == 0)?;

            Some(LLVMGetPointerToGlobal(self.raw, raw) as usize as u64)
        })
    }

    /// Returns a function or variable, compiling it if needed.
    ///
    /// `T` is a function pointer such as `extern "C" fn(i32) -> i32`, or a raw
    /// pointer to a variable.
    ///
    /// # Safety
    ///
    /// `T` must match the symbol, and calling a function must not cause undefined
    /// behavior.
    ///
    /// # Errors
    ///
    /// Fails if there is no such symbol.
    pub unsafe fn get<T: Copy>(&self, name: &str) -> Result<Symbol<'_, T>> {
        let addr = self
            .address(name)
            .ok_or_else(|| Error::new(format!("no address of `{name}`")))?;

        // SAFETY: guaranteed by the caller. The engine keeps code and data.
        unsafe { Symbol::new(addr) }
    }

    /// Runs a function.
    ///
    /// MCJIT only supports the signatures of `main` and functions without
    /// parameters, and terminates the process for others: use [`Engine::get`].
    ///
    /// # Safety
    ///
    /// The arguments must match the parameters, and the function must not cause
    /// undefined behavior.
    ///
    /// # Errors
    ///
    /// Fails if there is no such definition, or if the number of arguments is
    /// wrong.
    pub unsafe fn run(&self, name: &str, args: &[&GenericValue]) -> Result<GenericValue> {
        let func = self.find(name)?;

        // SAFETY: the function is valid.
        let params = unsafe { LLVMCountParams(func) } as usize;

        if args.len() < params {
            return Err(Error::new(format!("`{name}` has {params} parameters")));
        }

        let mut args: Vec<_> = args.iter().map(|a| a.as_raw()).collect();

        // SAFETY: guaranteed by the caller. The arguments are borrowed, and the
        // result is owned.
        Ok(unsafe {
            GenericValue::from_raw(LLVMRunFunction(
                self.raw,
                func,
                args.len() as u32,
                args.as_mut_ptr(),
            ))
        })
    }

    /// Runs a function with the signature of `main` and returns its exit code.
    ///
    /// # Safety
    ///
    /// The function must have the signature of `main`, and must not cause
    /// undefined behavior.
    ///
    /// # Errors
    ///
    /// Fails if there is no such definition.
    ///
    /// # Panics
    ///
    /// Panics if a string contains a NUL byte.
    pub unsafe fn run_main(&self, name: &str, args: &[&str], env: &[&str]) -> Result<i32> {
        let func = self.find(name)?;
        let own = |list: &[&str]| -> Vec<CString> {
            list.iter()
                .map(|s| CString::new(*s).expect("the string contains a NUL byte"))
                .collect()
        };
        let (args, env) = (own(args), own(env));
        let argv: Vec<_> = args.iter().map(|s| s.as_ptr()).collect();
        let envp: Vec<_> = env
            .iter()
            .map(|s| s.as_ptr())
            .chain([std::ptr::null()])
            .collect();

        // SAFETY: guaranteed by the caller. LLVM copies the strings.
        Ok(unsafe {
            LLVMRunFunctionAsMain(
                self.raw,
                func,
                argv.len() as u32,
                argv.as_ptr(),
                envp.as_ptr(),
            )
        })
    }

    /// Runs the static constructors of every module.
    ///
    /// # Safety
    ///
    /// They must not cause undefined behavior.
    pub unsafe fn run_constructors(&self) {
        // SAFETY: guaranteed by the caller.
        unsafe { LLVMRunStaticConstructors(self.raw) }
    }

    /// Runs the static destructors of every module.
    ///
    /// # Safety
    ///
    /// They must not cause undefined behavior.
    pub unsafe fn run_destructors(&self) {
        // SAFETY: guaranteed by the caller.
        unsafe { LLVMRunStaticDestructors(self.raw) }
    }

    /// Returns and clears the last error of the engine.
    pub fn take_error(&self) -> Option<Error> {
        let mut msg = std::ptr::null_mut();

        // SAFETY: LLVM sets an owned message if there is an error.
        unsafe {
            if LLVMExecutionEngineGetErrMsg(self.raw, &mut msg) == 0 {
                return None;
            }

            Some(Error::new(Message::from_raw(msg).to_string()))
        }
    }
}

impl Drop for Engine<'_> {
    fn drop(&mut self) {
        // SAFETY: the engine is owned, and it owns its modules.
        unsafe { LLVMDisposeExecutionEngine(self.raw) }
    }
}

impl fmt::Debug for Engine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Engine({:p})", self.raw)
    }
}

/// A machine that an engine owns.
struct Borrowed<'e> {
    machine: ManuallyDrop<TargetMachine>,
    life: PhantomData<&'e ()>,
}

impl Deref for Borrowed<'_> {
    type Target = TargetMachine;

    fn deref(&self) -> &TargetMachine {
        &self.machine
    }
}
