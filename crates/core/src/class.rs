//! Tests against LLVM's class hierarchy.

use llvm_sys::core::*;

use crate::val::Value;

macro_rules! classes {
    ($($name:ident = $f:ident,)*) => {
        /// A class of the C++ value hierarchy.
        ///
        /// It is finer than [`ValueKind`](crate::ValueKind) and [`Opcode`](crate::Opcode),
        /// and also names abstract classes such as [`Class::Cast`].
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Class {
            $(#[doc = concat!("Tested by `", stringify!($f), "`.")] $name,)*
        }

        impl Class {
            /// Every class.
            pub const ALL: &[Self] = &[$(Self::$name,)*];
        }

        impl Value<'_> {
            /// Reports whether the value is an instance of a class.
            pub fn is_a(self, class: Class) -> bool {
                // SAFETY: the value is valid; the tests only read its class.
                let raw = unsafe {
                    match class {
                        $(Class::$name => $f(self.as_raw()),)*
                    }
                };

                !raw.is_null()
            }
        }
    };
}

classes! {
    MdNode = LLVMIsAMDNode,
    ValueAsMetadata = LLVMIsAValueAsMetadata,
    MdString = LLVMIsAMDString,
    Terminator = LLVMIsATerminatorInst,
    Argument = LLVMIsAArgument,
    BasicBlock = LLVMIsABasicBlock,
    InlineAsm = LLVMIsAInlineAsm,
    User = LLVMIsAUser,
    Constant = LLVMIsAConstant,
    BlockAddress = LLVMIsABlockAddress,
    ConstantAggregateZero = LLVMIsAConstantAggregateZero,
    ConstantArray = LLVMIsAConstantArray,
    ConstantDataSequential = LLVMIsAConstantDataSequential,
    ConstantDataArray = LLVMIsAConstantDataArray,
    ConstantDataVector = LLVMIsAConstantDataVector,
    ConstantExpr = LLVMIsAConstantExpr,
    ConstantFP = LLVMIsAConstantFP,
    ConstantInt = LLVMIsAConstantInt,
    ConstantPointerNull = LLVMIsAConstantPointerNull,
    ConstantStruct = LLVMIsAConstantStruct,
    ConstantTokenNone = LLVMIsAConstantTokenNone,
    ConstantVector = LLVMIsAConstantVector,
    ConstantPtrAuth = LLVMIsAConstantPtrAuth,
    GlobalValue = LLVMIsAGlobalValue,
    GlobalAlias = LLVMIsAGlobalAlias,
    GlobalIFunc = LLVMIsAGlobalIFunc,
    GlobalObject = LLVMIsAGlobalObject,
    Function = LLVMIsAFunction,
    GlobalVariable = LLVMIsAGlobalVariable,
    UndefValue = LLVMIsAUndefValue,
    PoisonValue = LLVMIsAPoisonValue,
    Instruction = LLVMIsAInstruction,
    UnaryOperator = LLVMIsAUnaryOperator,
    BinaryOperator = LLVMIsABinaryOperator,
    Call = LLVMIsACallInst,
    Intrinsic = LLVMIsAIntrinsicInst,
    DbgInfoIntrinsic = LLVMIsADbgInfoIntrinsic,
    DbgVariableIntrinsic = LLVMIsADbgVariableIntrinsic,
    DbgDeclare = LLVMIsADbgDeclareInst,
    DbgLabel = LLVMIsADbgLabelInst,
    MemIntrinsic = LLVMIsAMemIntrinsic,
    MemCpy = LLVMIsAMemCpyInst,
    MemMove = LLVMIsAMemMoveInst,
    MemSet = LLVMIsAMemSetInst,
    Cmp = LLVMIsACmpInst,
    FCmp = LLVMIsAFCmpInst,
    ICmp = LLVMIsAICmpInst,
    ExtractElement = LLVMIsAExtractElementInst,
    Gep = LLVMIsAGetElementPtrInst,
    InsertElement = LLVMIsAInsertElementInst,
    InsertValue = LLVMIsAInsertValueInst,
    LandingPad = LLVMIsALandingPadInst,
    Phi = LLVMIsAPHINode,
    Select = LLVMIsASelectInst,
    ShuffleVector = LLVMIsAShuffleVectorInst,
    Store = LLVMIsAStoreInst,
    UncondBr = LLVMIsAUncondBrInst,
    CondBr = LLVMIsACondBrInst,
    IndirectBr = LLVMIsAIndirectBrInst,
    Invoke = LLVMIsAInvokeInst,
    Return = LLVMIsAReturnInst,
    Switch = LLVMIsASwitchInst,
    Unreachable = LLVMIsAUnreachableInst,
    Resume = LLVMIsAResumeInst,
    CleanupReturn = LLVMIsACleanupReturnInst,
    CatchReturn = LLVMIsACatchReturnInst,
    CatchSwitch = LLVMIsACatchSwitchInst,
    CallBr = LLVMIsACallBrInst,
    FuncletPad = LLVMIsAFuncletPadInst,
    CatchPad = LLVMIsACatchPadInst,
    CleanupPad = LLVMIsACleanupPadInst,
    UnaryInstruction = LLVMIsAUnaryInstruction,
    Alloca = LLVMIsAAllocaInst,
    Cast = LLVMIsACastInst,
    AddrSpaceCast = LLVMIsAAddrSpaceCastInst,
    BitCast = LLVMIsABitCastInst,
    FPExt = LLVMIsAFPExtInst,
    FPToSI = LLVMIsAFPToSIInst,
    FPToUI = LLVMIsAFPToUIInst,
    FPTrunc = LLVMIsAFPTruncInst,
    IntToPtr = LLVMIsAIntToPtrInst,
    PtrToInt = LLVMIsAPtrToIntInst,
    SExt = LLVMIsASExtInst,
    SIToFP = LLVMIsASIToFPInst,
    Trunc = LLVMIsATruncInst,
    UIToFP = LLVMIsAUIToFPInst,
    ZExt = LLVMIsAZExtInst,
    ExtractValue = LLVMIsAExtractValueInst,
    Load = LLVMIsALoadInst,
    VaArg = LLVMIsAVAArgInst,
    Freeze = LLVMIsAFreezeInst,
    AtomicCmpXchg = LLVMIsAAtomicCmpXchgInst,
    AtomicRMW = LLVMIsAAtomicRMWInst,
    Fence = LLVMIsAFenceInst,
}
