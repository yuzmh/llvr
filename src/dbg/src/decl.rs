//! Descriptions of entities.

use llvr_core::Metadata;

use crate::{DiFlags, Emission, Lang};

/// Where an entity is declared.
#[derive(Clone, Copy, Debug, Default)]
pub struct Decl<'a, 'm> {
    /// The enclosing scope.
    pub scope: Option<Metadata<'m>>,
    /// The name.
    pub name: &'a str,
    /// The file.
    pub file: Option<Metadata<'m>>,
    /// The line, or zero.
    pub line: u32,
}

/// The size of an entity in bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Bits {
    /// The size.
    pub size: u64,
    /// The alignment, or zero for the natural one.
    pub align: u32,
}

impl Bits {
    /// A size with the natural alignment.
    pub fn new(size: u64) -> Self {
        Self { size, align: 0 }
    }
}

/// The options of a compile unit.
#[derive(Clone, Copy, Debug)]
pub struct Unit<'a, 'm> {
    /// The source language.
    pub lang: Lang,
    /// The main file.
    pub file: Metadata<'m>,
    /// The name and version of the compiler.
    pub producer: &'a str,
    /// Whether the code is optimized.
    pub optimized: bool,
    /// The command line options of the compiler.
    pub flags: &'a str,
    /// The version of the Objective-C runtime.
    pub runtime: u32,
    /// The name of the split debug file.
    pub split_name: &'a str,
    /// How much information is emitted.
    pub emission: Emission,
    /// The identifier of the split debug file.
    pub dwo_id: u32,
    /// Whether inlined functions are described in the main file.
    pub split_inlining: bool,
    /// Whether to emit extra information for profiling.
    pub profiling: bool,
    /// The system root.
    pub sysroot: &'a str,
    /// The name of the SDK.
    pub sdk: &'a str,
}

impl<'a, 'm> Unit<'a, 'm> {
    /// A unit with full information and no other options.
    pub fn new(lang: Lang, file: Metadata<'m>, producer: &'a str) -> Self {
        Self {
            lang,
            file,
            producer,
            optimized: false,
            flags: "",
            runtime: 0,
            split_name: "",
            emission: Emission::Full,
            dwo_id: 0,
            split_inlining: true,
            profiling: false,
            sysroot: "",
            sdk: "",
        }
    }
}

/// The options of a subprogram.
#[derive(Clone, Copy, Debug)]
pub struct Subprogram<'a> {
    /// The mangled name.
    pub linkage_name: &'a str,
    /// Whether the function is only visible in its unit.
    pub local: bool,
    /// Whether this is a definition.
    pub definition: bool,
    /// The line where the body starts.
    pub scope_line: u32,
    /// Other properties.
    pub flags: DiFlags,
    /// Whether the code is optimized.
    pub optimized: bool,
}

impl Default for Subprogram<'_> {
    fn default() -> Self {
        Self {
            linkage_name: "",
            local: false,
            definition: true,
            scope_line: 0,
            flags: DiFlags::NONE,
            optimized: false,
        }
    }
}
