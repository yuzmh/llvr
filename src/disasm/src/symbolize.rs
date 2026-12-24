//! Names for the operands and addresses of instructions.

use std::{
    ffi::{CString, c_char, c_int, c_void},
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
};

use llvm_sys::disassembler::*;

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
pub struct State<'s> {
    symbolizer: Box<dyn Symbolizer + 's>,
    /// Names that LLVM may read until the current instruction is printed.
    names: Vec<CString>,
    /// A panic to resume after LLVM returns.
    panic: Option<Box<dyn std::any::Any + Send>>,
}

impl<'s> State<'s> {
    pub fn new(symbolizer: impl Symbolizer + 's) -> Self {
        Self {
            symbolizer: Box::new(symbolizer),
            names: Vec::new(),
            panic: None,
        }
    }

    /// Forgets the names of an instruction, and resumes a panic.
    pub fn finish(&mut self) {
        self.names.clear();

        if let Some(panic) = self.panic.take() {
            resume_unwind(panic);
        }
    }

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

/// Calls the symbolizer for LLVM.
pub extern "C" fn operand(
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

/// Calls the symbolizer for LLVM.
pub extern "C" fn address(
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
