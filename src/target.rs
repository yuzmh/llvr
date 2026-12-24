//! Targets and code generation.

use std::fmt;
use std::path::Path;
use std::sync::{Mutex, Once, OnceLock, PoisonError};

use llvm_sys::core::LLVMDisposeMessage;
use llvm_sys::target::*;
use llvm_sys::target_machine::*;

use crate::buf::Buffer;
use crate::err::{Error, Message, Result, ctext, fail, with_cstr};
use crate::layout::Layout;
use crate::module::Module;

mirror! {
    /// The effort of the code generator.
    CodeGenLevel = LLVMCodeGenOptLevel {
        None = LLVMCodeGenLevelNone,
        Less = LLVMCodeGenLevelLess,
        Default = LLVMCodeGenLevelDefault,
        Aggressive = LLVMCodeGenLevelAggressive,
    }

    /// The relocation model.
    Reloc = LLVMRelocMode {
        Default = LLVMRelocDefault,
        Static = LLVMRelocStatic,
        Pic = LLVMRelocPIC,
        DynamicNoPic = LLVMRelocDynamicNoPic,
        Ropi = LLVMRelocROPI,
        Rwpi = LLVMRelocRWPI,
        RopiRwpi = LLVMRelocROPI_RWPI,
    }

    /// The code model.
    CodeModel = LLVMCodeModel {
        Default = LLVMCodeModelDefault,
        Jit = LLVMCodeModelJITDefault,
        Tiny = LLVMCodeModelTiny,
        Small = LLVMCodeModelSmall,
        Kernel = LLVMCodeModelKernel,
        Medium = LLVMCodeModelMedium,
        Large = LLVMCodeModelLarge,
    }

    /// The kind of file to generate.
    FileType = LLVMCodeGenFileType {
        Asm = LLVMAssemblyFile,
        Object = LLVMObjectFile,
    }

    /// What global instruction selection does when it fails.
    GlobalIselAbort = LLVMGlobalISelAbortMode {
        Enable = LLVMGlobalISelAbortEnable,
        Disable = LLVMGlobalISelAbortDisable,
        DisableWithDiag = LLVMGlobalISelAbortDisableWithDiag,
    }
}

/// A registered target.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Target {
    raw: LLVMTargetRef,
}

// SAFETY: targets are immutable once their initialization has completed, which
// happens before a `Target` can be obtained.
unsafe impl Send for Target {}
// SAFETY: as above.
unsafe impl Sync for Target {}

include!(concat!(env!("OUT_DIR"), "/targets.rs"));

/// Serializes changes of the global registry.
static REGISTRY: Mutex<()> = Mutex::new(());

