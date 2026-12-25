//! The functions of MLIR that this crate calls, with their types.
//!
//! The first ones are the C interface, as the headers in `mlir-c` declare it. It cannot
//! register single extensions of dialects, so the last ones are functions of C++ with
//! the simplest signature: a reference to the registry, which is what
//! [`MlirDialectRegistry`] holds.

#![allow(
    missing_docs,
    non_snake_case,
    clippy::enum_variant_names,
    reason = "the names and their meaning are those of the headers"
)]

use std::ffi::{c_char, c_int, c_uint, c_void};

use llvm_sys::prelude::{LLVMContextRef, LLVMModuleRef};

macro_rules! handles {
    ($($name:ident, $mut:tt;)*) => {
        $(
            #[repr(C)]
            #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
            pub struct $name {
                pub ptr: *$mut c_void,
            }
        )*
    };
}

handles! {
    MlirContext, mut;
    MlirDialectRegistry, mut;
    MlirDialectHandle, const;
    MlirOperation, mut;
    MlirOpOperand, mut;
    MlirBlock, mut;
    MlirRegion, mut;
    MlirAttribute, const;
    MlirIdentifier, const;
    MlirLocation, const;
    MlirModule, const;
    MlirType, const;
    MlirValue, const;
    MlirAffineExpr, const;
    MlirAffineMap, const;
    MlirIntegerSet, const;
    MlirDiagnostic, mut;
    MlirPassManager, mut;
    MlirOpPassManager, mut;
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MlirStringRef {
    pub data: *const c_char,
    pub length: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MlirLogicalResult {
    pub value: i8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MlirNamedAttribute {
    pub name: MlirIdentifier,
    pub attribute: MlirAttribute,
}

#[repr(C)]
#[derive(Debug)]
pub struct MlirOperationState {
    pub name: MlirStringRef,
    pub location: MlirLocation,
    pub nResults: isize,
    pub results: *mut MlirType,
    pub nOperands: isize,
    pub operands: *mut MlirValue,
    pub nRegions: isize,
    pub regions: *mut MlirRegion,
    pub nSuccessors: isize,
    pub successors: *mut MlirBlock,
    pub nAttributes: isize,
    pub attributes: *mut MlirNamedAttribute,
    pub enableResultTypeInference: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub enum MlirWalkResult {
    MlirWalkResultAdvance,
    MlirWalkResultInterrupt,
    MlirWalkResultSkip,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub enum MlirWalkOrder {
    MlirWalkPreOrder,
    MlirWalkPostOrder,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub enum MlirDiagnosticSeverity {
    MlirDiagnosticError,
    MlirDiagnosticWarning,
    MlirDiagnosticNote,
    MlirDiagnosticRemark,
}

pub type MlirStringCallback = extern "C" fn(MlirStringRef, *mut c_void);
pub type MlirOperationWalkCallback = extern "C" fn(MlirOperation, *mut c_void) -> MlirWalkResult;
pub type MlirDiagnosticHandler = extern "C" fn(MlirDiagnostic, *mut c_void) -> MlirLogicalResult;

unsafe extern "C" {
    // mlir-c/IR.h
    pub fn mlirAttributeGetType(attribute: MlirAttribute) -> MlirType;
    pub fn mlirAttributeParseGet(context: MlirContext, attr: MlirStringRef) -> MlirAttribute;
    pub fn mlirAttributePrint(
        attr: MlirAttribute,
        callback: MlirStringCallback,
        user_data: *mut c_void,
    );
    pub fn mlirBlockAddArgument(block: MlirBlock, ty: MlirType, loc: MlirLocation) -> MlirValue;
    pub fn mlirBlockAppendOwnedOperation(block: MlirBlock, operation: MlirOperation);
    pub fn mlirBlockArgumentGetArgNumber(value: MlirValue) -> isize;
    pub fn mlirBlockArgumentGetOwner(value: MlirValue) -> MlirBlock;
    pub fn mlirBlockCreate(
        n_args: isize,
        args: *const MlirType,
        locs: *const MlirLocation,
    ) -> MlirBlock;
    pub fn mlirBlockGetArgument(block: MlirBlock, pos: isize) -> MlirValue;
    pub fn mlirBlockGetFirstOperation(block: MlirBlock) -> MlirOperation;
    pub fn mlirBlockGetNextInRegion(block: MlirBlock) -> MlirBlock;
    pub fn mlirBlockGetNumArguments(block: MlirBlock) -> isize;
    pub fn mlirBlockGetParentOperation(arg: MlirBlock) -> MlirOperation;
    pub fn mlirBlockGetParentRegion(block: MlirBlock) -> MlirRegion;
    pub fn mlirBlockGetTerminator(block: MlirBlock) -> MlirOperation;
    pub fn mlirBlockInsertOwnedOperationBefore(
        block: MlirBlock,
        reference: MlirOperation,
        operation: MlirOperation,
    );
    pub fn mlirBlockPrint(block: MlirBlock, callback: MlirStringCallback, user_data: *mut c_void);
    pub fn mlirContextAppendDialectRegistry(ctx: MlirContext, registry: MlirDialectRegistry);
    pub fn mlirContextCreateWithThreading(threading_enabled: bool) -> MlirContext;
    pub fn mlirContextDestroy(context: MlirContext);
    pub fn mlirContextEnableMultithreading(context: MlirContext, enable: bool);
    pub fn mlirContextGetAllowUnregisteredDialects(context: MlirContext) -> bool;
    pub fn mlirContextIsRegisteredOperation(context: MlirContext, name: MlirStringRef) -> bool;
    pub fn mlirContextLoadAllAvailableDialects(context: MlirContext);
    pub fn mlirContextSetAllowUnregisteredDialects(context: MlirContext, allow: bool);
    pub fn mlirDialectHandleInsertDialect(arg: MlirDialectHandle, arg: MlirDialectRegistry);
    pub fn mlirDialectRegistryCreate() -> MlirDialectRegistry;
    pub fn mlirDialectRegistryDestroy(registry: MlirDialectRegistry);
    pub fn mlirIdentifierGet(context: MlirContext, str: MlirStringRef) -> MlirIdentifier;
    pub fn mlirIdentifierStr(ident: MlirIdentifier) -> MlirStringRef;
    pub fn mlirLocationCallSiteGet(callee: MlirLocation, caller: MlirLocation) -> MlirLocation;
    pub fn mlirLocationFileLineColGet(
        context: MlirContext,
        filename: MlirStringRef,
        line: c_uint,
        col: c_uint,
    ) -> MlirLocation;
    pub fn mlirLocationFusedGet(
        ctx: MlirContext,
        n_locations: isize,
        locations: *const MlirLocation,
        metadata: MlirAttribute,
    ) -> MlirLocation;
    pub fn mlirLocationGetContext(location: MlirLocation) -> MlirContext;
    pub fn mlirLocationIsAUnknown(location: MlirLocation) -> bool;
    pub fn mlirLocationNameGet(
        context: MlirContext,
        name: MlirStringRef,
        child_loc: MlirLocation,
    ) -> MlirLocation;
    pub fn mlirLocationPrint(
        location: MlirLocation,
        callback: MlirStringCallback,
        user_data: *mut c_void,
    );
    pub fn mlirLocationUnknownGet(context: MlirContext) -> MlirLocation;
    pub fn mlirModuleCreateEmpty(location: MlirLocation) -> MlirModule;
    pub fn mlirModuleCreateParse(context: MlirContext, module: MlirStringRef) -> MlirModule;
    pub fn mlirModuleCreateParseFromFile(
        context: MlirContext,
        file_name: MlirStringRef,
    ) -> MlirModule;
    pub fn mlirModuleDestroy(module: MlirModule);
    pub fn mlirModuleFromOperation(op: MlirOperation) -> MlirModule;
    pub fn mlirModuleGetBody(module: MlirModule) -> MlirBlock;
    pub fn mlirModuleGetOperation(module: MlirModule) -> MlirOperation;
    pub fn mlirOpOperandGetNextUse(op_operand: MlirOpOperand) -> MlirOpOperand;
    pub fn mlirOpOperandGetOperandNumber(op_operand: MlirOpOperand) -> c_uint;
    pub fn mlirOpOperandGetOwner(op_operand: MlirOpOperand) -> MlirOperation;
    pub fn mlirOpResultGetOwner(value: MlirValue) -> MlirOperation;
    pub fn mlirOpResultGetResultNumber(value: MlirValue) -> isize;
    pub fn mlirOperationClone(op: MlirOperation) -> MlirOperation;
    pub fn mlirOperationCreate(state: *mut MlirOperationState) -> MlirOperation;
    pub fn mlirOperationDestroy(op: MlirOperation);
    pub fn mlirOperationGetAttribute(op: MlirOperation, pos: isize) -> MlirNamedAttribute;
    pub fn mlirOperationGetAttributeByName(op: MlirOperation, name: MlirStringRef)
    -> MlirAttribute;
    pub fn mlirOperationGetBlock(op: MlirOperation) -> MlirBlock;
    pub fn mlirOperationGetContext(op: MlirOperation) -> MlirContext;
    pub fn mlirOperationGetLocation(op: MlirOperation) -> MlirLocation;
    pub fn mlirOperationGetName(op: MlirOperation) -> MlirIdentifier;
    pub fn mlirOperationGetNextInBlock(op: MlirOperation) -> MlirOperation;
    pub fn mlirOperationGetNumAttributes(op: MlirOperation) -> isize;
    pub fn mlirOperationGetNumOperands(op: MlirOperation) -> isize;
    pub fn mlirOperationGetNumRegions(op: MlirOperation) -> isize;
    pub fn mlirOperationGetNumResults(op: MlirOperation) -> isize;
    pub fn mlirOperationGetNumSuccessors(op: MlirOperation) -> isize;
    pub fn mlirOperationGetOperand(op: MlirOperation, pos: isize) -> MlirValue;
    pub fn mlirOperationGetParentOperation(op: MlirOperation) -> MlirOperation;
    pub fn mlirOperationGetRegion(op: MlirOperation, pos: isize) -> MlirRegion;
    pub fn mlirOperationGetResult(op: MlirOperation, pos: isize) -> MlirValue;
    pub fn mlirOperationGetSuccessor(op: MlirOperation, pos: isize) -> MlirBlock;
    pub fn mlirOperationMoveBefore(op: MlirOperation, other: MlirOperation);
    pub fn mlirOperationPrint(
        op: MlirOperation,
        callback: MlirStringCallback,
        user_data: *mut c_void,
    );
    pub fn mlirOperationRemoveAttributeByName(op: MlirOperation, name: MlirStringRef) -> bool;
    pub fn mlirOperationSetAttributeByName(
        op: MlirOperation,
        name: MlirStringRef,
        attr: MlirAttribute,
    );
    pub fn mlirOperationSetLocation(op: MlirOperation, loc: MlirLocation);
    pub fn mlirOperationSetOperand(op: MlirOperation, pos: isize, new_value: MlirValue);
    pub fn mlirOperationStateAddAttributes(
        state: *mut MlirOperationState,
        n: isize,
        attributes: *const MlirNamedAttribute,
    );
    pub fn mlirOperationStateAddOperands(
        state: *mut MlirOperationState,
        n: isize,
        operands: *const MlirValue,
    );
    pub fn mlirOperationStateAddOwnedRegions(
        state: *mut MlirOperationState,
        n: isize,
        regions: *const MlirRegion,
    );
    pub fn mlirOperationStateAddResults(
        state: *mut MlirOperationState,
        n: isize,
        results: *const MlirType,
    );
    pub fn mlirOperationStateAddSuccessors(
        state: *mut MlirOperationState,
        n: isize,
        successors: *const MlirBlock,
    );
    pub fn mlirOperationStateEnableResultTypeInference(state: *mut MlirOperationState);
    pub fn mlirOperationStateGet(name: MlirStringRef, loc: MlirLocation) -> MlirOperationState;
    pub fn mlirOperationVerify(op: MlirOperation) -> bool;
    pub fn mlirOperationWalk(
        op: MlirOperation,
        callback: MlirOperationWalkCallback,
        user_data: *mut c_void,
        walk_order: MlirWalkOrder,
    );
    pub fn mlirRegionAppendOwnedBlock(region: MlirRegion, block: MlirBlock);
    pub fn mlirRegionCreate() -> MlirRegion;
    pub fn mlirRegionGetFirstBlock(region: MlirRegion) -> MlirBlock;
    pub fn mlirTypeGetContext(ty: MlirType) -> MlirContext;
    pub fn mlirTypeParseGet(context: MlirContext, ty: MlirStringRef) -> MlirType;
    pub fn mlirTypePrint(ty: MlirType, callback: MlirStringCallback, user_data: *mut c_void);
    pub fn mlirValueGetFirstUse(value: MlirValue) -> MlirOpOperand;
    pub fn mlirValueGetLocation(v: MlirValue) -> MlirLocation;
    pub fn mlirValueGetType(value: MlirValue) -> MlirType;
    pub fn mlirValueIsABlockArgument(value: MlirValue) -> bool;
    pub fn mlirValueIsAOpResult(value: MlirValue) -> bool;
    pub fn mlirValuePrint(value: MlirValue, callback: MlirStringCallback, user_data: *mut c_void);
    pub fn mlirValueReplaceAllUsesOfWith(of: MlirValue, with: MlirValue);
    pub fn mlirValueSetType(value: MlirValue, ty: MlirType);

    // mlir-c/BuiltinTypes.h
    pub fn mlirBF16TypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirF16TypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirF32TypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirF64TypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirFloat4E2M1FNTypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirFloat6E2M3FNTypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirFloat6E3M2FNTypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirFloat8E3M4TypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirFloat8E4M3B11FNUZTypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirFloat8E4M3FNTypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirFloat8E4M3FNUZTypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirFloat8E4M3TypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirFloat8E5M2FNUZTypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirFloat8E5M2TypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirFloat8E8M0FNUTypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirFloatTypeGetWidth(ty: MlirType) -> c_uint;
    pub fn mlirFunctionTypeGet(
        ctx: MlirContext,
        num_inputs: isize,
        inputs: *const MlirType,
        num_results: isize,
        results: *const MlirType,
    ) -> MlirType;
    pub fn mlirFunctionTypeGetInput(ty: MlirType, pos: isize) -> MlirType;
    pub fn mlirFunctionTypeGetNumInputs(ty: MlirType) -> isize;
    pub fn mlirFunctionTypeGetNumResults(ty: MlirType) -> isize;
    pub fn mlirFunctionTypeGetResult(ty: MlirType, pos: isize) -> MlirType;
    pub fn mlirIndexTypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirIntegerTypeGet(ctx: MlirContext, bitwidth: c_uint) -> MlirType;
    pub fn mlirIntegerTypeGetWidth(ty: MlirType) -> c_uint;
    pub fn mlirIntegerTypeIsSigned(ty: MlirType) -> bool;
    pub fn mlirIntegerTypeIsSignless(ty: MlirType) -> bool;
    pub fn mlirMemRefTypeGetChecked(
        loc: MlirLocation,
        element_type: MlirType,
        rank: isize,
        shape: *const i64,
        layout: MlirAttribute,
        memory_space: MlirAttribute,
    ) -> MlirType;
    pub fn mlirMemRefTypeGetMemorySpace(ty: MlirType) -> MlirAttribute;
    pub fn mlirNoneTypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirRankedTensorTypeGetChecked(
        loc: MlirLocation,
        rank: isize,
        shape: *const i64,
        element_type: MlirType,
        encoding: MlirAttribute,
    ) -> MlirType;
    pub fn mlirShapedTypeGetDimSize(ty: MlirType, dim: isize) -> i64;
    pub fn mlirShapedTypeGetElementType(ty: MlirType) -> MlirType;
    pub fn mlirShapedTypeGetRank(ty: MlirType) -> i64;
    pub fn mlirShapedTypeHasRank(ty: MlirType) -> bool;
    pub fn mlirShapedTypeHasStaticShape(ty: MlirType) -> bool;
    pub fn mlirTF32TypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirTypeIsAFloat(ty: MlirType) -> bool;
    pub fn mlirTypeIsAFunction(ty: MlirType) -> bool;
    pub fn mlirTypeIsAIndex(ty: MlirType) -> bool;
    pub fn mlirTypeIsAInteger(ty: MlirType) -> bool;
    pub fn mlirTypeIsAMemRef(ty: MlirType) -> bool;
    pub fn mlirTypeIsANone(ty: MlirType) -> bool;
    pub fn mlirTypeIsAShaped(ty: MlirType) -> bool;
    pub fn mlirTypeIsATensor(ty: MlirType) -> bool;
    pub fn mlirTypeIsAVector(ty: MlirType) -> bool;
    pub fn mlirVectorTypeGetChecked(
        loc: MlirLocation,
        rank: isize,
        shape: *const i64,
        element_type: MlirType,
    ) -> MlirType;

    // mlir-c/BuiltinAttributes.h
    pub fn mlirAffineMapAttrGet(map: MlirAffineMap) -> MlirAttribute;
    pub fn mlirAffineMapAttrGetValue(attr: MlirAttribute) -> MlirAffineMap;
    pub fn mlirArrayAttrGet(
        ctx: MlirContext,
        num_elements: isize,
        elements: *const MlirAttribute,
    ) -> MlirAttribute;
    pub fn mlirArrayAttrGetElement(attr: MlirAttribute, pos: isize) -> MlirAttribute;
    pub fn mlirArrayAttrGetNumElements(attr: MlirAttribute) -> isize;
    pub fn mlirAttributeGetNull() -> MlirAttribute;
    pub fn mlirAttributeIsAAffineMap(attr: MlirAttribute) -> bool;
    pub fn mlirAttributeIsAArray(attr: MlirAttribute) -> bool;
    pub fn mlirAttributeIsABool(attr: MlirAttribute) -> bool;
    pub fn mlirAttributeIsAFlatSymbolRef(attr: MlirAttribute) -> bool;
    pub fn mlirAttributeIsAFloat(attr: MlirAttribute) -> bool;
    pub fn mlirAttributeIsAInteger(attr: MlirAttribute) -> bool;
    pub fn mlirAttributeIsAString(attr: MlirAttribute) -> bool;
    pub fn mlirAttributeIsAType(attr: MlirAttribute) -> bool;
    pub fn mlirBoolAttrGet(ctx: MlirContext, value: c_int) -> MlirAttribute;
    pub fn mlirBoolAttrGetValue(attr: MlirAttribute) -> bool;
    pub fn mlirDenseElementsAttrRawBufferGet(
        shaped_type: MlirType,
        raw_buffer_size: usize,
        raw_buffer: *const c_void,
    ) -> MlirAttribute;
    pub fn mlirDenseElementsAttrSplatGet(
        shaped_type: MlirType,
        element: MlirAttribute,
    ) -> MlirAttribute;
    pub fn mlirDenseI32ArrayGet(ctx: MlirContext, size: isize, values: *const i32)
    -> MlirAttribute;
    pub fn mlirDenseI64ArrayGet(ctx: MlirContext, size: isize, values: *const i64)
    -> MlirAttribute;
    pub fn mlirDictionaryAttrGet(
        ctx: MlirContext,
        num_elements: isize,
        elements: *const MlirNamedAttribute,
    ) -> MlirAttribute;
    pub fn mlirFlatSymbolRefAttrGet(ctx: MlirContext, symbol: MlirStringRef) -> MlirAttribute;
    pub fn mlirFlatSymbolRefAttrGetValue(attr: MlirAttribute) -> MlirStringRef;
    pub fn mlirFloatAttrDoubleGet(ctx: MlirContext, ty: MlirType, value: f64) -> MlirAttribute;
    pub fn mlirFloatAttrGetValueDouble(attr: MlirAttribute) -> f64;
    pub fn mlirIntegerAttrGet(ty: MlirType, value: i64) -> MlirAttribute;
    pub fn mlirIntegerAttrGetFromWords(
        ty: MlirType,
        num_words: c_uint,
        words: *const u64,
    ) -> MlirAttribute;
    pub fn mlirIntegerAttrGetValueBitWidth(attr: MlirAttribute) -> c_uint;
    pub fn mlirIntegerAttrGetValueInt(attr: MlirAttribute) -> i64;
    pub fn mlirIntegerAttrGetValueSInt(attr: MlirAttribute) -> i64;
    pub fn mlirIntegerAttrGetValueUInt(attr: MlirAttribute) -> u64;
    pub fn mlirIntegerSetAttrGet(set: MlirIntegerSet) -> MlirAttribute;
    pub fn mlirStridedLayoutAttrGet(
        ctx: MlirContext,
        offset: i64,
        num_strides: isize,
        strides: *const i64,
    ) -> MlirAttribute;
    pub fn mlirStringAttrGet(ctx: MlirContext, str: MlirStringRef) -> MlirAttribute;
    pub fn mlirStringAttrGetValue(attr: MlirAttribute) -> MlirStringRef;
    pub fn mlirTypeAttrGet(ty: MlirType) -> MlirAttribute;
    pub fn mlirTypeAttrGetValue(attr: MlirAttribute) -> MlirType;
    pub fn mlirUnitAttrGet(ctx: MlirContext) -> MlirAttribute;

    // mlir-c/AffineExpr.h
    pub fn mlirAffineAddExprGet(lhs: MlirAffineExpr, rhs: MlirAffineExpr) -> MlirAffineExpr;
    pub fn mlirAffineBinaryOpExprGetLHS(affine_expr: MlirAffineExpr) -> MlirAffineExpr;
    pub fn mlirAffineBinaryOpExprGetRHS(affine_expr: MlirAffineExpr) -> MlirAffineExpr;
    pub fn mlirAffineCeilDivExprGet(lhs: MlirAffineExpr, rhs: MlirAffineExpr) -> MlirAffineExpr;
    pub fn mlirAffineConstantExprGet(ctx: MlirContext, constant: i64) -> MlirAffineExpr;
    pub fn mlirAffineDimExprGet(ctx: MlirContext, position: isize) -> MlirAffineExpr;
    pub fn mlirAffineDimExprGetPosition(affine_expr: MlirAffineExpr) -> isize;
    pub fn mlirAffineExprGetContext(affine_expr: MlirAffineExpr) -> MlirContext;
    pub fn mlirAffineExprIsABinary(affine_expr: MlirAffineExpr) -> bool;
    pub fn mlirAffineExprIsADim(affine_expr: MlirAffineExpr) -> bool;
    pub fn mlirAffineExprIsASymbol(affine_expr: MlirAffineExpr) -> bool;
    pub fn mlirAffineExprPrint(
        affine_expr: MlirAffineExpr,
        callback: MlirStringCallback,
        user_data: *mut c_void,
    );
    pub fn mlirAffineFloorDivExprGet(lhs: MlirAffineExpr, rhs: MlirAffineExpr) -> MlirAffineExpr;
    pub fn mlirAffineModExprGet(lhs: MlirAffineExpr, rhs: MlirAffineExpr) -> MlirAffineExpr;
    pub fn mlirAffineMulExprGet(lhs: MlirAffineExpr, rhs: MlirAffineExpr) -> MlirAffineExpr;
    pub fn mlirAffineSymbolExprGet(ctx: MlirContext, position: isize) -> MlirAffineExpr;
    pub fn mlirAffineSymbolExprGetPosition(affine_expr: MlirAffineExpr) -> isize;

    // mlir-c/AffineMap.h
    pub fn mlirAffineMapGet(
        ctx: MlirContext,
        dim_count: isize,
        symbol_count: isize,
        n_affine_exprs: isize,
        affine_exprs: *mut MlirAffineExpr,
    ) -> MlirAffineMap;
    pub fn mlirAffineMapGetNumDims(affine_map: MlirAffineMap) -> isize;
    pub fn mlirAffineMapGetNumResults(affine_map: MlirAffineMap) -> isize;
    pub fn mlirAffineMapGetNumSymbols(affine_map: MlirAffineMap) -> isize;
    pub fn mlirAffineMapGetResult(affine_map: MlirAffineMap, pos: isize) -> MlirAffineExpr;
    pub fn mlirAffineMapMultiDimIdentityGet(ctx: MlirContext, num_dims: isize) -> MlirAffineMap;
    pub fn mlirAffineMapPrint(
        affine_map: MlirAffineMap,
        callback: MlirStringCallback,
        user_data: *mut c_void,
    );

    // mlir-c/IntegerSet.h
    pub fn mlirIntegerSetGet(
        context: MlirContext,
        num_dims: isize,
        num_symbols: isize,
        num_constraints: isize,
        constraints: *const MlirAffineExpr,
        eq_flags: *const bool,
    ) -> MlirIntegerSet;
    pub fn mlirIntegerSetPrint(
        set: MlirIntegerSet,
        callback: MlirStringCallback,
        user_data: *mut c_void,
    );

    // mlir-c/Diagnostics.h
    pub fn mlirContextAttachDiagnosticHandler(
        context: MlirContext,
        handler: MlirDiagnosticHandler,
        user_data: *mut c_void,
        deleteUserData: Option<extern "C" fn(*mut c_void)>,
    ) -> u64;
    pub fn mlirContextDetachDiagnosticHandler(context: MlirContext, id: u64);
    pub fn mlirDiagnosticGetLocation(diagnostic: MlirDiagnostic) -> MlirLocation;
    pub fn mlirDiagnosticGetNote(diagnostic: MlirDiagnostic, pos: isize) -> MlirDiagnostic;
    pub fn mlirDiagnosticGetNumNotes(diagnostic: MlirDiagnostic) -> isize;
    pub fn mlirDiagnosticGetSeverity(diagnostic: MlirDiagnostic) -> MlirDiagnosticSeverity;
    pub fn mlirDiagnosticPrint(
        diagnostic: MlirDiagnostic,
        callback: MlirStringCallback,
        user_data: *mut c_void,
    );

    // mlir-c/Pass.h
    pub fn mlirOpPassManagerAddPipeline(
        pass_manager: MlirOpPassManager,
        pipeline_elements: MlirStringRef,
        callback: MlirStringCallback,
        user_data: *mut c_void,
    ) -> MlirLogicalResult;
    pub fn mlirPassManagerCreate(ctx: MlirContext) -> MlirPassManager;
    pub fn mlirPassManagerDestroy(pass_manager: MlirPassManager);
    pub fn mlirPassManagerEnableVerifier(pass_manager: MlirPassManager, enable: bool);
    pub fn mlirPassManagerGetAsOpPassManager(pass_manager: MlirPassManager) -> MlirOpPassManager;
    pub fn mlirPassManagerRunOnOp(
        pass_manager: MlirPassManager,
        op: MlirOperation,
    ) -> MlirLogicalResult;
    pub fn mlirPrintPassPipeline(
        pass_manager: MlirOpPassManager,
        callback: MlirStringCallback,
        user_data: *mut c_void,
    );

    // mlir-c/Dialect/Affine.h
    pub fn mlirGetDialectHandle__affine__() -> MlirDialectHandle;

    // mlir-c/Dialect/Arith.h
    pub fn mlirGetDialectHandle__arith__() -> MlirDialectHandle;

    // mlir-c/Dialect/Bufferization.h
    pub fn mlirGetDialectHandle__bufferization__() -> MlirDialectHandle;

    // mlir-c/Dialect/ControlFlow.h
    pub fn mlirGetDialectHandle__cf__() -> MlirDialectHandle;

    // mlir-c/Dialect/Func.h
    pub fn mlirFuncSetArgAttr(
        op: MlirOperation,
        pos: isize,
        name: MlirStringRef,
        attr: MlirAttribute,
    );
    pub fn mlirGetDialectHandle__func__() -> MlirDialectHandle;

    // mlir-c/Dialect/GPU.h
    pub fn mlirGetDialectHandle__gpu__() -> MlirDialectHandle;

    // mlir-c/Dialect/LLVM.h
    pub fn mlirGetDialectHandle__llvm__() -> MlirDialectHandle;
    pub fn mlirLLVMArrayTypeGet(element_type: MlirType, num_elements: c_uint) -> MlirType;
    pub fn mlirLLVMFunctionTypeGet(
        result_type: MlirType,
        n_argument_types: isize,
        argument_types: *const MlirType,
        is_var_arg: bool,
    ) -> MlirType;
    pub fn mlirLLVMFunctionTypeGetInput(ty: MlirType, pos: isize) -> MlirType;
    pub fn mlirLLVMFunctionTypeGetNumInputs(ty: MlirType) -> isize;
    pub fn mlirLLVMPointerTypeGet(ctx: MlirContext, address_space: c_uint) -> MlirType;
    pub fn mlirLLVMStructTypeLiteralGetChecked(
        loc: MlirLocation,
        n_field_types: isize,
        field_types: *const MlirType,
        is_packed: bool,
    ) -> MlirType;
    pub fn mlirLLVMVoidTypeGet(ctx: MlirContext) -> MlirType;
    pub fn mlirTypeIsALLVMFunctionType(ty: MlirType) -> bool;

    // mlir-c/Dialect/Linalg.h
    pub fn mlirGetDialectHandle__linalg__() -> MlirDialectHandle;
    pub fn mlirLinalgFillBuiltinNamedOpRegion(mlir_op: MlirOperation);

    // mlir-c/Dialect/Math.h
    pub fn mlirGetDialectHandle__math__() -> MlirDialectHandle;

    // mlir-c/Dialect/MemRef.h
    pub fn mlirGetDialectHandle__memref__() -> MlirDialectHandle;

    // mlir-c/Dialect/NVVM.h
    pub fn mlirGetDialectHandle__nvvm__() -> MlirDialectHandle;

    // mlir-c/Dialect/ROCDL.h
    pub fn mlirGetDialectHandle__rocdl__() -> MlirDialectHandle;

    // mlir-c/Dialect/SCF.h
    pub fn mlirGetDialectHandle__scf__() -> MlirDialectHandle;

    // mlir-c/Dialect/Tensor.h
    pub fn mlirGetDialectHandle__tensor__() -> MlirDialectHandle;

    // mlir-c/Dialect/Transform.h
    pub fn mlirGetDialectHandle__transform__() -> MlirDialectHandle;

    // mlir-c/Dialect/Vector.h
    pub fn mlirGetDialectHandle__vector__() -> MlirDialectHandle;

    // mlir-c/Target/LLVMIR.h
    pub fn mlirTranslateModuleToLLVMIR(
        module: MlirOperation,
        context: LLVMContextRef,
    ) -> LLVMModuleRef;

    // mlir/Conversion/Passes.capi.h.inc
    pub fn mlirRegisterConversionArithToLLVMConversionPass();
    pub fn mlirRegisterConversionConvertBufferizationToMemRefPass();
    pub fn mlirRegisterConversionConvertControlFlowToLLVMPass();
    pub fn mlirRegisterConversionConvertFuncToLLVMPass();
    pub fn mlirRegisterConversionConvertGpuOpsToNVVMOps();
    pub fn mlirRegisterConversionConvertGpuOpsToROCDLOps();
    pub fn mlirRegisterConversionConvertMathToLLVMPass();
    pub fn mlirRegisterConversionConvertMathToLibmPass();
    pub fn mlirRegisterConversionConvertMathToNVVM();
    pub fn mlirRegisterConversionConvertMathToROCDL();
    pub fn mlirRegisterConversionConvertNVVMToLLVMPass();
    pub fn mlirRegisterConversionConvertParallelLoopToGpuPass();
    pub fn mlirRegisterConversionConvertTensorToLinalgPass();
    pub fn mlirRegisterConversionConvertToLLVMPass();
    pub fn mlirRegisterConversionConvertVectorToLLVMPass();
    pub fn mlirRegisterConversionConvertVectorToSCF();
    pub fn mlirRegisterConversionFinalizeMemRefToLLVMConversionPass();
    pub fn mlirRegisterConversionLiftControlFlowToSCFPass();
    pub fn mlirRegisterConversionLowerAffinePass();
    pub fn mlirRegisterConversionReconcileUnrealizedCastsPass();
    pub fn mlirRegisterConversionSCFToControlFlowPass();
    pub fn mlirRegisterConversionSetLLVMModuleDataLayoutPass();
    pub fn mlirRegisterConversionUBToLLVMConversionPass();

    // mlir/Dialect/Affine/Transforms/Passes.capi.h.inc
    pub fn mlirRegisterAffinePasses();

    // mlir/Dialect/Arith/Transforms/Passes.capi.h.inc
    pub fn mlirRegisterArithPasses();

    // mlir/Dialect/Bufferization/Transforms/Passes.capi.h.inc
    pub fn mlirRegisterBufferizationPasses();

    // mlir/Dialect/Func/Transforms/Passes.capi.h.inc
    pub fn mlirRegisterFuncPasses();

    // mlir/Dialect/GPU/Transforms/Passes.capi.h.inc
    pub fn mlirRegisterGPUPasses();

    // mlir/Dialect/LLVMIR/Transforms/Passes.capi.h.inc
    pub fn mlirRegisterLLVMPasses();

    // mlir/Dialect/Linalg/Passes.capi.h.inc
    pub fn mlirRegisterLinalgPasses();

    // mlir/Dialect/Math/Transforms/Passes.capi.h.inc
    pub fn mlirRegisterMathPasses();

    // mlir/Dialect/MemRef/Transforms/Passes.capi.h.inc
    pub fn mlirRegisterMemRefPasses();

    // mlir/Dialect/SCF/Transforms/Passes.capi.h.inc
    pub fn mlirRegisterSCFPasses();

    // mlir/Dialect/Tensor/Transforms/Passes.capi.h.inc
    pub fn mlirRegisterTensorPasses();

    // mlir/Dialect/Transform/Transforms/Passes.capi.h.inc
    pub fn mlirRegisterTransformPasses();

    // mlir/Dialect/Vector/Transforms/Passes.capi.h.inc
    pub fn mlirRegisterVectorPasses();

    // mlir/Transforms/Transforms.capi.h.inc
    pub fn mlirRegisterTransformsPasses();
}

unsafe extern "C" {
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6affine44registerValueBoundsOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerValueBoundsOpInterfaceExternalModels@affine@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn affineBounds(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6affine33registerTransformDialectExtensionERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerTransformDialectExtension@affine@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn affineTransform(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir5arith44registerValueBoundsOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerValueBoundsOpInterfaceExternalModels@arith@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn arithBounds(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir5arith45registerBufferizableOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerBufferizableOpInterfaceExternalModels@arith@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn arithBuffer(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir5arith51registerBufferDeallocationOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerBufferDeallocationOpInterfaceExternalModels@arith@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn arithDealloc(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir5arith47registerBufferViewFlowOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerBufferViewFlowOpInterfaceExternalModels@arith@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn arithFlow(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir5arith35registerConvertArithToLLVMInterfaceERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerConvertArithToLLVMInterface@arith@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn arithToLlvm(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir13bufferization33registerTransformDialectExtensionERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerTransformDialectExtension@bufferization@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn bufferizationTransform(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir7builtin37registerCastOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerCastOpInterfaceExternalModels@builtin@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn builtinCasts(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir33registerBuiltinDialectTranslationERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerBuiltinDialectTranslation@mlir@@YAXAEAVDialectRegistry@1@@Z"
    )]
    pub fn builtinTranslate(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir2cf45registerBufferizableOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerBufferizableOpInterfaceExternalModels@cf@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn cfBuffer(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir2cf51registerBufferDeallocationOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerBufferDeallocationOpInterfaceExternalModels@cf@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn cfDealloc(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir2cf41registerConvertControlFlowToLLVMInterfaceERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerConvertControlFlowToLLVMInterface@cf@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn cfToLlvm(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir13bufferization8func_ext45registerBufferizableOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerBufferizableOpInterfaceExternalModels@func_ext@bufferization@mlir@@YAXAEAVDialectRegistry@3@@Z"
    )]
    pub fn funcBuffer(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir4func24registerInlinerExtensionERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerInlinerExtension@func@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn funcInline(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir34registerConvertFuncToLLVMInterfaceERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerConvertFuncToLLVMInterface@mlir@@YAXAEAVDialectRegistry@1@@Z"
    )]
    pub fn funcToLlvm(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir4func33registerTransformDialectExtensionERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerTransformDialectExtension@func@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn funcTransform(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir3gpu44registerValueBoundsOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerValueBoundsOpInterfaceExternalModels@gpu@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn gpuBounds(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir3gpu51registerBufferDeallocationOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerBufferDeallocationOpInterfaceExternalModels@gpu@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn gpuDealloc(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir3gpu56registerOffloadingLLVMTranslationInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerOffloadingLLVMTranslationInterfaceExternalModels@gpu@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn gpuOffload(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir3gpu33registerConvertGpuToLLVMInterfaceERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerConvertGpuToLLVMInterface@gpu@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn gpuToLlvm(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir4NVVM33registerConvertGpuToNVVMInterfaceERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerConvertGpuToNVVMInterface@NVVM@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn gpuToNvvm(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir3gpu33registerTransformDialectExtensionERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerTransformDialectExtension@gpu@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn gpuTransform(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir29registerGPUDialectTranslationERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerGPUDialectTranslation@mlir@@YAXAEAVDialectRegistry@1@@Z"
    )]
    pub fn gpuTranslate(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir44registerConvertToLLVMDependentDialectLoadingERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerConvertToLLVMDependentDialectLoading@mlir@@YAXAEAVDialectRegistry@1@@Z"
    )]
    pub fn lazyToLlvm(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6linalg42registerAllDialectInterfaceImplementationsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerAllDialectInterfaceImplementations@linalg@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn linalgAll(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6linalg33registerTransformDialectExtensionERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerTransformDialectExtension@linalg@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn linalgTransform(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir4LLVM24registerInlinerInterfaceERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerInlinerInterface@LLVM@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn llvmInline(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir30registerLLVMDialectTranslationERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerLLVMDialectTranslation@mlir@@YAXAEAVDialectRegistry@1@@Z"
    )]
    pub fn llvmTranslate(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir9transform21registerLoopExtensionERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerLoopExtension@transform@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn loopTransform(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir34registerConvertMathToLLVMInterfaceERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerConvertMathToLLVMInterface@mlir@@YAXAEAVDialectRegistry@1@@Z"
    )]
    pub fn mathToLlvm(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6memref43registerAllocationOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerAllocationOpInterfaceExternalModels@memref@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn memrefAlloc(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6memref44registerValueBoundsOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerValueBoundsOpInterfaceExternalModels@memref@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn memrefBounds(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6memref47registerBufferViewFlowOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerBufferViewFlowOpInterfaceExternalModels@memref@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn memrefFlow(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6memref32registerMemorySlotExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerMemorySlotExternalModels@memref@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn memrefSlot(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir36registerConvertMemRefToLLVMInterfaceERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerConvertMemRefToLLVMInterface@mlir@@YAXAEAVDialectRegistry@1@@Z"
    )]
    pub fn memrefToLlvm(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6memref33registerTransformDialectExtensionERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerTransformDialectExtension@memref@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn memrefTransform(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir4NVVM41registerNVVMTargetInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerNVVMTargetInterfaceExternalModels@NVVM@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn nvvmTarget(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir34registerConvertNVVMToLLVMInterfaceERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerConvertNVVMToLLVMInterface@mlir@@YAXAEAVDialectRegistry@1@@Z"
    )]
    pub fn nvvmToLlvm(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir30registerNVVMDialectTranslationERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerNVVMDialectTranslation@mlir@@YAXAEAVDialectRegistry@1@@Z"
    )]
    pub fn nvvmTranslate(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir5ROCDL42registerROCDLTargetInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerROCDLTargetInterfaceExternalModels@ROCDL@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn rocdlTarget(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir31registerROCDLDialectTranslationERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerROCDLDialectTranslation@mlir@@YAXAEAVDialectRegistry@1@@Z"
    )]
    pub fn rocdlTranslate(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir3scf44registerValueBoundsOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerValueBoundsOpInterfaceExternalModels@scf@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn scfBounds(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir3scf45registerBufferizableOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerBufferizableOpInterfaceExternalModels@scf@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn scfBuffer(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir3scf51registerBufferDeallocationOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerBufferDeallocationOpInterfaceExternalModels@scf@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn scfDealloc(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir3scf33registerTransformDialectExtensionERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerTransformDialectExtension@scf@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn scfTransform(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6tensor44registerValueBoundsOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerValueBoundsOpInterfaceExternalModels@tensor@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn tensorBounds(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6tensor45registerBufferizableOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerBufferizableOpInterfaceExternalModels@tensor@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn tensorBuffer(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6tensor42registerInferTypeOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerInferTypeOpInterfaceExternalModels@tensor@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn tensorInfer(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6tensor39registerSubsetOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerSubsetOpInterfaceExternalModels@tensor@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn tensorSubset(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6tensor37registerTilingInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerTilingInterfaceExternalModels@tensor@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn tensorTiling(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6tensor33registerTransformDialectExtensionERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerTransformDialectExtension@tensor@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn tensorTransform(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir2ub32registerConvertUBToLLVMInterfaceERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerConvertUBToLLVMInterface@ub@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn ubToLlvm(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6vector44registerValueBoundsOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerValueBoundsOpInterfaceExternalModels@vector@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn vectorBounds(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6vector45registerBufferizableOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerBufferizableOpInterfaceExternalModels@vector@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn vectorBuffer(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6vector39registerSubsetOpInterfaceExternalModelsERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerSubsetOpInterfaceExternalModels@vector@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn vectorSubset(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6vector36registerConvertVectorToLLVMInterfaceERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerConvertVectorToLLVMInterface@vector@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn vectorToLlvm(reg: MlirDialectRegistry);
    #[cfg_attr(
        not(target_env = "msvc"),
        link_name = "_ZN4mlir6vector33registerTransformDialectExtensionERNS_15DialectRegistryE"
    )]
    #[cfg_attr(
        target_env = "msvc",
        link_name = "?registerTransformDialectExtension@vector@mlir@@YAXAEAVDialectRegistry@2@@Z"
    )]
    pub fn vectorTransform(reg: MlirDialectRegistry);
}
