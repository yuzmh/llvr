# LLVR

[![CI](https://github.com/yuzmh/llvr/actions/workflows/ci.yml/badge.svg)](https://github.com/yuzmh/llvr/actions/workflows/ci.yml)

LLVM for Rust. LLVR covers the whole C interface of LLVM 23 with methods,
enumerations, iterators and lifetimes, at the cost of the same calls from C.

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

LLVR needs Rust 1.95 and LLVM 23 with its headers.

```toml
[dependencies]
llvr = { git = "https://github.com/yuzmh/llvr" }
```

If the first `llvm-config` in `PATH` belongs to another version, set
`LLVM_SYS_231_PREFIX` to the prefix of LLVM 23, such as `/usr`.

## Features

Every component is a module behind a feature of the same name: `ir`, `bit`, `ana`,
`pass`, `target`, `link`, `lld`, `obj`, `dbg`, `exec`, `orc`, `disasm` and `remark` are
on by default. `lto` needs libLTO, `lld-embed` needs the headers of LLD and a C++
compiler, and `full` has everything.

`cargo doc --open` shows the documentation, with an example for each component.

## License

[MIT](LICENSE)
