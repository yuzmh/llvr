//! LLVM for Rust.
//!
//! ```
//! use llvr::{Builder, Context, Module, Verify};
//!
//! fn main() -> llvr::Result<()> {
//!     let ctx = Context::new();
//!     let module = Module::new(&ctx, "example");
//!     let mut b = Builder::new(&module);
//!
//!     let ty = ctx.i32();
//!     let f = module.add_func("add", ty.func(&[ty, ty], false));
//!
//!     b.at_end(f.append_block("entry"));
//!     let sum = b.add(f.param(0)?, f.param(1)?, "sum");
//!     b.ret(sum);
//!
//!     module.verify()?;
//!     println!("{module}");
//!
//!     Ok(())
//! }
//! ```
//!
//! The root holds the types that build IR. Every other component is a module
//! behind a Cargo feature with the same name, and the root also exports its main
//! types. What has a general name stays in its module, such as `obj::Symbol`,
//! `orc::Unit`, `remark::Parser` and the functions of `bit`.
//!
//! The default features need only libLLVM. The feature `full` adds `lto`, which
//! needs libLTO, and `lld-embed`, which needs a C++ compiler and the library of
//! LLD.
//!
//! The feature `mlir` adds [`mlir`], which needs the libraries of MLIR, and `mlir-arith`
//! and others add its dialects. `mlir-full` has them all.
//!
//! On Windows, LLVM is linked statically. Its official archive also needs zlib,
//! zstd, libxml2 and `-C target-feature=+crt-static`. The file
//! `.github/actions/llvm/action.yml` in the repository shows how to provide them.
//!
//! # Where to start
//!
//! | To | Use |
//! |----|-----|
//! | build IR | [`Context`], [`Module`], [`Builder`] |
//! | read or write IR | [`parse`](fn@ir::parse), `Display` of [`Module`], [`bit`] |
//! | check IR | [`Verify`] |
//! | optimize | [`Pipeline`] |
//! | generate code | [`TargetMachine`] |
//! | join modules, link programs | [`link`](fn@link::link), [`Linker`] |
//! | run code now | [`LLJIT`], or the older [`Engine`] |
//! | describe the source | [`DiBuilder`] |
//! | inspect files and code | [`Binary`], [`Disasm`], [`remark`] |
//! | start from MLIR | [`mlir::Builder`], [`mlir::Pipeline`], [`mlir::Module::to_llvm`] |
//!
//! # Ownership
//!
//! A [`Context`] owns types and constants, a [`Module`] owns functions and their
//! contents. Handles such as [`Value`] and [`Function`] are the pointers of LLVM,
//! copied freely, and borrow their owner. There is no reference count.
//!
//! Adding IR takes `&Module`, since it never invalidates a handle. What may
//! delete IR takes `&mut Module`, which ends every borrow. The few exceptions, such
//! as [`Instruction::erase`], state a contract:
//!
//! ```compile_fail,E0502
//! # use llvr::{Context, Module, PassOpts, Pipeline};
//! # let ctx = Context::new();
//! # let mut module = Module::new(&ctx, "m");
//! let f = module.add_func("f", ctx.void().func(&[], false));
//! Pipeline::from("globaldce").run(&mut module, None, &PassOpts::new())?;
//! println!("{f}"); // `f` may no longer exist
//! # Ok::<_, llvr::Error>(())
//! ```
//!
//! # Checks and cost
//!
//! Release builds of LLVM do not check their input. LLVR divides the work:
//!
//! - [`Builder`], which is called for every instruction, adds nothing to LLVM in
//!   release builds. It checks its operands in debug builds.
//! - Other functions always check what would corrupt memory, and panic.
//! - What cannot be checked is a contract: see below.
//! - [`Verify`] finds the remaining mistakes, such as a value that is used before
//!   it is defined.
//!
//! # Contracts
//!
//! No function of LLVR is `unsafe`. Some cannot check what they rely on, and say
//! so in a section named *Contract*. Breaking a contract is undefined behavior,
//! which the compiler does not point out. These are:
//!
//! - [`Builder`] in release builds,
//! - `from_raw` and other functions that take raw pointers,
//! - functions that delete or detach IR through a handle,
//! - `get` and `run` of a JIT, which trust the type and the code.
//!
//! # LLVM-C
//!
//! [`sys`] is the version of `llvm-sys` that this library uses. Handles convert
//! with `as_raw` and `from_raw`, and [`raw`] converts strings.

