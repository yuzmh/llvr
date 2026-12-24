//! Optimization remarks: what passes did, or why they did not.
//!
//! ```
//! use llvr_remark::{Kind, Parser};
//!
//! let yaml = "--- !Missed\nPass: inline\nName: TooCostly\nFunction: f\n...\n";
//! let parser = Parser::yaml(yaml.as_bytes());
//!
//! for remark in parser.remarks() {
//!     let remark = remark?;
//!     assert_eq!((remark.kind(), remark.pass()), (Kind::Missed, "inline"));
//! }
//! # Ok::<_, llvr_core::Error>(())
//! ```

mod parser;
mod remark;

pub use parser::{Parser, version};
pub use remark::{Arg, Kind, Loc, Remark};
