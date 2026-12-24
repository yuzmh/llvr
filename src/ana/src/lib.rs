//! Verification and analysis of IR.

use llvm_sys::analysis::*;
use llvr_core::{Error, Function, Message, Module, Result};

/// Checks that IR follows the rules of LLVM.
pub trait Verify {
    /// Checks the IR.
    ///
    /// # Errors
    ///
    /// Fails if it is invalid. The error of a module lists every violation, the
    /// one of a function only names it.
    fn verify(&self) -> Result<()>;
}

impl Verify for Module<'_> {
    fn verify(&self) -> Result<()> {
        let mut msg = std::ptr::null_mut();
        let action = LLVMVerifierFailureAction::LLVMReturnStatusAction;

        // SAFETY: the module is valid; the message is always owned.
        let (broken, msg) = unsafe {
            let broken = LLVMVerifyModule(self.as_raw(), action, &mut msg) != 0;

            (broken, Message::from_raw(msg))
        };

        if broken {
            return Err(Error::new(&*msg));
        }

        Ok(())
    }
}

impl Verify for Function<'_> {
    fn verify(&self) -> Result<()> {
        let action = LLVMVerifierFailureAction::LLVMReturnStatusAction;

        // SAFETY: the function is valid.
        if unsafe { LLVMVerifyFunction(self.as_raw(), action) } != 0 {
            return Err(Error::new(format!("function `{}` is invalid", self.name())));
        }

        Ok(())
    }
}

/// Shows the control flow graph of a function in an external viewer.
///
/// `only_names` leaves out the instructions. Builds of LLVM without assertions
/// only print a note.
pub fn view_cfg(func: Function<'_>, only_names: bool) {
    // SAFETY: the function is valid.
    unsafe {
        if only_names {
            LLVMViewFunctionCFGOnly(func.as_raw());
        } else {
            LLVMViewFunctionCFG(func.as_raw());
        }
    }
}
