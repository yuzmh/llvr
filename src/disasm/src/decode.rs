//! Decoding.

use std::ffi::c_void;
use std::fmt;

use llvm_sys::disassembler::*;
use llvr_core::raw::with_cstr;
use llvr_core::{Error, Result};

use crate::Symbolizer;
use crate::symbolize::{State, address, operand};

llvr_core::flags! {
    /// How instructions are printed.
    DisasmOpts {
        /// Marks the parts of an instruction.
        MARKUP = LLVMDisassembler_Option_UseMarkup;
        /// Prints immediate values in hexadecimal.
        HEX = LLVMDisassembler_Option_PrintImmHex;
        /// Uses the other syntax of the target, such as Intel for x86.
        VARIANT = LLVMDisassembler_Option_AsmPrinterVariant;
        /// Adds comments.
        COMMENTS = LLVMDisassembler_Option_SetInstrComments;
        /// Adds the latency.
        LATENCY = LLVMDisassembler_Option_PrintLatency;
        /// Prints in color.
        COLOR = LLVMDisassembler_Option_Color;
    }
}

/// Decodes the instructions of one target.
pub struct Disasm<'s> {
    raw: LLVMDisasmContextRef,
    state: Option<*mut State<'s>>,
}

impl<'s> Disasm<'s> {
    /// Creates a disassembler for a triple, CPU and features, which may be empty.
    ///
    /// # Errors
    ///
    /// Fails if the target is unknown, not initialized, or cannot disassemble.
    pub fn new(triple: &str, cpu: &str, features: &str) -> Result<Self> {
        Self::create(triple, cpu, features, None)
    }

    /// Creates a disassembler that asks for the names of operands.
    ///
    /// # Errors
    ///
    /// Fails as [`Disasm::new`] does.
    pub fn with_symbols(
        triple: &str,
        cpu: &str,
        features: &str,
        symbolizer: impl Symbolizer + 's,
    ) -> Result<Self> {
        let state = Box::into_raw(Box::new(State::new(symbolizer)));

        Self::create(triple, cpu, features, Some(state))
    }

    fn create(
        triple: &str,
        cpu: &str,
        features: &str,
        state: Option<*mut State<'s>>,
    ) -> Result<Self> {
        let data = state.map_or(std::ptr::null_mut(), |s| s.cast::<c_void>());
        let info: LLVMOpInfoCallback = state.and(Some(operand));
        let lookup: LLVMSymbolLookupCallback = state.and(Some(address));

        // The tag type 1 selects `LLVMOpInfo1` for every target.
        //
        // SAFETY: the state outlives the context.
        let raw = with_cstr(triple, |t| {
            with_cstr(cpu, |c| {
                with_cstr(features, |f| unsafe {
                    LLVMCreateDisasmCPUFeatures(t, c, f, data, 1, info, lookup)
                })
            })
        });

        let this = Self { raw, state };

        if raw.is_null() {
            return Err(Error::new(format!("cannot disassemble `{triple}`")));
        }

        Ok(this)
    }

    /// Returns the raw context.
    pub fn as_raw(&self) -> LLVMDisasmContextRef {
        self.raw
    }

    /// Changes how instructions are printed. [`DisasmOpts::VARIANT`] toggles.
    ///
    /// # Errors
    ///
    /// Fails if the target does not support an option.
    pub fn set_opts(&mut self, opts: DisasmOpts) -> Result<()> {
        // A new variant forgets the options before it, so it goes first.
        let variant = opts.0 & DisasmOpts::VARIANT.0;

        for part in [variant, opts.0 & !variant] {
            // SAFETY: the context is valid.
            if part != 0 && unsafe { LLVMSetDisasmOptions(self.raw, part.into()) } == 0 {
                return Err(Error::new("unsupported disassembler options"));
            }
        }

        Ok(())
    }

    /// Decodes the instruction at the start of `code`, whose address is `pc`.
    ///
    /// Returns its size and text, or `None` if it is not valid.
    pub fn inst(&mut self, code: &[u8], pc: u64) -> Option<(usize, String)> {
        let mut buf = vec![0u8; 256];

        loop {
            // SAFETY: LLVM only reads the code, and writes a terminated string
            // that fits the buffer.
            let size = unsafe {
                LLVMDisasmInstruction(
                    self.raw,
                    code.as_ptr().cast_mut(),
                    code.len() as u64,
                    pc,
                    buf.as_mut_ptr().cast(),
                    buf.len(),
                )
            };

            if let Some(state) = self.state {
                // SAFETY: the state is valid, and LLVM is not running.
                unsafe { (*state).finish() };
            }

            if size == 0 {
                return None;
            }

            let len = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());

            // LLVM truncates longer text, so a full buffer needs another try.
            if len + 1 < buf.len() {
                buf.truncate(len);
                return Some((size, String::from_utf8_lossy(&buf).into_owned()));
            }

            buf = vec![0; buf.len() * 2];
        }
    }

    /// Decodes instructions until the end or the first invalid one.
    pub fn insts<'a>(
        &'a mut self,
        code: &'a [u8],
        pc: u64,
    ) -> impl Iterator<Item = (u64, String)> + 'a {
        let mut at = 0;

        std::iter::from_fn(move || {
            let addr = pc + at as u64;
            let (size, text) = self.inst(code.get(at..).filter(|c| !c.is_empty())?, addr)?;
            at += size;

            Some((addr, text))
        })
    }
}

impl Drop for Disasm<'_> {
    fn drop(&mut self) {
        // SAFETY: the context and state are owned, and the context goes first.
        unsafe {
            if !self.raw.is_null() {
                LLVMDisasmDispose(self.raw);
            }

            if let Some(state) = self.state {
                drop(Box::from_raw(state));
            }
        }
    }
}

impl fmt::Debug for Disasm<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Disasm({:p})", self.raw)
    }
}
