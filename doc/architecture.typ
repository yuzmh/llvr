#set document(title: "The architecture of LLVR")
#set page(margin: 2.5cm, numbering: "1")
#set par(justify: true)
#set heading(numbering: "1.1")
#show link: underline

#align(center, text(20pt, weight: "bold")[The architecture of LLVR])

= Goal

LLVR is a Rust interface to LLVM 23. It binds LLVM-C through `llvm-sys` and adds
types, ownership and checks, but no representation of its own: a handle is the
pointer that LLVM returned.

= Crates

#table(
  columns: 3,
  table.header[*Crate*][*Contents*][*Depends on*],
  [`llvr`], [facade, re-exports only], [every crate],
  [`llvr-core`], [contexts, modules, types, values, builders, attributes, metadata, intrinsics, errors], [--],
  [`llvr-ir`], [parsing of textual IR], [core],
  [`llvr-bit`], [bitcode], [core],
  [`llvr-ana`], [verification], [core],
  [`llvr-pass`], [pass pipelines], [core, target],
  [`llvr-target`], [targets, data layouts, code generation], [core],
  [`llvr-link`], [linking of modules], [core],
  [`llvr-lld`], [linking of programs with LLD], [core],
  [`llvr-obj`], [object files], [core],
  [`llvr-dbg`], [debug information], [core],
  [`llvr-exec`], [MCJIT and the interpreter], [core, target],
  [`llvr-orc`], [ORC and LLJIT], [core, bit, exec, pass, target],
  [`llvr-lto`], [link-time optimization], [core, bit, target],
  [`llvr-disasm`], [disassembly], [core],
  [`llvr-remark`], [optimization remarks], [core],
)

Rust allows methods only in the crate that defines a type. Components therefore
offer functions such as `link(&mut a, b)`, or methods on their own types such as
`pipeline.run(&mut module, ..)`. The only extension traits are `Verify` and
`DebugNode`.

= Ownership

A `Context` owns types and constants. `Module<'c>` borrows its context, and
handles such as `Instruction<'m>` borrow their module. Adding IR takes `&Module`,
because it never invalidates a handle. Whatever may delete IR takes
`&mut Module`, so that the borrow checker rejects handles that would dangle, or
is `unsafe`.

LLVM mutates what a shared reference reaches, so iteration must not assume that
the list stays the same. Iterators read the next element before they return the
current one, and stop at either end. `Value::uses` returns a snapshot, because
adding an edge to a phi moves its operands.

Numbers that mean something only in one context, such as those of
synchronization scopes and attributes, travel with that context.

= Checks

Release builds of LLVM contain no assertions, and `libLLVM` is one. Safe
functions check each condition whose violation corrupts memory. For operands of
a builder, this means that the value belongs to the current function or module,
and has the right type. Both facts are kept in a cache of 256 entries that is
cleared when IR may have been deleted.

What only makes the IR invalid, such as a use that its definition does not
dominate, is left to the verifier.

= Coverage of LLVM-C

The test `src/llvr/tests/coverage.rs` reads the installed headers, `llvm-sys` and
the sources of LLVR. It fails if a function is neither called nor listed with a
reason, if a listed one is called, or if `llvm-sys` declares another signature
that `fix.rs` does not correct. For LLVM 23.1.7:

#table(
  columns: 2,
  align: (left, right),
  [functions that the headers declare], [1196],
  [called by LLVR], [1061],
  [not called, since LLVR has an equivalent], [56],
  [not called, since they are deprecated], [70],
  [not called, since they have no effect], [9],
)

This is the coverage of LLVM-C, and not of the C++ interface of LLVM, which is
far larger.

= Intrinsics

LLVM-C reports the name of an intrinsic and whether it is overloaded, but not
which types it accepts, and wrong types crash it. `src/core/gen/intrinsics.py`
derives the kinds of the overloaded types from the TableGen records. LLVR looks
up names in the library itself, and uses the table to check types.

= LLD

LLD has no C interface. `lld` starts its command and needs nothing at build
time. `lld-embed` compiles `src/lld/src/bridge.cpp`, the only C++ in the
project, which passes the arguments to `lld::lldMain`. The call is `unsafe`,
because LLD resets options that all of LLVM shares.

= Performance

`cargo bench -p llvr-core` measures the time to build one instruction, against the
same calls of `llvm-sys` without any check. The medians below are from one
machine and the middle of three runs, before and after the project became a
workspace of crates.

#table(
  columns: 4,
  align: (left, right, right, right),
  table.header[*Nanoseconds*][*llvm-sys*][*before*][*after*],
  [arithmetic, unnamed], [28.8], [34.8], [34.1],
  [arithmetic, named], [115.5], [124.7], [124.7],
  [memory, unnamed], [26.2], [35.8], [34.6],
  [memory, named], [105.3], [118.2], [119.3],
  [calls, unnamed], [29.8], [55.0], [52.0],
)
