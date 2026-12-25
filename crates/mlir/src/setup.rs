//! What each feature registers: dialects, extensions of them, and passes.

use std::sync::Once;

use crate::sys::*;

/// Calls each function if its features are enabled.
macro_rules! call {
    ($($($feature:literal)&&*: $f:ident($($arg:expr)?);)*) => {
        $(
            #[cfg(all($(feature = $feature),*))]
            // SAFETY: registering is always valid, also more than once. The argument is
            // valid if there is one.
            unsafe { $f($($arg)?) };
        )*
    };
}

/// Registers dialects.
macro_rules! dialects {
    ($reg:ident: $($feature:literal $f:ident;)*) => {
        $(
            #[cfg(feature = $feature)]
            // SAFETY: the registry is valid.
            unsafe { mlirDialectHandleInsertDialect($f(), $reg) };
        )*
    };
}

/// Loads the dialects of the enabled features, with the extensions that the enabled
/// passes need.
pub fn dialects(ctx: MlirContext) {
    // SAFETY: always valid; the result is owned.
    let reg = unsafe { mlirDialectRegistryCreate() };

    dialects! { reg:
        "affine" mlirGetDialectHandle__affine__;
        "arith" mlirGetDialectHandle__arith__;
        "linalg" mlirGetDialectHandle__linalg__;
        "math" mlirGetDialectHandle__math__;
        "scf" mlirGetDialectHandle__scf__;
        "tensor" mlirGetDialectHandle__tensor__;
        "bufferization" mlirGetDialectHandle__bufferization__;
        "cf" mlirGetDialectHandle__cf__;
        "func" mlirGetDialectHandle__func__;
        "llvm" mlirGetDialectHandle__llvm__;
        "memref" mlirGetDialectHandle__memref__;
        "vector" mlirGetDialectHandle__vector__;
        "transform" mlirGetDialectHandle__transform__;
        "gpu" mlirGetDialectHandle__gpu__;
        "nvvm" mlirGetDialectHandle__nvvm__;
        "rocdl" mlirGetDialectHandle__rocdl__;
    }

    call! {
        : builtinCasts(reg);
        "affine": affineBounds(reg);
        "arith": arithBounds(reg);
        "arith" && "bufferization": arithBuffer(reg);
        "arith" && "bufferization": arithDealloc(reg);
        "arith" && "bufferization": arithFlow(reg);
        "arith" && "llvm": arithToLlvm(reg);
        "bufferization" && "func": funcBuffer(reg);
        "cf" && "bufferization": cfBuffer(reg);
        "cf" && "bufferization": cfDealloc(reg);
        "cf" && "llvm": cfToLlvm(reg);
        "func": funcInline(reg);
        "func" && "llvm": funcToLlvm(reg);
        "linalg": linalgAll(reg);
        "llvm": builtinTranslate(reg);
        "llvm": llvmTranslate(reg);
        "llvm": llvmInline(reg);
        "llvm": ubToLlvm(reg);
        "llvm": lazyToLlvm(reg);
        "math" && "llvm": mathToLlvm(reg);
        "memref": memrefAlloc(reg);
        "memref": memrefBounds(reg);
        "memref": memrefFlow(reg);
        "memref": memrefSlot(reg);
        "memref" && "llvm": memrefToLlvm(reg);
        "scf": scfBounds(reg);
        "scf" && "bufferization": scfBuffer(reg);
        "scf" && "bufferization": scfDealloc(reg);
        "tensor": tensorBounds(reg);
        "tensor": tensorInfer(reg);
        "tensor": tensorSubset(reg);
        "tensor": tensorTiling(reg);
        "tensor" && "bufferization": tensorBuffer(reg);
        "vector": vectorBounds(reg);
        "vector": vectorSubset(reg);
        "vector" && "bufferization": vectorBuffer(reg);
        "vector" && "llvm": vectorToLlvm(reg);
        "gpu": gpuBounds(reg);
        "gpu" && "bufferization": gpuDealloc(reg);
        "gpu" && "llvm": gpuToLlvm(reg);
        "gpu" && "llvm": gpuTranslate(reg);
        "gpu" && "llvm": gpuOffload(reg);
        "nvvm": nvvmTarget(reg);
        "nvvm": nvvmToLlvm(reg);
        "nvvm": nvvmTranslate(reg);
        "nvvm" && "gpu": gpuToNvvm(reg);
        "rocdl": rocdlTarget(reg);
        "rocdl": rocdlTranslate(reg);
        "transform": loopTransform(reg);
        "transform" && "affine": affineTransform(reg);
        "transform" && "bufferization": bufferizationTransform(reg);
        "transform" && "func": funcTransform(reg);
        "transform" && "gpu": gpuTransform(reg);
        "transform" && "linalg": linalgTransform(reg);
        "transform" && "memref": memrefTransform(reg);
        "transform" && "scf": scfTransform(reg);
        "transform" && "tensor": tensorTransform(reg);
        "transform" && "vector": vectorTransform(reg);
    }

    // SAFETY: the context copies the registry.
    unsafe {
        mlirContextAppendDialectRegistry(ctx, reg);
        mlirDialectRegistryDestroy(reg);
        mlirContextLoadAllAvailableDialects(ctx);
    }
}

