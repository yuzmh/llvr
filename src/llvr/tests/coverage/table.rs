//! Functions of LLVM-C that LLVR does not call.

/// Why a function is not called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// LLVR offers the same through other functions.
    Equivalent,
    /// The headers deprecate it, or keep it for older versions only.
    Deprecated,
    /// It has no effect, or a constant result, in this version.
    Inert,
}

impl Reason {
    pub const ALL: [Self; 3] = [Self::Equivalent, Self::Deprecated, Self::Inert];

    pub fn text(self) -> &'static str {
        match self {
            Self::Equivalent => "are covered by an equivalent",
            Self::Deprecated => "are deprecated",
            Self::Inert => "have no effect",
        }
    }
}

type List = &'static [(&'static str, &'static str)];

/// Signatures that differ from the headers, but are called in the same way, or
/// that are corrected although they agree.
pub const ACCEPTED: List = &[
    (
        "llvm_blake3_hasher_init_derive_key_raw",
        "both are pointers to bytes",
    ),
    (
        "lto_module_get_symbol_attribute",
        "the result is not one of the enumerators",
    ),
    (
        "thinlto_module_get_num_objects",
        "the number is never negative",
    ),
    (
        "thinlto_module_get_object",
        "llvm-sys hides the fields of the result",
    ),
];

