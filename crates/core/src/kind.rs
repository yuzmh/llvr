//! Enumerations and flag sets of LLVM IR.
//!
//! Each enumeration mirrors one of LLVM-C and converts in both directions.

use llvm_sys::*;

/// Declares an enumeration that mirrors one of LLVM-C.
#[doc(hidden)]
#[macro_export]
macro_rules! mirror {
    ($($(#[$doc:meta])* $name:ident = $raw:ident { $($var:ident = $c:ident,)* })*) => {
        $(
            $(#[$doc])*
            #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
            pub enum $name {
                $(#[doc = concat!("Mirrors `", stringify!($c), "`.")] $var,)*
            }

            impl From<$raw> for $name {
                fn from(raw: $raw) -> Self {
                    match raw {
                        $($raw::$c => Self::$var,)*
                    }
                }
            }

            impl From<$name> for $raw {
                fn from(kind: $name) -> Self {
                    match kind {
                        $($name::$var => Self::$c,)*
                    }
                }
            }
        )*
    };
}

mirror! {
    /// An instruction opcode.
    Opcode = LLVMOpcode {
        Ret = LLVMRet,
        Br = LLVMUncondBr,
        CondBr = LLVMCondBr,
        Switch = LLVMSwitch,
        IndirectBr = LLVMIndirectBr,
        Invoke = LLVMInvoke,
        Unreachable = LLVMUnreachable,
        CallBr = LLVMCallBr,
        FNeg = LLVMFNeg,
        Add = LLVMAdd,
        FAdd = LLVMFAdd,
        Sub = LLVMSub,
        FSub = LLVMFSub,
        Mul = LLVMMul,
        FMul = LLVMFMul,
        UDiv = LLVMUDiv,
        SDiv = LLVMSDiv,
        FDiv = LLVMFDiv,
        URem = LLVMURem,
        SRem = LLVMSRem,
        FRem = LLVMFRem,
        Shl = LLVMShl,
        LShr = LLVMLShr,
        AShr = LLVMAShr,
        And = LLVMAnd,
        Or = LLVMOr,
        Xor = LLVMXor,
        Alloca = LLVMAlloca,
        Load = LLVMLoad,
        Store = LLVMStore,
        Gep = LLVMGetElementPtr,
        Trunc = LLVMTrunc,
        ZExt = LLVMZExt,
        SExt = LLVMSExt,
        FPToUI = LLVMFPToUI,
        FPToSI = LLVMFPToSI,
        UIToFP = LLVMUIToFP,
        SIToFP = LLVMSIToFP,
        FPTrunc = LLVMFPTrunc,
        FPExt = LLVMFPExt,
        PtrToInt = LLVMPtrToInt,
        PtrToAddr = LLVMPtrToAddr,
        IntToPtr = LLVMIntToPtr,
        BitCast = LLVMBitCast,
        AddrSpaceCast = LLVMAddrSpaceCast,
        ICmp = LLVMICmp,
        FCmp = LLVMFCmp,
        Phi = LLVMPHI,
        Call = LLVMCall,
        Select = LLVMSelect,
        UserOp1 = LLVMUserOp1,
        UserOp2 = LLVMUserOp2,
        VaArg = LLVMVAArg,
        ExtractElement = LLVMExtractElement,
        InsertElement = LLVMInsertElement,
        ShuffleVector = LLVMShuffleVector,
        ExtractValue = LLVMExtractValue,
        InsertValue = LLVMInsertValue,
        Freeze = LLVMFreeze,
        Fence = LLVMFence,
        AtomicCmpXchg = LLVMAtomicCmpXchg,
        AtomicRMW = LLVMAtomicRMW,
        Resume = LLVMResume,
        LandingPad = LLVMLandingPad,
        CleanupRet = LLVMCleanupRet,
        CatchRet = LLVMCatchRet,
        CatchPad = LLVMCatchPad,
        CleanupPad = LLVMCleanupPad,
        CatchSwitch = LLVMCatchSwitch,
    }

    /// The kind of a type.
    TypeKind = LLVMTypeKind {
        Void = LLVMVoidTypeKind,
        Half = LLVMHalfTypeKind,
        Float = LLVMFloatTypeKind,
        Double = LLVMDoubleTypeKind,
        X86Fp80 = LLVMX86_FP80TypeKind,
        Fp128 = LLVMFP128TypeKind,
        PpcFp128 = LLVMPPC_FP128TypeKind,
        Label = LLVMLabelTypeKind,
        Integer = LLVMIntegerTypeKind,
        Function = LLVMFunctionTypeKind,
        Struct = LLVMStructTypeKind,
        Array = LLVMArrayTypeKind,
        Pointer = LLVMPointerTypeKind,
        Vector = LLVMVectorTypeKind,
        Metadata = LLVMMetadataTypeKind,
        Token = LLVMTokenTypeKind,
        ScalableVector = LLVMScalableVectorTypeKind,
        BFloat = LLVMBFloatTypeKind,
        X86Amx = LLVMX86_AMXTypeKind,
        TargetExt = LLVMTargetExtTypeKind,
        Byte = LLVMByteTypeKind,
    }

    /// The kind of a value.
    ValueKind = LLVMValueKind {
        Argument = LLVMArgumentValueKind,
        BasicBlock = LLVMBasicBlockValueKind,
        MemoryUse = LLVMMemoryUseValueKind,
        MemoryDef = LLVMMemoryDefValueKind,
        MemoryPhi = LLVMMemoryPhiValueKind,
        Function = LLVMFunctionValueKind,
        GlobalAlias = LLVMGlobalAliasValueKind,
        GlobalIFunc = LLVMGlobalIFuncValueKind,
        GlobalVariable = LLVMGlobalVariableValueKind,
        BlockAddress = LLVMBlockAddressValueKind,
        ConstantExpr = LLVMConstantExprValueKind,
        ConstantArray = LLVMConstantArrayValueKind,
        ConstantStruct = LLVMConstantStructValueKind,
        ConstantVector = LLVMConstantVectorValueKind,
        Undef = LLVMUndefValueValueKind,
        ConstantAggregateZero = LLVMConstantAggregateZeroValueKind,
        ConstantDataArray = LLVMConstantDataArrayValueKind,
        ConstantDataVector = LLVMConstantDataVectorValueKind,
        ConstantInt = LLVMConstantIntValueKind,
        ConstantByte = LLVMConstantByteValueKind,
        ConstantFP = LLVMConstantFPValueKind,
        ConstantPointerNull = LLVMConstantPointerNullValueKind,
        ConstantTokenNone = LLVMConstantTokenNoneValueKind,
        MetadataAsValue = LLVMMetadataAsValueValueKind,
        InlineAsm = LLVMInlineAsmValueKind,
        Instruction = LLVMInstructionValueKind,
        Poison = LLVMPoisonValueKind,
        ConstantTargetNone = LLVMConstantTargetNoneValueKind,
        ConstantPtrAuth = LLVMConstantPtrAuthValueKind,
    }

    /// The linkage of a global.
    Linkage = LLVMLinkage {
        External = LLVMExternalLinkage,
        AvailableExternally = LLVMAvailableExternallyLinkage,
        LinkOnceAny = LLVMLinkOnceAnyLinkage,
        LinkOnceOdr = LLVMLinkOnceODRLinkage,
        LinkOnceOdrAutoHide = LLVMLinkOnceODRAutoHideLinkage,
        WeakAny = LLVMWeakAnyLinkage,
        WeakOdr = LLVMWeakODRLinkage,
        Appending = LLVMAppendingLinkage,
        Internal = LLVMInternalLinkage,
        Private = LLVMPrivateLinkage,
        DllImport = LLVMDLLImportLinkage,
        DllExport = LLVMDLLExportLinkage,
        ExternalWeak = LLVMExternalWeakLinkage,
        Ghost = LLVMGhostLinkage,
        Common = LLVMCommonLinkage,
        LinkerPrivate = LLVMLinkerPrivateLinkage,
        LinkerPrivateWeak = LLVMLinkerPrivateWeakLinkage,
    }

    /// The visibility of a global.
    Visibility = LLVMVisibility {
        Default = LLVMDefaultVisibility,
        Hidden = LLVMHiddenVisibility,
        Protected = LLVMProtectedVisibility,
    }

    /// Whether the address of a global is significant.
    UnnamedAddr = LLVMUnnamedAddr {
        No = LLVMNoUnnamedAddr,
        Local = LLVMLocalUnnamedAddr,
        Global = LLVMGlobalUnnamedAddr,
    }

    /// The DLL storage class of a global.
    DllStorage = LLVMDLLStorageClass {
        Default = LLVMDefaultStorageClass,
        DllImport = LLVMDLLImportStorageClass,
        DllExport = LLVMDLLExportStorageClass,
    }

    /// An integer comparison predicate.
    IntPred = LLVMIntPredicate {
        Eq = LLVMIntEQ,
        Ne = LLVMIntNE,
        Ugt = LLVMIntUGT,
        Uge = LLVMIntUGE,
        Ult = LLVMIntULT,
        Ule = LLVMIntULE,
        Sgt = LLVMIntSGT,
        Sge = LLVMIntSGE,
        Slt = LLVMIntSLT,
        Sle = LLVMIntSLE,
    }

    /// A floating-point comparison predicate.
    FloatPred = LLVMRealPredicate {
        False = LLVMRealPredicateFalse,
        Oeq = LLVMRealOEQ,
        Ogt = LLVMRealOGT,
        Oge = LLVMRealOGE,
        Olt = LLVMRealOLT,
        Ole = LLVMRealOLE,
        One = LLVMRealONE,
        Ord = LLVMRealORD,
        Uno = LLVMRealUNO,
        Ueq = LLVMRealUEQ,
        Ugt = LLVMRealUGT,
        Uge = LLVMRealUGE,
        Ult = LLVMRealULT,
        Ule = LLVMRealULE,
        Une = LLVMRealUNE,
        True = LLVMRealPredicateTrue,
    }

    /// The thread-local storage model of a global variable.
    ThreadLocal = LLVMThreadLocalMode {
        No = LLVMNotThreadLocal,
        GeneralDynamic = LLVMGeneralDynamicTLSModel,
        LocalDynamic = LLVMLocalDynamicTLSModel,
        InitialExec = LLVMInitialExecTLSModel,
        LocalExec = LLVMLocalExecTLSModel,
    }

    /// An atomic memory ordering.
    Ordering = LLVMAtomicOrdering {
        NotAtomic = LLVMAtomicOrderingNotAtomic,
        Unordered = LLVMAtomicOrderingUnordered,
        Monotonic = LLVMAtomicOrderingMonotonic,
        Acquire = LLVMAtomicOrderingAcquire,
        Release = LLVMAtomicOrderingRelease,
        AcqRel = LLVMAtomicOrderingAcquireRelease,
        SeqCst = LLVMAtomicOrderingSequentiallyConsistent,
    }

    /// The operation of an atomic read-modify-write.
    RmwOp = LLVMAtomicRMWBinOp {
        Xchg = LLVMAtomicRMWBinOpXchg,
        Add = LLVMAtomicRMWBinOpAdd,
        Sub = LLVMAtomicRMWBinOpSub,
        And = LLVMAtomicRMWBinOpAnd,
        Nand = LLVMAtomicRMWBinOpNand,
        Or = LLVMAtomicRMWBinOpOr,
        Xor = LLVMAtomicRMWBinOpXor,
        Max = LLVMAtomicRMWBinOpMax,
        Min = LLVMAtomicRMWBinOpMin,
        UMax = LLVMAtomicRMWBinOpUMax,
        UMin = LLVMAtomicRMWBinOpUMin,
        FAdd = LLVMAtomicRMWBinOpFAdd,
        FSub = LLVMAtomicRMWBinOpFSub,
        FMax = LLVMAtomicRMWBinOpFMax,
        FMin = LLVMAtomicRMWBinOpFMin,
        UIncWrap = LLVMAtomicRMWBinOpUIncWrap,
        UDecWrap = LLVMAtomicRMWBinOpUDecWrap,
        USubCond = LLVMAtomicRMWBinOpUSubCond,
        USubSat = LLVMAtomicRMWBinOpUSubSat,
        FMaximum = LLVMAtomicRMWBinOpFMaximum,
        FMinimum = LLVMAtomicRMWBinOpFMinimum,
        FMaximumNum = LLVMAtomicRMWBinOpFMaximumNum,
        FMinimumNum = LLVMAtomicRMWBinOpFMinimumNum,
    }

    /// The severity of a diagnostic.
    Severity = LLVMDiagnosticSeverity {
        Error = LLVMDSError,
        Warning = LLVMDSWarning,
        Remark = LLVMDSRemark,
        Note = LLVMDSNote,
    }

    /// An inline assembly dialect.
    AsmDialect = LLVMInlineAsmDialect {
        Att = LLVMInlineAsmDialectATT,
        Intel = LLVMInlineAsmDialectIntel,
    }

    /// How linking merges a module flag.
    FlagBehavior = LLVMModuleFlagBehavior {
        Error = LLVMModuleFlagBehaviorError,
        Warning = LLVMModuleFlagBehaviorWarning,
        Require = LLVMModuleFlagBehaviorRequire,
        Override = LLVMModuleFlagBehaviorOverride,
        Append = LLVMModuleFlagBehaviorAppend,
        AppendUnique = LLVMModuleFlagBehaviorAppendUnique,
    }

    /// The tail call marker of a call.
    TailKind = LLVMTailCallKind {
        None = LLVMTailCallKindNone,
        Tail = LLVMTailCallKindTail,
        MustTail = LLVMTailCallKindMustTail,
        NoTail = LLVMTailCallKindNoTail,
    }

    /// The kind of a debug record.
    DbgKind = LLVMDbgRecordKind {
        Label = LLVMDbgRecordLabel,
        Declare = LLVMDbgRecordDeclare,
        Value = LLVMDbgRecordValue,
        Assign = LLVMDbgRecordAssign,
    }

    /// The handling of denormal floating-point values.
    Denormal = LLVMDenormalModeKind {
        Ieee = LLVMDenormalModeKindIEEE,
        PreserveSign = LLVMDenormalModeKindPreserveSign,
        PositiveZero = LLVMDenormalModeKindPositiveZero,
        Dynamic = LLVMDenormalModeKindDynamic,
    }
}

/// Declares a set of bit flags.
#[doc(hidden)]
#[macro_export]
macro_rules! flags {
    ($($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $var:ident = $c:expr;)* })*) => {
        $(
            $(#[$doc])*
            #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
            pub struct $name(pub u32);

            impl $name {
                $($(#[$vdoc])* pub const $var: Self = Self($c as u32);)*

                /// Reports whether every flag of `other` is set.
                pub const fn has(self, other: Self) -> bool {
                    self.0 & other.0 == other.0
                }
            }

            impl std::ops::BitOr for $name {
                type Output = Self;

                fn bitor(self, other: Self) -> Self {
                    Self(self.0 | other.0)
                }
            }
        )*
    };
}

flags! {
    /// Fast-math flags of a floating-point operation.
    FastMath {
        /// Strict semantics.
        NONE = LLVMFastMathNone;
        /// Allows reassociation.
        REASSOC = LLVMFastMathAllowReassoc;
        /// Assumes no NaN operands or results.
        NO_NANS = LLVMFastMathNoNaNs;
        /// Assumes no infinite operands or results.
        NO_INFS = LLVMFastMathNoInfs;
        /// Ignores the sign of zero.
        NO_SIGNED_ZEROS = LLVMFastMathNoSignedZeros;
        /// Allows multiplying by a reciprocal instead of dividing.
        RECIPROCAL = LLVMFastMathAllowReciprocal;
        /// Allows fusing a multiplication and an addition.
        CONTRACT = LLVMFastMathAllowContract;
        /// Allows approximate library functions.
        APPROX = LLVMFastMathApproxFunc;
        /// Every flag.
        ALL = LLVMFastMathAll;
    }

    /// Wrapping guarantees of a `getelementptr`.
    GepFlags {
        /// No guarantee.
        NONE = 0;
        /// The result stays within the allocated object.
        INBOUNDS = LLVMGEPFlagInBounds;
        /// The offset computation has no unsigned-signed wrap.
        NUSW = LLVMGEPFlagNUSW;
        /// The offset computation has no unsigned wrap.
        NUW = LLVMGEPFlagNUW;
    }
}
