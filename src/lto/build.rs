//! Links libLTO, which is not a part of libLLVM.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-link-lib=dylib=LTO");
}
