# Ollvm conventions

Ollvm is LLVM-C (LLVM 23) as a native Rust library. It never depends on Buul.

- Bindings come from `llvm-sys` only. No C++ shims, no Inkwell, no MLIR.
- Everything is in English. Short natural names, standard Rust casing.
- One responsibility per file, at most 1,000 lines. `lib.rs` holds only
  declarations, re-exports and crate documentation.
- Handles are `Copy`, one pointer wide, and tied to their owner by lifetime.
  No allocation, reference count or dynamic dispatch around a handle.
- Safe functions enforce what release builds of LLVM do not check. Whatever may
  delete IR takes `&mut Module`, or is `unsafe` with a `# Safety` section.
- Every `unsafe` block has a `SAFETY` comment. Every public item is documented.
- Tests live in `tests/`, benchmarks in `benches/`, Typst documents in `doc/`.
- Every LLVM-C function is covered, or listed with its Rust equivalent. The
  coverage test compares names and signatures with the installed headers.

Before committing:

    cargo fmt --check
    cargo clippy --all-targets --all-features
    cargo test --all-features
