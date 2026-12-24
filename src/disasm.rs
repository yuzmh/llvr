//! Disassembly.

use std::ffi::{CString, c_char, c_int, c_void};
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

use llvm_sys::disassembler::*;

use crate::err::{Error, Result, with_cstr};

flags! {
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

/// One symbol of a relocatable expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Term {
    /// A named symbol.
    Name(String),
    /// The value of a symbol without a name.
    Value(u64),
}

/// An operand as the expression `add - sub + offset`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Operand {
    /// The added symbol.
    pub add: Option<Term>,
    /// The subtracted symbol.
    pub sub: Option<Term>,
    /// The constant offset.
    pub offset: u64,
    /// A `LLVMDisassembler_VariantKind` constant of llvm-sys, or zero.
    pub variant: u64,
}

/// The part of an instruction that an operand occupies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OperandAt {
    /// The address of the instruction.
    pub pc: u64,
    /// The offset of the operand in the instruction.
    pub offset: u64,
    /// The size of the operand in bytes.
    pub size: u64,
    /// The size of the instruction in bytes.
    pub inst_size: u64,
    /// The value encoded in the instruction.
    pub value: u64,
}

/// What an address refers to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reference {
    /// The name to print instead of the address.
    pub symbol: Option<String>,
    /// A `LLVMDisassembler_ReferenceType_Out` constant of llvm-sys, or zero.
    pub kind: u64,
    /// The name that a comment shows for this kind.
    pub name: Option<String>,
}

/// Names the operands and addresses of instructions.
pub trait Symbolizer {
    /// Describes an operand, or returns `None` to print its value.
    fn operand(&mut self, _at: OperandAt) -> Option<Operand> {
        None
    }

    /// Looks up an address used by the instruction at `pc`.
    ///
    /// `kind` is a `LLVMDisassembler_ReferenceType_In` constant of llvm-sys.
    fn address(&mut self, _addr: u64, _kind: u64, _pc: u64) -> Option<Reference> {
        None
    }
}

/// State for the callbacks, which LLVM refers to by address.
struct State<'s> {
    symbolizer: Box<dyn Symbolizer + 's>,
    /// Names that LLVM may read until the current instruction is printed.
    names: Vec<CString>,
    /// A panic to resume after LLVM returns.
    panic: Option<Box<dyn std::any::Any + Send>>,
}

impl State<'_> {
    fn name(&mut self, text: &str) -> *const c_char {
        let text = CString::new(text.replace('\0', "")).unwrap_or_default();
        self.names.push(text);

        self.names[self.names.len() - 1].as_ptr()
    }

    /// Calls the symbolizer unless it has panicked.
    fn call<R>(&mut self, f: impl FnOnce(&mut dyn Symbolizer) -> Option<R>) -> Option<R> {
        if self.panic.is_some() {
            return None;
        }

        match catch_unwind(AssertUnwindSafe(|| f(&mut *self.symbolizer))) {
            Ok(out) => out,
            Err(panic) => {
                self.panic = Some(panic);
                None
            }
        }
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
        let state = Box::into_raw(Box::new(State {
            symbolizer: Box::new(symbolizer),
            names: Vec::new(),
            panic: None,
        }));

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
                let state = unsafe { &mut *state };
                state.names.clear();

                if let Some(panic) = state.panic.take() {
                    std::panic::resume_unwind(panic);
                }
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

extern "C" fn operand(
    data: *mut c_void,
    pc: u64,
    offset: u64,
    size: u64,
    inst_size: u64,
    tag: c_int,
    out: *mut c_void,
) -> c_int {
    if tag != 1 {
        return 0;
    }

    // SAFETY: LLVM passes the state and a valid structure for this tag, and only
    // calls while `Disasm::inst` borrows both.
    let (state, info) = unsafe {
        (
            &mut *data.cast::<State<'_>>(),
            &mut *out.cast::<Struct_LLVMOpInfo1>(),
        )
    };

    let at = OperandAt {
        pc,
        offset,
        size,
        inst_size,
        value: info.Value,
    };
    let Some(found) = state.call(|s| s.operand(at)) else {
        return 0;
    };

    let mut term = |term: Option<Term>| match term {
        None => (0, std::ptr::null(), 0),
        Some(Term::Name(name)) => (1, state.name(&name), 0),
        Some(Term::Value(v)) => (1, std::ptr::null(), v),
    };
    let symbol = |(present, name, value)| LLVMOpInfoSymbol1 {
        Present: present,
        Name: name,
        Value: value,
    };

    info.AddSymbol = symbol(term(found.add));
    info.SubtractSymbol = symbol(term(found.sub));
    info.Value = found.offset;
    info.VariantKind = found.variant;

    1
}

extern "C" fn address(
    data: *mut c_void,
    addr: u64,
    kind: *mut u64,
    pc: u64,
    name: *mut *const c_char,
) -> *const c_char {
    // SAFETY: as for `operand`; both out-parameters are valid.
    let (state, kind, name) = unsafe { (&mut *data.cast::<State<'_>>(), &mut *kind, &mut *name) };

    let input = *kind;
    let found = state
        .call(|s| s.address(addr, input, pc))
        .unwrap_or_default();

    *name = found
        .name
        .as_deref()
        .map_or(std::ptr::null(), |n| state.name(n));

    // LLVM reads the name for every kind but this one.
    *kind = if name.is_null() { 0 } else { found.kind };

    found
        .symbol
        .as_deref()
        .map_or(std::ptr::null(), |n| state.name(n))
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
