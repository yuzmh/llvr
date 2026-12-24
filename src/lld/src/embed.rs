//! LLD as a library.

use std::{
    ffi::{CString, c_char, c_int},
    ptr, slice,
    sync::{Mutex, PoisonError},
};

use llvr_core::{Error, Result};

use crate::Linker;

unsafe extern "C" {
    fn llvr_lld_run(
        args: *const *const c_char,
        count: usize,
        out: *mut *mut c_char,
        len: *mut usize,
        again: *mut bool,
    ) -> c_int;

    fn llvr_lld_free(text: *mut c_char);
}

/// Tells whether LLD still works. Its state is global, so calls take turns.
static USABLE: Mutex<bool> = Mutex::new(true);

impl Linker {
    /// Runs LLD in this process, and returns what it prints, such as warnings.
    ///
    /// # Errors
    ///
    /// Fails with the messages of LLD, if an argument contains a NUL, or if an
    /// earlier call crashed in a way that LLD cannot recover from.
    ///
    /// # Safety
    ///
    /// No other thread may use LLVM meanwhile, because LLD resets the global
    /// options of LLVM. Arguments that load plugins run their code.
    pub unsafe fn run_embedded(&self) -> Result<String> {
        let args = [self.flavor.command()]
            .into_iter()
            .chain(self.as_args())
            .map(CString::new)
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| Error::new("an argument contains a NUL"))?;
        let args: Vec<_> = args.iter().map(|arg| arg.as_ptr()).collect();
        let (mut out, mut len) = (ptr::null_mut(), 0);

        let mut usable = USABLE.lock().unwrap_or_else(PoisonError::into_inner);

        if !*usable {
            return Err(Error::new("LLD cannot run again after a crash"));
        }

        // SAFETY: the arguments live until the end of the call, and the caller
        // keeps other threads away. The bridge returns `len` bytes or null.
        let (code, text) = unsafe {
            let code = llvr_lld_run(args.as_ptr(), args.len(), &mut out, &mut len, &mut *usable);
            let text = if out.is_null() {
                String::new()
            } else {
                String::from_utf8_lossy(slice::from_raw_parts(out.cast(), len)).into_owned()
            };
            llvr_lld_free(out);

            (code, text)
        };

        match code {
            0 => Ok(text),
            _ if text.is_empty() => Err(Error::new(format!("LLD failed with code {code}"))),
            _ => Err(Error::new(text)),
        }
    }
}
