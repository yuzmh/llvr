//! Enumerations and flags of debug information.

use llvm_sys::debuginfo::*;

llvr_core::mirror! {
    /// A source language.
    Lang = LLVMDWARFSourceLanguage {
        C89 = LLVMDWARFSourceLanguageC89,
        C = LLVMDWARFSourceLanguageC,
        Ada83 = LLVMDWARFSourceLanguageAda83,
        Cpp = LLVMDWARFSourceLanguageC_plus_plus,
        Cobol74 = LLVMDWARFSourceLanguageCobol74,
        Cobol85 = LLVMDWARFSourceLanguageCobol85,
        Fortran77 = LLVMDWARFSourceLanguageFortran77,
        Fortran90 = LLVMDWARFSourceLanguageFortran90,
        Pascal83 = LLVMDWARFSourceLanguagePascal83,
        Modula2 = LLVMDWARFSourceLanguageModula2,
        Java = LLVMDWARFSourceLanguageJava,
        C99 = LLVMDWARFSourceLanguageC99,
        Ada95 = LLVMDWARFSourceLanguageAda95,
        Fortran95 = LLVMDWARFSourceLanguageFortran95,
        Pli = LLVMDWARFSourceLanguagePLI,
        ObjC = LLVMDWARFSourceLanguageObjC,
        ObjCpp = LLVMDWARFSourceLanguageObjC_plus_plus,
        Upc = LLVMDWARFSourceLanguageUPC,
        D = LLVMDWARFSourceLanguageD,
        Python = LLVMDWARFSourceLanguagePython,
        OpenCl = LLVMDWARFSourceLanguageOpenCL,
        Go = LLVMDWARFSourceLanguageGo,
        Modula3 = LLVMDWARFSourceLanguageModula3,
        Haskell = LLVMDWARFSourceLanguageHaskell,
        Cpp03 = LLVMDWARFSourceLanguageC_plus_plus_03,
        Cpp11 = LLVMDWARFSourceLanguageC_plus_plus_11,
        OCaml = LLVMDWARFSourceLanguageOCaml,
        Rust = LLVMDWARFSourceLanguageRust,
        C11 = LLVMDWARFSourceLanguageC11,
        Swift = LLVMDWARFSourceLanguageSwift,
        Julia = LLVMDWARFSourceLanguageJulia,
        Dylan = LLVMDWARFSourceLanguageDylan,
        Cpp14 = LLVMDWARFSourceLanguageC_plus_plus_14,
        Fortran03 = LLVMDWARFSourceLanguageFortran03,
        Fortran08 = LLVMDWARFSourceLanguageFortran08,
        RenderScript = LLVMDWARFSourceLanguageRenderScript,
        Bliss = LLVMDWARFSourceLanguageBLISS,
        Kotlin = LLVMDWARFSourceLanguageKotlin,
        Zig = LLVMDWARFSourceLanguageZig,
        Crystal = LLVMDWARFSourceLanguageCrystal,
        Cpp17 = LLVMDWARFSourceLanguageC_plus_plus_17,
        Cpp20 = LLVMDWARFSourceLanguageC_plus_plus_20,
        C17 = LLVMDWARFSourceLanguageC17,
        Fortran18 = LLVMDWARFSourceLanguageFortran18,
        Ada2005 = LLVMDWARFSourceLanguageAda2005,
        Ada2012 = LLVMDWARFSourceLanguageAda2012,
        Hip = LLVMDWARFSourceLanguageHIP,
        Assembly = LLVMDWARFSourceLanguageAssembly,
        CSharp = LLVMDWARFSourceLanguageC_sharp,
        Mojo = LLVMDWARFSourceLanguageMojo,
        Glsl = LLVMDWARFSourceLanguageGLSL,
        GlslEs = LLVMDWARFSourceLanguageGLSL_ES,
        Hlsl = LLVMDWARFSourceLanguageHLSL,
        OpenClCpp = LLVMDWARFSourceLanguageOpenCL_CPP,
        CppForOpenCl = LLVMDWARFSourceLanguageCPP_for_OpenCL,
        Sycl = LLVMDWARFSourceLanguageSYCL,
        Ruby = LLVMDWARFSourceLanguageRuby,
        Move = LLVMDWARFSourceLanguageMove,
        Hylo = LLVMDWARFSourceLanguageHylo,
        Metal = LLVMDWARFSourceLanguageMetal,
        MipsAssembler = LLVMDWARFSourceLanguageMips_Assembler,
        GoogleRenderScript = LLVMDWARFSourceLanguageGOOGLE_RenderScript,
        BorlandDelphi = LLVMDWARFSourceLanguageBORLAND_Delphi,
    }

    /// How much debug information is emitted.
    Emission = LLVMDWARFEmissionKind {
        None = LLVMDWARFEmissionKindNone,
        Full = LLVMDWARFEmissionKindFull,
        LineTables = LLVMDWARFEmissionKindLineTablesOnly,
    }

    /// The algorithm of a source file checksum.
    Checksum = LLVMChecksumKind {
        Md5 = CSK_MD5,
        Sha1 = CSK_SHA1,
        Sha256 = CSK_SHA256,
    }

    /// The kind of a macro record.
    MacroKind = LLVMDWARFMacinfoRecordType {
        Define = LLVMDWARFMacinfoRecordTypeDefine,
        Undef = LLVMDWARFMacinfoRecordTypeMacro,
        StartFile = LLVMDWARFMacinfoRecordTypeStartFile,
        EndFile = LLVMDWARFMacinfoRecordTypeEndFile,
        VendorExt = LLVMDWARFMacinfoRecordTypeVendorExt,
    }
}