impl Target {
    /// Registers every target built into LLVM. Later calls do nothing.
    ///
    /// LLVM reads its registry without a lock, so call this before other threads
    /// use LLVM.
    pub fn init_all() {
        static ONCE: Once = Once::new();

        ONCE.call_once(|| {
            let _lock = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);

            // SAFETY: the lock serializes the registration.
            unsafe {
                LLVM_InitializeAllTargetInfos();
                LLVM_InitializeAllTargets();
                LLVM_InitializeAllTargetMCs();
                LLVM_InitializeAllAsmPrinters();
                LLVM_InitializeAllAsmParsers();
                LLVM_InitializeAllDisassemblers();
            }
        });
    }

    /// Returns the names of the targets built into LLVM, such as `X86`.
    pub fn built() -> impl Iterator<Item = &'static str> {
        TARGETS.iter().map(|(name, _)| *name)
    }

    /// Registers one target by a name from [`Target::built`].
    ///
    /// As for [`Target::init_all`], call this before other threads use LLVM.
    ///
    /// # Errors
    ///
    /// Fails if LLVM was built without the target.
    pub fn init(name: &str) -> Result<()> {
        let (_, funcs) = TARGETS
            .iter()
            .find(|(n, _)| *n == name)
            .ok_or_else(|| Error::new(format!("LLVM was built without the target `{name}`")))?;
        let _lock = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);

        for f in *funcs {
            // SAFETY: the lock serializes the registration, which LLVM may repeat.
            unsafe { f() }
        }

        Ok(())
    }

    /// Registers the target of the host. Later calls do nothing.
    ///
    /// # Errors
    ///
    /// Fails if LLVM was built without the host target.
    pub fn init_native() -> Result<()> {
        static OK: OnceLock<bool> = OnceLock::new();

        let ok = *OK.get_or_init(|| {
            let _lock = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);

            // SAFETY: the lock serializes the registration.
            unsafe {
                LLVM_InitializeNativeTarget() == 0
                    && LLVM_InitializeNativeAsmPrinter() == 0
                    && LLVM_InitializeNativeAsmParser() == 0
                    && LLVM_InitializeNativeDisassembler() == 0
            }
        });

        if !ok {
            return Err(Error::new("LLVM has no native target"));
        }

        Ok(())
    }

    /// Looks up a target by name, such as `"x86-64"`.
    pub fn by_name(name: &str) -> Option<Self> {
        // SAFETY: the result is null if there is no such target.
        let raw = with_cstr(name, |p| unsafe { LLVMGetTargetFromName(p) });

        (!raw.is_null()).then_some(Self { raw })
    }

    /// Looks up the target of a triple.
    ///
    /// # Errors
    ///
    /// Fails if the target is unknown or not registered.
    pub fn from_triple(triple: &str) -> Result<Self> {
        let (mut raw, mut msg) = (std::ptr::null_mut(), std::ptr::null_mut());

        // SAFETY: the out-parameters are valid; the message is owned on failure.
        with_cstr(triple, |p| unsafe {
            if LLVMGetTargetFromTriple(p, &mut raw, &mut msg) != 0 {
                return Err(fail(msg));
            }

            Ok(Self { raw })
        })
    }

    /// Iterates over the registered targets.
    pub fn all() -> impl Iterator<Item = Self> {
        // SAFETY: the list is immutable once registered; null ends it.
        let first = unsafe { LLVMGetFirstTarget() };

        std::iter::successors((!first.is_null()).then_some(Self { raw: first }), |t| {
            let raw = unsafe { LLVMGetNextTarget(t.raw) };
            (!raw.is_null()).then_some(Self { raw })
        })
    }

    /// Returns the raw target.
    pub fn as_raw(self) -> LLVMTargetRef {
        self.raw
    }

    /// Returns the name.
    pub fn name(self) -> &'static str {
        // SAFETY: the string is static.
        unsafe { ctext(LLVMGetTargetName(self.raw)) }
    }

    /// Returns the description.
    pub fn description(self) -> &'static str {
        // SAFETY: the string is static.
        unsafe { ctext(LLVMGetTargetDescription(self.raw)) }
    }

    /// Reports whether the target supports just-in-time compilation.
    pub fn has_jit(self) -> bool {
        // SAFETY: the target is valid.
        unsafe { LLVMTargetHasJIT(self.raw) != 0 }
    }

    /// Reports whether the target can generate code.
    pub fn has_machine(self) -> bool {
        // SAFETY: the target is valid.
        unsafe { LLVMTargetHasTargetMachine(self.raw) != 0 }
    }

    /// Reports whether the target can assemble code.
    pub fn has_asm(self) -> bool {
        // SAFETY: the target is valid.
        unsafe { LLVMTargetHasAsmBackend(self.raw) != 0 }
    }

    /// Returns the default triple of this LLVM build.
    pub fn default_triple() -> Message {
        // SAFETY: the string is owned.
        unsafe { Message::from_raw(LLVMGetDefaultTargetTriple()) }
    }

    /// Normalizes a triple.
    pub fn normalize(triple: &str) -> Message {
        // SAFETY: the string is owned.
        with_cstr(triple, |p| unsafe {
            Message::from_raw(LLVMNormalizeTargetTriple(p))
        })
    }

    /// Returns the name of the host processor.
    pub fn host_cpu() -> Message {
        // SAFETY: the string is owned.
        unsafe { Message::from_raw(LLVMGetHostCPUName()) }
    }

    /// Returns the features of the host processor.
    pub fn host_features() -> Message {
        // SAFETY: the string is owned.
        unsafe { Message::from_raw(LLVMGetHostCPUFeatures()) }
    }
}