/// The functions with what replaces them, or why they are not needed.
pub const UNUSED: &[(Reason, List)] = &[
    (
        Reason::Equivalent,
        &[
            ("LLVMAddGlobal", "Module::add_global in address space 0"),
            ("LLVMBuildAtomicCmpXchg", "Builder::cmpxchg"),
            ("LLVMBuildAtomicRMW", "Builder::atomic_rmw"),
            ("LLVMBuildFence", "Builder::fence"),
            ("LLVMBuildGEP2", "Builder::gep without flags"),
            ("LLVMBuildGlobalStringPtr", "Builder::global_str"),
            (
                "LLVMBuildInBoundsGEP2",
                "Builder::gep with GepFlags::INBOUNDS",
            ),
            ("LLVMBuildInvoke2", "Builder::invoke without bundles"),
            ("LLVMBuildIsNotNull", "Builder::icmp with Type::null"),
            ("LLVMBuildIsNull", "Builder::icmp with Type::null"),
            ("LLVMBuildSExtOrBitCast", "Value::cast_op and Builder::cast"),
            (
                "LLVMBuildTruncOrBitCast",
                "Value::cast_op and Builder::cast",
            ),
            ("LLVMBuildZExtOrBitCast", "Value::cast_op and Builder::cast"),
            ("LLVMCantFail", "Result::unwrap"),
            ("LLVMConstGEP2", "Value::const_gep"),
            ("LLVMConstInBoundsGEP2", "Value::const_gep"),
            ("LLVMConstIntOfString", "Type::parse_int"),
            (
                "LLVMConstPointerCast",
                "Value::const_bitcast and const_space_cast",
            ),
            ("LLVMConstRealOfString", "Type::parse_real"),
            ("LLVMConstTruncOrBitCast", "Value::const_trunc"),
            ("LLVMCreateDisasm", "Disasm::with_symbols"),
            ("LLVMCreateDisasmCPU", "Disasm::with_symbols"),
            (
                "LLVMCreateExecutionEngineForModule",
                "Engine::jit or Engine::interpreter",
            ),
            ("LLVMCreateFunctionPassManager", "FuncPassManager::new"),
            ("LLVMCreateJITCompilerForModule", "Engine::jit"),
            (
                "LLVMCreateModuleProviderForExistingModule",
                "FuncPassManager::new",
            ),
            ("LLVMCreateTargetMachine", "TargetMachine::new"),
            ("LLVMDisposeModuleProvider", "Drop"),
            (
                "LLVMGlobalAddDebugInfo",
                "Global::add_meta with the kind `dbg`",
            ),
            ("LLVMInitializeNativeAsmParser", "Target::init_native"),
            ("LLVMInitializeNativeAsmPrinter", "Target::init_native"),
            ("LLVMInitializeNativeDisassembler", "Target::init_native"),
            ("LLVMInitializeNativeTarget", "Target::init_native"),
            (
                "LLVMInsertExistingBasicBlockAfterInsertBlock",
                "Block::move_after",
            ),
            ("LLVMInsertIntoBuilder", "Builder::insert"),
            ("LLVMIntPtrTypeInContext", "Layout::int_ptr"),
            ("LLVMIsInBounds", "Instruction::gep_flags"),
            ("LLVMIsTailCall", "Instruction::tail_kind"),
            ("LLVMIsThreadLocal", "Global::thread_local"),
            ("LLVMOrcCreateNewThreadSafeContext", "SafeModule::new"),
            ("LLVMOrcDisposeLLJITBuilder", "LLJITBuilder::build"),
            ("LLVMPointerSize", "Layout::ptr_size"),
            ("LLVMPositionBuilder", "Builder::before and at_end"),
            (
                "LLVMPositionBuilderBeforeDbgRecords",
                "Builder::before_records and at_end",
            ),
            ("LLVMSetIsInBounds", "Instruction::set_gep_flags"),
            ("LLVMSetTailCall", "Instruction::set_tail_kind"),
            ("LLVMSetThreadLocal", "Global::set_thread_local"),
            (
                "llvm_blake3_hasher_init_derive_key",
                "blake3::Hasher::derive",
            ),
            ("lto_codegen_create", "CodeGen::new"),
            ("lto_codegen_debug_options", "CodeGen::set_options"),
            ("lto_initialize_disassembler", "Target::init_all"),
            ("lto_module_create", "Input::new"),
            ("lto_module_create_from_fd", "Input::new"),
            (
                "lto_module_create_from_fd_at_offset",
                "Input::new with a slice",
            ),
            ("lto_module_create_from_memory", "Input::new"),
            ("lto_module_create_from_memory_with_path", "Input::new"),
        ],
    ),
    (
        Reason::Deprecated,
        &[
            ("LLVMAddMetadataToInst", "Builder::copy_debug_loc"),
            ("LLVMAppendBasicBlock", "uses the global context"),
            ("LLVMArrayType", "Type::array"),
            ("LLVMBFloatType", "uses the global context"),
            ("LLVMBuildIntCast", "Builder::int_cast"),
            ("LLVMBuildNUWNeg", "Builder::sub with a flag"),
            ("LLVMConstArray", "Type::const_array"),
            ("LLVMConstInlineAsm", "Type::asm"),
            ("LLVMConstNUWNeg", "Value::const_neg"),
            ("LLVMConstString", "uses the global context"),
            ("LLVMConstStringInContext", "Context::str"),
            ("LLVMConstStruct", "uses the global context"),
            ("LLVMCreateBuilder", "uses the global context"),
            ("LLVMCreateObjectFile", "Binary::new"),
            ("LLVMDisposeObjectFile", "Drop"),
            ("LLVMDoubleType", "uses the global context"),
            ("LLVMFP128Type", "uses the global context"),
            ("LLVMFloatType", "uses the global context"),
            ("LLVMGetArrayLength", "Type::len"),
            ("LLVMGetBitcodeModule", "uses the global context"),
            ("LLVMGetBitcodeModule2", "uses the global context"),
            ("LLVMGetBitcodeModuleInContext", "bit::read_lazy"),
            ("LLVMGetCurrentDebugLocation", "Builder::debug_loc"),
            ("LLVMGetDataLayout", "Module::layout"),
            ("LLVMGetElementAsConstant", "Value::elem"),
            ("LLVMGetGlobalContext", "Context::new"),
            ("LLVMGetMDKindID", "uses the global context"),
            ("LLVMGetSections", "Binary::sections"),
            ("LLVMGetSymbols", "Binary::symbols"),
            ("LLVMGetTypeByName", "Context::named_type"),
            ("LLVMGetValueName", "Value::name"),
            ("LLVMHalfType", "uses the global context"),
            ("LLVMHasUnnamedAddr", "Global::unnamed_addr"),
            ("LLVMInsertBasicBlock", "uses the global context"),
            ("LLVMInt128Type", "uses the global context"),
            ("LLVMInt16Type", "uses the global context"),
            ("LLVMInt1Type", "uses the global context"),
            ("LLVMInt32Type", "uses the global context"),
            ("LLVMInt64Type", "uses the global context"),
            ("LLVMInt8Type", "uses the global context"),
            ("LLVMIntPtrType", "uses the global context"),
            ("LLVMIntPtrTypeForAS", "uses the global context"),
            ("LLVMIntType", "uses the global context"),
            ("LLVMIntrinsicCopyOverloadedName", "Module::intrinsic"),
            ("LLVMIsABranchInst", "Instruction::op"),
            ("LLVMIsConditional", "Instruction::cond"),
            ("LLVMIsSectionIteratorAtEnd", "Binary::sections"),
            ("LLVMIsSymbolIteratorAtEnd", "Binary::symbols"),
            ("LLVMLabelType", "uses the global context"),
            ("LLVMMDNode", "uses the global context"),
            ("LLVMMDNodeInContext", "Metadata::node"),
            ("LLVMMDString", "uses the global context"),
            ("LLVMMDStringInContext", "Metadata::str"),
            ("LLVMModuleCreateWithName", "uses the global context"),
            ("LLVMPPCFP128Type", "uses the global context"),
            ("LLVMParseBitcode", "uses the global context"),
            ("LLVMParseBitcode2", "uses the global context"),
            ("LLVMParseBitcodeInContext", "bit::read"),
            ("LLVMParseIRInContext", "ir::parse"),
            ("LLVMPointerType", "Context::ptr"),
            ("LLVMSetCurrentDebugLocation", "Builder::set_debug_loc"),
            ("LLVMSetDataLayout", "Layout::apply"),
            ("LLVMSetModuleInlineAsm", "Module::set_asm"),
            ("LLVMSetUnnamedAddr", "Global::set_unnamed_addr"),
            ("LLVMSetValueName", "Value::set_name"),
            ("LLVMStructType", "uses the global context"),
            ("LLVMVoidType", "uses the global context"),
            ("LLVMWriteBitcodeToFileHandle", "bit::write_fd"),
            ("LLVMX86AMXType", "uses the global context"),
            ("LLVMX86FP80Type", "uses the global context"),
        ],
    ),
    (
        Reason::Inert,
        &[
            ("LLVMFreeMachineCodeForFunction", "does nothing"),
            ("LLVMGetRelocationValueString", "always empty"),
            ("LLVMIsNewDbgInfoFormat", "always true"),
            ("LLVMRecompileAndRelinkFunction", "always null"),
            ("LLVMSetIsNewDbgInfoFormat", "does nothing"),
            (
                "LLVMStartMultithreaded",
                "returns what rt::is_multithreaded does",
            ),
            ("LLVMStopMultithreaded", "does nothing"),
            (
                "lto_codegen_set_assembler_args",
                "does nothing since LLVM assembles itself",
            ),
            (
                "lto_codegen_set_assembler_path",
                "does nothing since LLVM assembles itself",
            ),
        ],
    ),
];
