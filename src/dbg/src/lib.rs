//! Debug information.
//!
//! [`DiBuilder`] creates the descriptions, [`set_subprogram`] and the records of
//! the builder connect them to code, and [`DebugNode`] reads them.
//!
//! ```
//! use llvr_core::{Builder, Context, FlagBehavior, Module};
//! use llvr_dbg::{
//!     Decl, DiBuilder, DiFlags, Lang, Subprogram, Unit, location, set_subprogram, version,
//! };
//!
//! let ctx = Context::new();
//! let mut module = Module::new(&ctx, "m");
//! let number = ctx.i32().val(version().into()).md();
//! module.add_flag(FlagBehavior::Warning, "Debug Info Version", number);
//!
//! let di = DiBuilder::new(&module);
//! let file = di.file("main.c", "/src");
//! di.unit(Unit::new(Lang::C, file, "example"));
//!
//! // `void f(void)`, in line 3.
//! let sig = di.subroutine_type(Some(file), &[], DiFlags::NONE);
//! let decl = Decl { scope: Some(file), name: "f", file: Some(file), line: 3 };
//! let sp = di.subprogram(decl, sig, Subprogram::default());
//! let f = module.add_func("f", ctx.void().func(&[], false));
//! set_subprogram(f, Some(sp));
//!
//! let mut b = Builder::new(&module);
//! b.at_end(f.append_block("entry"));
//! b.set_debug_loc(Some(location(&ctx, 4, 1, sp, None)));
//! let ret = b.ret_void();
//! di.finalize();
//!
//! assert_eq!(ret.source().map(|s| s.line), Some(4));
//! ```

mod attach;
mod builder;
mod decl;
mod fix;
mod kind;
mod node;

pub use attach::{set_subprogram, strip, subprogram, version, version_of};
pub use builder::{DiBuilder, GlobalVar, MacroFile, Place, TypeOpts, location};
pub use decl::{Bits, Decl, Subprogram, Unit};
pub use kind::{Checksum, DiFlags, Emission, Encoding, Lang, MacroKind};
pub use node::DebugNode;
