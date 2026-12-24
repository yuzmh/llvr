//! Code generation.

use std::{fmt, path::Path};

use llvm_sys::{core::LLVMDisposeMessage, target_machine::*};
use llvr_core::{
    Buffer, Error, Message, Module, Result,
    raw::{fail, with_cstr},
};

use crate::{Layout, Target};

llvr_core::mirror! {
    /// The effort of the code generator.
    CodeGenLevel = LLVMCodeGenOptLevel {
        None = LLVMCodeGenLevelNone,
        Less = LLVMCodeGenLevelLess,
        Default = LLVMCodeGenLevelDefault,
        Aggressive = LLVMCodeGenLevelAggressive,
    }

    /// The relocation model.
    RelocModel = LLVMRelocMode {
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
    pub reloc: RelocModel,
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
            reloc: RelocModel::Default,
            code_model: CodeModel::Default,
        }
    }
}

/// Generates code for one target configuration.
pub struct TargetMachine {
    raw: LLVMTargetMachineRef,
}

// SAFETY: a machine has no thread affinity, and it is `!Sync`.
unsafe impl Send for TargetMachine {}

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

impl TargetMachine {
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
                LLVMCreateTargetMachineWithOptions(target.as_raw(), p, raw)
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
            reloc: RelocModel::Pic,
            ..MachineOpts::default()
        };

        Self::new(&Target::default_triple(), &opts)
    }

    /// Takes ownership of a raw machine.
    ///
    /// # Contract
    ///
    /// `raw` must be a valid machine that nothing else disposes.
    pub fn from_raw(raw: LLVMTargetMachineRef) -> Self {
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
        unsafe { Target::from_raw(LLVMGetTargetMachineTarget(self.raw)) }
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
    /// As for [`TargetMachine::emit`], or if the file cannot be written.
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

impl Drop for TargetMachine {
    fn drop(&mut self) {
        // SAFETY: the machine is owned.
        unsafe { LLVMDisposeTargetMachine(self.raw) }
    }
}

impl fmt::Debug for TargetMachine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TargetMachine({}, {})", self.triple(), self.cpu())
    }
}