pub use llvm_sys as sys;
pub use llvr_core::{
    Alias, Aliases, Asm, AsmDialect, At, Attr, Block, Blocks, Buffer, Builder, Bundle, Class,
    Comdat, ComdatKind, Context, DbgKind, Denormal, Diagnostic, DllStorage, Error, FastMath, Flag,
    FlagBehavior, FloatPred, Function, Functions, GepFlags, Global, Globals, IFunc, IFuncs,
    Instruction, Instructions, IntPred, Linkage, Message, Metadata, MetadataKind, Module,
    NamedMetadata, NamedMetadataIter, Opcode, Ordering, Params, PtrAuth, Record, Records, Result,
    RmwOp, Severity, Source, SyncScope, TailKind, TempMetadata, ThreadLocal, Type, TypeKind,
    UnnamedAddr, Use, Value, ValueKind, Visibility, blake3, intrinsic, raw, rt,
};

#[cfg(feature = "ana")]
pub use llvr_ana::{self as ana, Verify, view_cfg};
#[cfg(feature = "bit")]
pub use llvr_bit as bit;
#[cfg(feature = "dbg")]
pub use llvr_dbg::{
    self as dbg, Bits, Checksum, DebugNode, Decl, DiBuilder, DiFlags, Emission, Encoding,
    GlobalVar, Lang, MacroFile, MacroKind, Place, Subprogram, TypeOpts,
};
#[cfg(feature = "disasm")]
pub use llvr_disasm::{self as disasm, Disasm, DisasmOpts, Symbolizer};
#[cfg(feature = "exec")]
pub use llvr_exec::{
    self as exec, Engine, EngineOpts, GenericValue, JitListener, MemoryManager, Symbol,
};
#[cfg(feature = "ir")]
pub use llvr_ir::{self as ir, llvm, parse, parse_buffer};
#[cfg(feature = "link")]
pub use llvr_link::{self as link, link};
#[cfg(feature = "lld")]
pub use llvr_lld::{self as lld, Flavor, Linker};
#[cfg(feature = "lto")]
pub use llvr_lto::{self as lto, CodeGen, LtoInput, LtoModule, ThinCodeGen, ThinObjects};
#[cfg(feature = "mlir")]
pub use llvr_mlir as mlir;
#[cfg(feature = "obj")]
pub use llvr_obj::{self as obj, Binary, BinaryKind, Reloc, Relocs, Section, Sections, Symbols};
#[cfg(feature = "orc")]
pub use llvr_orc::{
    self as orc, DependenceGroup, Dump, Dylib, Generator, LLJIT, LLJITBuilder, Layer, Lazy, Locked,
    LookupKind, MachineBuilder, Materializer, Responsibility, SafeModule, Session, SymbolFlags,
    Tracker,
};
#[cfg(feature = "pass")]
pub use llvr_pass::{self as pass, Level, PassOpts, Pipeline};
#[cfg(feature = "remark")]
pub use llvr_remark::{self as remark, Remark};
#[cfg(feature = "target")]
pub use llvr_target::{
    self as target, ByteOrder, CodeGenLevel, CodeModel, FileType, GlobalIselAbort, Layout,
    MachineOpts, RelocModel, Target, TargetMachine,
};

/// Compiles the examples of the README.
#[cfg(all(doctest, feature = "default"))]
#[doc = include_str!("../../../README.md")]
struct Readme;
