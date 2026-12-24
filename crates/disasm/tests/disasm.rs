//! Disassembly.

use llvr_disasm::{Disasm, DisasmOpts, Operand, OperandAt, Reference, Symbolizer, Term};
use llvr_target::Target;

const TRIPLE: &str = "x86_64-unknown-linux-gnu";

#[test]
fn disassembles() {
    Target::init_all();
    // mov eax, 16; ret; then an invalid instruction.
    let code = [0xb8, 16, 0, 0, 0, 0xc3, 0x06];
    let mut d = Disasm::new(TRIPLE, "", "").unwrap();
    let list: Vec<_> = d.insts(&code, 0x100).collect();
    assert_eq!(list.len(), 2);
    assert_eq!(list[1], (0x105, "\tretq".to_owned()));

    d.set_opts(DisasmOpts::VARIANT | DisasmOpts::HEX).unwrap();
    assert_eq!(d.inst(&code, 0), Some((5, "\tmov\teax, 0x10".to_owned())));
    assert_eq!(d.inst(&[0x06], 0), None);
    assert!(Disasm::new("no-such-target", "", "").is_err());
}

struct Names<'a>(&'a mut u32);

impl Symbolizer for Names<'_> {
    fn operand(&mut self, at: OperandAt) -> Option<Operand> {
        *self.0 += 1;

        (at.value == 16).then(|| Operand {
            add: Some(Term::Name("sixteen".into())),
            offset: 4,
            ..Default::default()
        })
    }

    fn address(&mut self, addr: u64, _: u64, _: u64) -> Option<Reference> {
        assert_ne!(addr, 0xbad, "told to panic");
        None
    }
}

#[test]
fn symbolizes() {
    Target::init_all();
    let mut calls = 0;
    let mut d = Disasm::with_symbols(TRIPLE, "", "", Names(&mut calls)).unwrap();
    let (_, text) = d.inst(&[0xb8, 16, 0, 0, 0], 0).unwrap();
    assert!(text.contains("sixteen+4"), "{text}");
    drop(d);
    assert!(calls > 0);
}

#[test]
#[should_panic(expected = "told to panic")]
fn panics_cross_the_disassembler() {
    Target::init_all();
    let mut calls = 0;
    let mut d = Disasm::with_symbols(TRIPLE, "", "", Names(&mut calls)).unwrap();
    d.inst(&[0xb8, 0xad, 0x0b, 0, 0], 0);
}
