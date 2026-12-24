//! Properties of libLTO and of files.

use llvm_sys::lto::*;
use llvr_core::raw::{ctext, with_cstr};

use crate::lock::{locked, with_strs};

llvr_core::mirror! {
    /// Whether generated code can be loaded at any address.
    PicModel = lto_codegen_model {
        Static = LTO_CODEGEN_PIC_MODEL_STATIC,
        Dynamic = LTO_CODEGEN_PIC_MODEL_DYNAMIC,
        DynamicNoPic = LTO_CODEGEN_PIC_MODEL_DYNAMIC_NO_PIC,
        Default = LTO_CODEGEN_PIC_MODEL_DEFAULT,
    }
}

/// Returns the version of libLTO as text.
pub fn version() -> &'static str {
    // SAFETY: the string is constant.
    unsafe { ctext(lto_get_version()) }
}

/// Returns the version of the libLTO interface.
pub fn api_version() -> u32 {
    // SAFETY: always valid.
    unsafe { lto_api_version() }
}

/// Lists runtime functions that code generation may call, although no bitcode
/// mentions them. The list of LLVM 23 is empty.
pub fn runtime_symbols() -> impl Iterator<Item = &'static str> {
    let mut len = 0;

    // SAFETY: LLVM returns a constant array of constant strings.
    let list = locked(|| unsafe {
        let raw = lto_runtime_lib_symbols_list(&mut len);

        if raw.is_null() {
            return &[][..];
        }

        std::slice::from_raw_parts(raw, len)
    });

    // SAFETY: as above.
    list.iter().map(|p| unsafe { ctext(*p) })
}

/// Reports whether the bytes are bitcode, optionally only for triples with a
/// prefix.
pub fn is_bitcode(bytes: &[u8], prefix: Option<&str>) -> bool {
    let (ptr, len) = (bytes.as_ptr().cast(), bytes.len());

    // SAFETY: LLVM only reads the bytes during the call.
    locked(|| unsafe {
        match prefix {
            Some(prefix) => with_cstr(prefix, |p| {
                lto_module_is_object_file_in_memory_for_target(ptr, len, p)
            }),
            None => lto_module_is_object_file_in_memory(ptr, len),
        }
    }) != 0
}

/// Reports whether a file is bitcode, optionally only for triples with a prefix.
pub fn is_bitcode_file(path: &str, prefix: Option<&str>) -> bool {
    // SAFETY: the strings are valid.
    locked(|| {
        with_cstr(path, |path| unsafe {
            match prefix {
                Some(prefix) => {
                    with_cstr(prefix, |p| lto_module_is_object_file_for_target(path, p))
                }
                None => lto_module_is_object_file(path),
            }
        })
    }) != 0
}

/// Reports whether bitcode has Objective-C classes or categories.
pub fn has_objc_category(bytes: &[u8]) -> bool {
    // SAFETY: LLVM only reads the bytes during the call.
    locked(|| unsafe { lto_module_has_objc_category(bytes.as_ptr().cast(), bytes.len()) }) != 0
}

/// Sets LLVM command line options for every code generator.
///
/// # Safety
///
/// Options are global and unsynchronized: no other thread may use LLVM during
/// the call, which may only happen once, and not together with
/// [`CodeGen::set_options`](crate::CodeGen::set_options). An invalid option terminates the process.
pub unsafe fn set_options(options: &[&str]) {
    // SAFETY: guaranteed by the caller. LLVM only reads the array.
    locked(|| {
        with_strs(options, |p, n| unsafe {
            lto_set_debug_options(p.cast_mut(), n)
        })
    })
}