llvr_core::flags! {
    /// Properties of a debug information entry.
    DiFlags {
        /// No property.
        NONE = LLVMDIFlagZero;
        /// `DIFlagPrivate`.
        PRIVATE = LLVMDIFlagPrivate;
        /// `DIFlagProtected`.
        PROTECTED = LLVMDIFlagProtected;
        /// `DIFlagPublic`.
        PUBLIC = LLVMDIFlagPublic;
        /// `DIFlagFwdDecl`.
        FWD_DECL = LLVMDIFlagFwdDecl;
        /// `DIFlagAppleBlock`.
        APPLE_BLOCK = LLVMDIFlagAppleBlock;
        /// `DIFlagVirtual`.
        VIRTUAL = LLVMDIFlagVirtual;
        /// `DIFlagArtificial`.
        ARTIFICIAL = LLVMDIFlagArtificial;
        /// `DIFlagExplicit`.
        EXPLICIT = LLVMDIFlagExplicit;
        /// `DIFlagPrototyped`.
        PROTOTYPED = LLVMDIFlagPrototyped;
        /// `DIFlagObjcClassComplete`.
        OBJC_CLASS_COMPLETE = LLVMDIFlagObjcClassComplete;
        /// `DIFlagObjectPointer`.
        OBJECT_POINTER = LLVMDIFlagObjectPointer;
        /// `DIFlagVector`.
        VECTOR = LLVMDIFlagVector;
        /// `DIFlagStaticMember`.
        STATIC_MEMBER = LLVMDIFlagStaticMember;
        /// `DIFlagLValueReference`.
        LVALUE_REFERENCE = LLVMDIFlagLValueReference;
        /// `DIFlagRValueReference`.
        RVALUE_REFERENCE = LLVMDIFlagRValueReference;
        /// `DIFlagSingleInheritance`.
        SINGLE_INHERITANCE = LLVMDIFlagSingleInheritance;
        /// `DIFlagMultipleInheritance`.
        MULTIPLE_INHERITANCE = LLVMDIFlagMultipleInheritance;
        /// `DIFlagVirtualInheritance`.
        VIRTUAL_INHERITANCE = LLVMDIFlagVirtualInheritance;
        /// `DIFlagIntroducedVirtual`.
        INTRODUCED_VIRTUAL = LLVMDIFlagIntroducedVirtual;
        /// `DIFlagBitField`.
        BIT_FIELD = LLVMDIFlagBitField;
        /// `DIFlagNoReturn`.
        NO_RETURN = LLVMDIFlagNoReturn;
        /// `DIFlagTypePassByValue`.
        TYPE_PASS_BY_VALUE = LLVMDIFlagTypePassByValue;
        /// `DIFlagTypePassByReference`.
        TYPE_PASS_BY_REFERENCE = LLVMDIFlagTypePassByReference;
        /// `DIFlagEnumClass`.
        ENUM_CLASS = LLVMDIFlagEnumClass;
        /// `DIFlagThunk`.
        THUNK = LLVMDIFlagThunk;
        /// `DIFlagNonTrivial`.
        NON_TRIVIAL = LLVMDIFlagNonTrivial;
        /// `DIFlagBigendian`.
        BIGENDIAN = LLVMDIFlagBigendian;
        /// `DIFlagLittleEndian`.
        LITTLE_ENDIAN = LLVMDIFlagLittleEndian;
        /// `DIFlagIndirectVirtualBase`.
        INDIRECT_VIRTUAL_BASE = LLVMDIFlagIndirectVirtualBase;
        /// `DIFlagAccessibility`.
        ACCESSIBILITY = LLVMDIFlagAccessibility;
        /// `DIFlagPtrToMemberRep`.
        PTR_TO_MEMBER_REP = LLVMDIFlagPtrToMemberRep;
    }
}

/// How the bits of a basic type are interpreted, as a DWARF `DW_ATE` code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Encoding {
    /// `DW_ATE_address`.
    Address = 1,
    /// `DW_ATE_boolean`.
    Boolean = 2,
    /// `DW_ATE_complex_float`.
    ComplexFloat = 3,
    /// `DW_ATE_float`.
    Float = 4,
    /// `DW_ATE_signed`.
    Signed = 5,
    /// `DW_ATE_signed_char`.
    SignedChar = 6,
    /// `DW_ATE_unsigned`.
    Unsigned = 7,
    /// `DW_ATE_unsigned_char`.
    UnsignedChar = 8,
    /// `DW_ATE_imaginary_float`.
    ImaginaryFloat = 9,
    /// `DW_ATE_packed_decimal`.
    PackedDecimal = 10,
    /// `DW_ATE_numeric_string`.
    NumericString = 11,
    /// `DW_ATE_edited`.
    Edited = 12,
    /// `DW_ATE_signed_fixed`.
    SignedFixed = 13,
    /// `DW_ATE_unsigned_fixed`.
    UnsignedFixed = 14,
    /// `DW_ATE_decimal_float`.
    DecimalFloat = 15,
    /// `DW_ATE_UTF`.
    Utf = 16,
    /// `DW_ATE_UCS`.
    Ucs = 17,
    /// `DW_ATE_ASCII`.
    Ascii = 18,
}
