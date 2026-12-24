//! Reading.

use llvm_sys::bit_reader::{LLVMGetBitcodeModuleInContext2, LLVMParseBitcodeInContext2};
use llvr_core::{Buffer, Context, Error, Module, Result};

/// Reads bitcode.
///
/// The reason of a failure goes to the diagnostic handler of the context.
/// Without a handler LLVM terminates the process, so untrusted input needs
/// [`Context::on_diagnostic`].
///
/// # Errors
///
/// Fails if the bitcode is invalid.
pub fn read<'c>(ctx: &'c Context, buf: &Buffer) -> Result<Module<'c>> {
    let mut raw = std::ptr::null_mut();

    // SAFETY: the buffer is valid and is not consumed.
    unsafe {
        if LLVMParseBitcodeInContext2(ctx.as_raw(), buf.as_raw(), &mut raw) != 0 {
            return Err(Error::new("invalid bitcode"));
        }

        Ok(Module::from_raw(raw))
    }
}

/// Reads bitcode, materializing function bodies when they are needed.
///
/// See [`read`] about failures.
///
/// # Errors
///
/// Fails if the bitcode header is invalid.
pub fn read_lazy(ctx: &Context, buf: Buffer) -> Result<Module<'_>> {
    let mut raw = std::ptr::null_mut();
    let buf = buf.into_raw();

    // SAFETY: the module takes ownership of the buffer on success only.
    unsafe {
        if LLVMGetBitcodeModuleInContext2(ctx.as_raw(), buf, &mut raw) != 0 {
            drop(Buffer::from_raw(buf));

            return Err(Error::new("invalid bitcode"));
        }

        Ok(Module::from_raw(raw))
    }
}