impl fmt::Debug for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Target({})", self.name())
    }
}

/// Options of a target machine.
#[derive(Clone, Debug)]
pub struct MachineOpts<'a> {
    /// The processor, or empty for the generic one.
    pub cpu: &'a str,
    /// Feature flags such as `"+avx2,-fma"`.
    pub features: &'a str,
    /// The ABI name, or empty for the default.
    pub abi: &'a str,
    /// The effort of the code generator.
    pub level: CodeGenLevel,
    /// The relocation model.
    pub reloc: Reloc,
    /// The code model.
    pub code_model: CodeModel,
}

impl Default for MachineOpts<'_> {
    fn default() -> Self {
        Self {
            cpu: "",
            features: "",
            abi: "",
            level: CodeGenLevel::Default,
            reloc: Reloc::Default,
            code_model: CodeModel::Default,
        }
    }
}

/// Generates code for one target configuration.
pub struct Machine {
    raw: LLVMTargetMachineRef,
}

// SAFETY: a machine has no thread affinity, and it is `!Sync`.
unsafe impl Send for Machine {}

macro_rules! switches {
    ($($(#[$doc:meta])* $name:ident = $f:ident;)*) => {
        $(
            $(#[$doc])*
            pub fn $name(&mut self, on: bool) {
                // SAFETY: the machine is valid.
                unsafe { $f(self.raw, on.into()) }
            }
        )*
    };
}

impl Machine {
    /// Creates a machine.
    ///
    /// # Errors
    ///
    /// Fails if the target is not registered or cannot generate code.
    pub fn new(triple: &str, opts: &MachineOpts<'_>) -> Result<Self> {
        let target = Target::from_triple(triple)?;

        // SAFETY: every string is NUL-terminated and copied, and the options
        // are released after use.
        let raw = unsafe {
            let raw = LLVMCreateTargetMachineOptions();

            with_cstr(opts.cpu, |p| LLVMTargetMachineOptionsSetCPU(raw, p));
            with_cstr(opts.features, |p| {
                LLVMTargetMachineOptionsSetFeatures(raw, p)
            });
            with_cstr(opts.abi, |p| LLVMTargetMachineOptionsSetABI(raw, p));
            LLVMTargetMachineOptionsSetCodeGenOptLevel(raw, opts.level.into());
            LLVMTargetMachineOptionsSetRelocMode(raw, opts.reloc.into());
            LLVMTargetMachineOptionsSetCodeModel(raw, opts.code_model.into());

            let machine = with_cstr(triple, |p| {
                LLVMCreateTargetMachineWithOptions(target.raw, p, raw)
            });
            LLVMDisposeTargetMachineOptions(raw);

            machine
        };

        if raw.is_null() {
            return Err(Error::new(format!("cannot generate code for `{triple}`")));
        }

        Ok(Self { raw })
    }

    /// Creates a machine for the host, registering its target.
    ///
    /// # Errors
    ///
    /// Fails if LLVM was built without the host target.
    pub fn host() -> Result<Self> {
        Target::init_native()?;

        let opts = MachineOpts {
            cpu: &Target::host_cpu(),
            features: &Target::host_features(),
            reloc: Reloc::Pic,
            ..MachineOpts::default()
        };

        Self::new(&Target::default_triple(), &opts)
    }

    /// Takes ownership of a raw machine.
    ///
    /// # Safety
    ///
    /// `raw` must be a valid machine that nothing else disposes.
    pub unsafe fn from_raw(raw: LLVMTargetMachineRef) -> Self {
        Self { raw }
    }

    /// Releases ownership of the raw machine.
    pub fn into_raw(self) -> LLVMTargetMachineRef {
        let raw = self.raw;
        std::mem::forget(self);

        raw
    }

    /// Returns the raw machine.
    pub fn as_raw(&self) -> LLVMTargetMachineRef {
        self.raw
    }

    /// Returns the target.
    pub fn target(&self) -> Target {
        // SAFETY: the machine is valid.
        Target {
            raw: unsafe { LLVMGetTargetMachineTarget(self.raw) },
        }
    }

    /// Returns the triple.
    pub fn triple(&self) -> Message {
        // SAFETY: the string is owned.
        unsafe { Message::from_raw(LLVMGetTargetMachineTriple(self.raw)) }
    }

    /// Returns the processor.
    pub fn cpu(&self) -> Message {
        // SAFETY: the string is owned.
        unsafe { Message::from_raw(LLVMGetTargetMachineCPU(self.raw)) }
    }

    /// Returns the feature flags.
    pub fn features(&self) -> Message {
        // SAFETY: the string is owned.
        unsafe { Message::from_raw(LLVMGetTargetMachineFeatureString(self.raw)) }
    }

    /// Returns the data layout.
    pub fn layout(&self) -> Layout {
        // SAFETY: the result is owned.
        unsafe { Layout::from_raw(LLVMCreateTargetDataLayout(self.raw)) }
    }

    switches! {
        /// Adds comments to assembly output.
        set_verbose_asm = LLVMSetTargetMachineAsmVerbosity;
        /// Uses fast instruction selection.
        set_fast_isel = LLVMSetTargetMachineFastISel;
        /// Uses global instruction selection.
        set_global_isel = LLVMSetTargetMachineGlobalISel;
        /// Outlines repeated machine code.
        set_outliner = LLVMSetTargetMachineMachineOutliner;
    }

    /// Sets what global instruction selection does when it fails.
    pub fn set_global_isel_abort(&mut self, mode: GlobalIselAbort) {
        // SAFETY: the machine is valid.
        unsafe { LLVMSetTargetMachineGlobalISelAbort(self.raw, mode.into()) }
    }

    /// Generates code in memory.
    ///
    /// Code generation rewrites the IR, so the module is borrowed mutably.
    ///
    /// # Errors
    ///
    /// Fails if the target cannot produce the file type. Constructs that the
    /// backend cannot select terminate the process.
    pub fn emit(&self, module: &mut Module<'_>, kind: FileType) -> Result<Buffer> {
        let (mut buf, mut msg) = (std::ptr::null_mut(), std::ptr::null_mut());

        // SAFETY: the out-parameters are valid; the message is owned on failure.
        unsafe {
            let failed = LLVMTargetMachineEmitToMemoryBuffer(
                self.raw,
                module.as_raw(),
                kind.into(),
                &mut msg,
                &mut buf,
            ) != 0;

            if failed {
                return Err(fail(msg));
            }

            Ok(Buffer::from_raw(buf))
        }
    }

    /// Generates code into a file.
    ///
    /// # Errors
    ///
    /// As for [`Machine::emit`], or if the file cannot be written.
    pub fn emit_file(
        &self,
        module: &mut Module<'_>,
        kind: FileType,
        path: impl AsRef<Path>,
    ) -> Result<()> {
        let path = path.as_ref().to_string_lossy();
        let mut msg = std::ptr::null_mut();

        // SAFETY: the message is owned on failure.
        with_cstr(&path, |p| unsafe {
            let failed =
                LLVMTargetMachineEmitToFile(self.raw, module.as_raw(), p, kind.into(), &mut msg)
                    != 0;

            if failed {
                return Err(fail(msg));
            }

            LLVMDisposeMessage(msg);

            Ok(())
        })
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        // SAFETY: the machine is owned.
        unsafe { LLVMDisposeTargetMachine(self.raw) }
    }
}

impl fmt::Debug for Machine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Machine({}, {})", self.triple(), self.cpu())
    }
}
