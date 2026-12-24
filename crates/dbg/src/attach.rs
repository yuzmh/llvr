//! Debug information of modules and functions.

use llvm_sys::debuginfo::*;
use llvr_core::{Function, Metadata, MetadataKind, Module};

/// Returns the version of debug information that this LLVM writes.
pub fn version() -> u32 {
    // SAFETY: always valid.
    unsafe { LLVMDebugMetadataVersion() }
}

/// Returns the version of the debug information of a module, or zero without
/// any.
pub fn version_of(module: &Module<'_>) -> u32 {
    // SAFETY: the module is valid.
    unsafe { LLVMGetModuleDebugMetadataVersion(module.as_raw()) }
}

/// Removes all debug information, and reports whether there was any.
pub fn strip(module: &mut Module<'_>) -> bool {
    // SAFETY: the module is valid, and no handle to its contents exists.
    unsafe { LLVMStripModuleDebugInfo(module.as_raw()) != 0 }
}

/// Returns the subprogram that describes a function.
pub fn subprogram(func: Function<'_>) -> Option<Metadata<'_>> {
    // SAFETY: the result is null or belongs to the context of the function.
    unsafe {
        let raw = LLVMGetSubprogram(func.as_raw());

        (!raw.is_null()).then(|| Metadata::from_raw(raw, func.raw_ctx()))
    }
}

/// Sets or removes the subprogram that describes a function.
#[track_caller]
pub fn set_subprogram<'m>(func: Function<'m>, sp: Option<Metadata<'m>>) {
    let raw = sp.map_or(std::ptr::null_mut(), |md| {
        md.expect_ctx(func.raw_ctx());
        assert!(
            md.kind() == MetadataKind::Subprogram,
            "expected a subprogram"
        );

        md.as_raw()
    });

    // SAFETY: the node is null or a subprogram of this context.
    unsafe { LLVMSetSubprogram(func.as_raw(), raw) }
}
