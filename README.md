# LLVR

[![CI](https://github.com/yuzmh/llvr/actions/workflows/ci.yml/badge.svg)](https://github.com/yuzmh/llvr/actions/workflows/ci.yml)

LLVR is an idiomatic Rust interface to LLVM 23: IR, passes, code generation, ORC JIT,
LLD, LTO and MLIR.

```rust
use llvr::{Builder, Context, LLJIT, Module, SafeModule, Verify};

fn main() -> llvr::Result<()> {
    let module = SafeModule::new(Context::new(), |ctx| {
        let module = Module::new(ctx, "example");
        let ty = ctx.i32();

        {
            let f = module.add_func("add", ty.func(&[ty, ty], false));
            let mut b = Builder::new(&module);
            b.at_end(f.append_block("entry"));
            b.ret(b.add(f.param(0)?, f.param(1)?, "sum"));
        }

        module.verify()?;

        Ok(module)
    })?;

    let jit = LLJIT::new()?;
    jit.main().add_module(module)?;

    let add = jit.get::<extern "C" fn(i32, i32) -> i32>("add")?;
    assert_eq!(add(40, 2), 42);

    Ok(())
}
```

## Installation

LLVR requires Rust 1.95 and LLVM 23 with its headers:
`cargo add --git https://github.com/yuzmh/llvr llvr`

If the first `llvm-config` in `PATH` belongs to another version, set
`LLVM_SYS_231_PREFIX` to the prefix of LLVM 23, such as `/usr`.

The feature `mlir` also requires the development files of MLIR 23, such as `libmlir-23-dev`
of [apt.llvm.org](https://apt.llvm.org). They are searched where LLVM is, or in
`MLIR_SYS_230_PREFIX`. `LLVR_MLIR_LINK` chooses between `shared` and `static`.

## Modules

The crate root exports the types that build IR, such as `Context`, `Module`, `Builder`,
`Type`, `Value` and `Function`. Each module has a Cargo feature of the same name.

| Module   | Purpose                           | Main items                            |
| -------- | --------------------------------- | ------------------------------------- |
| `ir`     | Parse textual IR                  | `parse`, `parse_buffer`, `llvm!`      |
| `bit`    | Read and write bitcode            | `read`, `read_lazy`, `write`          |
| `ana`    | Verify IR                         | `Verify`                              |
| `pass`   | Optimize                          | `Pipeline`, `PassOpts`, `Level`       |
| `target` | Generate code                     | `TargetMachine`, `Target`, `Layout`   |
| `link`   | Link modules                      | `link`                                |
| `lld`    | Link programs with LLD            | `Linker`, `Flavor`                    |
| `obj`    | Read object files                 | `Binary`, `Section`, `Symbol`         |
| `dbg`    | Emit debug information            | `DiBuilder`, `Subprogram`             |
| `orc`    | Compile just in time              | `LLJIT`, `SafeModule`, `Generator`    |
| `exec`   | Run with MCJIT or the interpreter | `Engine`, `GenericValue`              |
| `disasm` | Disassemble                       | `Disasm`, `Symbolizer`                |
| `remark` | Read optimization remarks         | `Parser`, `Remark`                    |
| `lto`    | Optimize across modules           | `LtoModule`, `CodeGen`, `ThinCodeGen` |
| `mlir`   | Build and lower MLIR              | `Module`, `Builder`, `Pipeline`       |

All features are on by default except `lto`, which requires libLTO, and `lld-embed`,
which runs LLD inside the process and requires its libraries, its headers and a C++
compiler. `full` enables everything but MLIR, where each dialect is a feature, such as
`mlir-linalg`, and `mlir-full` enables them all. `cargo doc --open` shows the
documentation, with an example for each module.

## License

[MIT](LICENSE)
