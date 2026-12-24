//! Parsing of textual IR.
//!
//! ```
//! use llvr_core::Context;
//!
//! let ctx = Context::new();
//! let module = llvr_ir::parse(&ctx, "define void @f() {\n  ret void\n}")?;
//! assert!(module.func("f").is_some());
//!
//! let err = llvr_ir::parse(&ctx, "define nonsense").unwrap_err();
//! println!("{err}"); // with the line and column
//! # Ok::<_, llvr_core::Error>(())
//! ```

use llvm_sys::ir_reader::LLVMParseIRInContext2;
pub use llvr_core::Buffer;
use llvr_core::{Context, Module, Result, raw::fail};

/// Parses textual IR into a [`Module`].
///
/// It takes a context and a string, and names the module after the place of the
/// call, which errors therefore mention. Nothing is checked at compile time.
///
/// ```
/// let ctx = llvr_core::Context::new();
/// let module = llvr_ir::llvm!(
///     &ctx,
///     r#"
///     define i32 @add(i32 %x, i32 %y) {
///       %z = add i32 %x, %y
///       ret i32 %z
///     }
///     "#
/// )?;
///
/// assert!(module.func("add").is_some());
/// # Ok::<_, llvr_core::Error>(())
/// ```
///
/// # Errors
///
/// Fails with LLVM's diagnostic if the text is invalid.
#[macro_export]
macro_rules! llvm {
    ($ctx:expr, $text:expr $(,)?) => {
        $crate::parse_buffer(
            $ctx,
            &$crate::Buffer::new($text, concat!(file!(), ":", line!())),
        )
    };
}

/// Parses textual IR.
///
/// # Errors
///
/// Fails with LLVM's diagnostic if the text is invalid.
pub fn parse<'c>(ctx: &'c Context, text: &str) -> Result<Module<'c>> {
    parse_buffer(ctx, &Buffer::new(text, "<string>"))
}

/// Parses a buffer of textual IR or bitcode, and mentions its name in errors.
///
/// # Errors
///
/// Fails with LLVM's diagnostic if the input is invalid.
pub fn parse_buffer<'c>(ctx: &'c Context, buf: &Buffer) -> Result<Module<'c>> {
    let (mut raw, mut msg) = (std::ptr::null_mut(), std::ptr::null_mut());

    // SAFETY: the buffer is NUL-terminated and is not consumed.
    unsafe {
        if LLVMParseIRInContext2(ctx.as_raw(), buf.as_raw(), &mut raw, &mut msg) != 0 {
            return Err(fail(msg));
        }

        Ok(Module::from_raw(raw))
    }
}
