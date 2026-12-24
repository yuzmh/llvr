# LLVR

[![CI](https://github.com/yuzmh/llvr/actions/workflows/ci.yml/badge.svg)](https://github.com/yuzmh/llvr/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

LLVM for Rust. LLVR covers the whole C interface of LLVM 23 with methods,
enumerations, iterators and lifetimes. Building IR costs what the same calls
from C cost. It is independent of any language or compiler.

```rust
use llvr::{Builder, Context, Module, Verify};

fn main() -> llvr::Result<()> {
    let ctx = Context::new();
    let module = Module::new(&ctx, "example");
    let mut b = Builder::new(&module);

    let ty = ctx.i32();
    let f = module.add_func("add", ty.func(&[ty, ty], false));

    b.at_end(f.append_block("entry"));
    let sum = b.add(f.param(0)?, f.param(1)?, "sum");
    b.ret(sum);
    module.verify()?;

    for func in module.funcs() {
        for block in func.blocks() {
            for inst in block.insts() {
                println!("{inst}");
            }
        }
    }

    Ok(())
}
```

## Installation

LLVR needs Rust 1.95 and LLVM 23 with its headers and `llvm-config`.

```toml
[dependencies]
llvr = { git = "https://github.com/yuzmh/llvr" }
```

| System  | LLVM 23                                                                 |
|---------|-------------------------------------------------------------------------|
| Arch    | `pacman -S llvm lld`                                                    |
| Debian, Ubuntu | `llvm-23-dev` of [apt.llvm.org](https://apt.llvm.org)            |
| macOS   | `brew install llvm`                                                     |
| Windows | `clang+llvm-23` of the [releases of LLVM](https://github.com/llvm/llvm-project/releases) |

If the first `llvm-config` in `PATH` belongs to another version, set
`LLVM_SYS_231_PREFIX` to the prefix of LLVM 23, such as `/usr`. In this
repository, `.cargo/config.toml` does so.

## Features

Every component is a module of `llvr` behind a feature of the same name. The
root also exports the main types, so `llvr::LLJIT` and `llvr::orc::LLJIT` are
the same.

| Feature     | Contents                                             | Default |
|-------------|------------------------------------------------------|:-------:|
| `ir`        | parsing of textual IR, `llvm!`                       | yes     |
| `bit`       | bitcode                                              | yes     |
| `ana`       | verification, views of control flow                  | yes     |
| `pass`      | pass pipelines                                       | yes     |
| `target`    | targets, data layouts, code generation               | yes     |
| `link`      | linking of modules                                   | yes     |
| `lld`       | linking of programs with the command of LLD          | yes     |
| `obj`       | reading of object files                              | yes     |
| `dbg`       | debug information                                    | yes     |
| `exec`      | MCJIT and the interpreter                            | yes     |
| `orc`       | ORC and LLJIT                                        | yes     |
| `disasm`    | disassembly                                          | yes     |
| `remark`    | optimization remarks                                 | yes     |
| `lto`       | link-time optimization; needs libLTO                 | no      |
| `lld-embed` | LLD as a library; needs a C++ compiler and LLD's headers | no  |
| `full`      | everything                                           | no      |

## Pipelines and native code

```rust,no_run
use llvr::{Context, FileType, Level, Linker, PassOpts, Pipeline, TargetMachine};

fn main() -> llvr::Result<()> {
    let ctx = Context::new();
    let mut module = llvr::parse(&ctx, "define i32 @main() {\n  ret i32 42\n}")?;

    let machine = TargetMachine::host()?;
    module.set_triple(&machine.triple());
    machine.layout().apply(&mut module);

    let pipeline = Pipeline::new().default(Level::O2);
    pipeline.run(&mut module, Some(&machine), &PassOpts::new())?;
    machine.emit_file(&mut module, FileType::Object, "main.o")?;

    // Starts `ld.lld`, `ld64.lld` or `lld-link`, with the C library of the host.
    Linker::host()?.input("main.o").system()?.output("main").run()?;

    Ok(())
}
```

`Pipeline::from("sroa,instcombine")` takes the syntax of `opt -passes`.

`Linker` spells its options as the driver of the target expects. With
`lld-embed`, `run_embedded` calls LLD in the same process.

## JIT

```rust
use llvr::{Context, LLJIT, SafeModule};

fn main() -> llvr::Result<()> {
    let module = SafeModule::new(Context::new(), |ctx| {
        llvr::parse(ctx, "define i32 @twice(i32 %x) {
  %y = shl i32 %x, 1
  ret i32 %y
}")
    })?;

    let jit = LLJIT::new()?;
    jit.main().add_module(module)?;

    let twice = jit.get::<extern "C" fn(i32) -> i32>("twice")?;
    assert_eq!(twice(21), 42);

    Ok(())
}
```

## Intrinsics

`b.intrinsic(name, types, args, "")` declares and calls any intrinsic that the
installed LLVM knows. The types resolve its overloads, and are checked against
a table that `src/core/gen/intrinsics.py` generates from the records of LLVM.

```rust
use llvr::{Builder, Context, Module, intrinsic};

fn main() -> llvr::Result<()> {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let f32 = ctx.f32();
    let f = module.add_func("root", f32.func(&[f32], false));

    let mut b = Builder::new(&module);
    b.at_end(f.append_block("entry"));
    b.ret(b.intrinsic("llvm.sqrt", &[f32], &[f.param(0)?], "")?);

    assert_eq!(intrinsic::is_overloaded("llvm.sqrt"), Some(true));
    assert!(module.func("llvm.sqrt.f32").is_some());

    Ok(())
}
```

A declared intrinsic is not one that every target can compile.

## Ownership and safety

- A `Context` owns types and constants. A `Module` borrows it, and owns
  functions, blocks and instructions.
- `Value`, `Function`, `Instruction` and the other handles are pointers that
  are copied freely and borrow their owner.
- Adding IR takes `&Module`. Whatever may delete IR, such as a pipeline, takes
  `&mut Module` and so ends every borrow. Functions that delete IR through
  a handle, such as `Instruction::erase`, state a contract instead.
- Release builds of LLVM do not check their input. `Builder` checks its
  operands in debug builds only, so that release builds pay nothing for it. Other
  functions always check what would corrupt memory, where that is possible. The
  verifier checks the remaining rules.
- No function is `unsafe`. Those that rely on something they cannot check have a
  section *Contract* in their documentation, and breaking it is undefined behavior.
- A `SafeModule` moves between threads with its context.

## Raw access

`llvr::sys` is `llvm-sys`. Handles convert with `as_raw` and
`from_raw`, owners also with `into_raw`, and `llvr::raw` converts strings.

```rust
use llvr::{Context, Value, sys};

let ctx = Context::new();
let one = ctx.i32().val(1);

// SAFETY: the value is a constant of `ctx`, which owns the result.
let minus = Value::from_raw(unsafe { sys::core::LLVMConstNeg(one.as_raw()) });
assert_eq!(minus.as_i64(), Some(-1));
```

## Workspace

`src/llvr` is the crate to depend on; it only re-exports the others. `src/core`
holds contexts, modules, types, values and builders, and each other directory
holds the component of the same name. `cargo doc --open` shows the documentation.

```sh
cargo test --workspace --all-features
cargo run -p llvr --example native
cargo bench -p llvr-core
```

`cargo test -p llvr --test coverage -- --nocapture` compares LLVR with the
installed headers, and fails on any function that is neither called nor listed
with its equivalent.

## License

LLVR is under the [MIT license](LICENSE). LLVM, which it links, is under the
[Apache License 2.0 with LLVM exceptions](https://llvm.org/LICENSE.txt).