/// Registers the passes of the enabled features, once for the process.
pub fn passes() {
    static ONCE: Once = Once::new();

    ONCE.call_once(|| {
        call! {
            : mlirRegisterTransformsPasses();
            : mlirRegisterConversionReconcileUnrealizedCastsPass();
            "affine": mlirRegisterAffinePasses();
            "affine": mlirRegisterConversionLowerAffinePass();
            "arith": mlirRegisterArithPasses();
            "arith" && "llvm": mlirRegisterConversionArithToLLVMConversionPass();
            "bufferization": mlirRegisterBufferizationPasses();
            "bufferization": mlirRegisterConversionConvertBufferizationToMemRefPass();
            "cf" && "llvm": mlirRegisterConversionConvertControlFlowToLLVMPass();
            "func": mlirRegisterFuncPasses();
            "func" && "llvm": mlirRegisterConversionConvertFuncToLLVMPass();
            "linalg": mlirRegisterLinalgPasses();
            "llvm": mlirRegisterLLVMPasses();
            "llvm": mlirRegisterConversionConvertToLLVMPass();
            "llvm": mlirRegisterConversionSetLLVMModuleDataLayoutPass();
            "llvm": mlirRegisterConversionUBToLLVMConversionPass();
            "math": mlirRegisterMathPasses();
            "math": mlirRegisterConversionConvertMathToLibmPass();
            "math" && "llvm": mlirRegisterConversionConvertMathToLLVMPass();
            "memref": mlirRegisterMemRefPasses();
            "memref" && "llvm": mlirRegisterConversionFinalizeMemRefToLLVMConversionPass();
            "scf": mlirRegisterSCFPasses();
            "scf": mlirRegisterConversionSCFToControlFlowPass();
            "scf" && "cf": mlirRegisterConversionLiftControlFlowToSCFPass();
            "tensor": mlirRegisterTensorPasses();
            "tensor" && "linalg": mlirRegisterConversionConvertTensorToLinalgPass();
            "vector": mlirRegisterVectorPasses();
            "vector" && "llvm": mlirRegisterConversionConvertVectorToLLVMPass();
            "vector" && "scf": mlirRegisterConversionConvertVectorToSCF();
            "transform": mlirRegisterTransformPasses();
            "gpu": mlirRegisterGPUPasses();
            "gpu" && "scf": mlirRegisterConversionConvertParallelLoopToGpuPass();
            "gpu" && "nvvm": mlirRegisterConversionConvertGpuOpsToNVVMOps();
            "gpu" && "rocdl": mlirRegisterConversionConvertGpuOpsToROCDLOps();
            "nvvm": mlirRegisterConversionConvertNVVMToLLVMPass();
            "nvvm" && "math": mlirRegisterConversionConvertMathToNVVM();
            "rocdl" && "math": mlirRegisterConversionConvertMathToROCDL();
        }
    });
}
