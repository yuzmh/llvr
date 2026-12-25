# LLVR conventions

LLVR is LLVM 23 as a native Rust library. It is general-purpose: it knows no
language, compute framework or application, and never depends on Buul. It should
feel like LLVM designed for Rust, not like C bindings.

## Architecture

- `crates/llvr` is the facade: re-exports and crate documentation only. Users
  depend on it alone. Each component is a module behind a feature of the same
  name, and its main types are also exported at the root.
- `crates/core` owns the shared types. Other crates depend on it, never the other
  way round, and never define a handle twice.
- A new part of LLVM-C goes to the crate that fits best. A new crate needs a
  concrete reason, such as a library that not everyone has.
- Bindings come from `llvm-sys` only; `fix.rs` corrects its mistakes. No Inkwell.
  The bridge to LLD, behind `lld-embed`, is the only C++, because LLD has no C
  interface.
- MLIR is the crate `mlir`, behind the feature `mlir` and one for each dialect.
  Without them, nothing needs MLIR. It declares what it calls in its own `sys.rs`,
  which a test compares with the headers. Some functions that register parts of
  dialects are not in the C interface: their C++ names stand there twice, for the
  ABI of Itanium and for that of MSVC.
- Versions and lints are set once, in the root `Cargo.toml`.

## Style

- Everything is in English. Short natural names, standard Rust casing, no `get_`:
  `ctx`, `ty`, `val`, `func`, `inst`, `block`, `meta`, `buf`.
- One responsibility per file, at most 1,000 lines, singular names. No `utils`.
  `lib.rs` holds declarations, re-exports and documentation; a crate of a single
  small file may hold its code there.
- Imports stand at the top of the file, with one `use` for each crate:
  `use crate::{Context, kind::Opcode};`.
- Private by default.

## Safety

- Handles are `Copy`, one pointer wide unless they must carry their context, and
  tied to their owner by lifetime. No allocation, reference count or dynamic
  dispatch around a handle.
- `Builder` costs nothing over LLVM-C in release builds: one pointer, no cache, and
  checks only under `cfg!(debug_assertions)`.
- Other safe functions enforce what release builds of LLVM do not check. Whatever may
  delete IR takes `&mut Module`, or states a contract.
- No public function or trait is `unsafe`. One that relies on what it cannot check
  has a `# Contract` section.
- Every `unsafe` block has a `SAFETY` comment. Every public item is documented.

## Tests

- Tests live in the `tests/` of their crate, benchmarks in `benches/`.
  `crates/llvr/tests/fail` holds programs that must not compile. Documentation is
  rustdoc, with an example for each component.
- Every LLVM-C function is called, or listed in `crates/llvr/tests/coverage/table.rs`
  with its Rust equivalent or the reason why it is not needed.

Before committing:

    cargo +nightly fmt -- --config imports_granularity=Crate
    cargo clippy --workspace --all-targets --all-features
    cargo test --workspace --all-features
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps
