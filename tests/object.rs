//! Objects, disassembly, remarks and hashes.

use ollvm::disasm::{DisasmOpts, Operand, OperandAt, Reference, Symbolizer, Term};
use ollvm::object::BinaryKind;
use ollvm::remark::{RemarkKind, RemarkParser};
use ollvm::{
    Binary, Buffer, Builder, Context, Disasm, FileType, Machine, MachineOpts, Module, Target,
    blake3,
};

const TRIPLE: &str = "x86_64-unknown-linux-gnu";

fn object() -> Buffer {
    Target::init_all();
    let ctx = Context::new();
    let mut module = Module::new(&ctx, "m");
    {
        let i32 = ctx.i32();
        let callee = module.add_func("callee", i32.func(&[i32], false));
        let f = module.add_func("caller", i32.func(&[i32], false));
        let data = module.add_global("data", i32, 0);
        data.set_init(Some(i32.val(0x0102_0304)));
        module
            .add_global("zeros", i32.array(1000), 0)
            .set_init(Some(i32.array(1000).null()));

        let mut b = Builder::new(&module);
        b.position_at_end(f.append_block(""));
        let x = b.call(callee, &[f.param(0).unwrap()], "");
        let y = b.add(x, i32.val(1), "");
        b.ret(y);
    }

    let machine = Machine::new(TRIPLE, &MachineOpts::default()).unwrap();
    machine.emit(&mut module, FileType::Object).unwrap()
}

#[test]
fn reads_sections_symbols_and_relocations() {
    let buf = object();
    let file = Binary::new(&buf, None).unwrap();
    assert_eq!(file.kind(), BinaryKind::Elf64L);
    assert_eq!(file.buffer().len(), buf.len());

    let (mut names, mut targets) = (Vec::new(), Vec::new());
    let mut sections = file.sections();
    while let Some(s) = sections.next() {
        names.push(s.name().to_owned());

        match s.name() {
            ".data" => assert_eq!(s.contents(), Some(&[4, 3, 2, 1][..])),
            ".bss" => assert_eq!((s.contents(), s.size()), (None, 4000)),
            _ => {}
        }

        let mut relocs = s.relocs();
        while let Some(r) = relocs.next() {
            assert!(r.offset() < 4000 && r.kind() != 0);
            targets.extend(r.symbol().map(|s| s.name().to_owned()));
        }
    }
    assert!(names.iter().any(|n| n == ".text"), "{names:?}");
    assert!(targets.iter().any(|n| n == "callee"), "{targets:?}");

    let mut found = false;
    let mut symbols = file.symbols();
    while let Some(s) = symbols.next() {
        if s.name() == "caller" {
            let section = file.section_of(s).unwrap();
            assert_eq!(section.name(), ".text");
            assert!(section.contains(s) && s.size() > 0);
            found = true;
        }
    }
    assert!(found);
    assert!(symbols.next().is_none());
    assert!(file.arch("arm64").is_err());
}

#[test]
fn rejects_other_files() {
    for bytes in [
        &b""[..],
        b"hello",
        b"\x7fELF",
        b"MDMP\0\0\0\0",
        b"BC\xc0\xde",
    ] {
        assert!(Binary::new(&Buffer::new(bytes, "x"), None).is_err());
    }
}

#[test]
fn bitcode_is_not_an_object() {
    let ctx = Context::new();
    let bitcode = Module::new(&ctx, "m").bitcode();
    let file = Binary::new(&bitcode, Some(&ctx)).unwrap();

    assert_eq!(file.kind(), BinaryKind::Ir);
    assert!(file.sections().next().is_none());
}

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

#[test]
fn remarks() {
    let yaml = "--- !Missed
Pass: inline
Name: NoDefinition
DebugLoc: { File: a.c, Line: 3, Column: 5 }
Function: f
Hotness: 7
Args:
  - Callee: g
  - String: ' will not be inlined'
...
--- !Passed
Pass: licm
Name: Hoisted
Function: h
...
";
    let parser = RemarkParser::yaml(yaml.as_bytes());
    let all: Vec<_> = parser.remarks().map(Result::unwrap).collect();

    assert_eq!(all.len(), 2);
    let first = &all[0];
    assert_eq!((first.kind(), first.pass()), (RemarkKind::Missed, "inline"));
    assert_eq!((first.func(), first.hotness()), ("f", 7));
    let loc = first.loc().unwrap();
    assert_eq!((loc.file, loc.line, loc.col), ("a.c", 3, 5));
    let args: Vec<_> = first.args().map(|a| (a.key, a.value)).collect();
    assert_eq!(args, [("Callee", "g"), ("String", " will not be inlined")]);
    assert_eq!(first.arg_count(), 2);
    assert!(all[1].loc().is_none() && all[1].args().next().is_none());

    let bad = RemarkParser::yaml(b"--- !Missed\nPass: x\n...\n");
    assert!(bad.remarks().next().unwrap().is_err());
    assert!(bad.remarks().next().is_none());
    let bad = RemarkParser::bitstream(b"nonsense");
    assert!(bad.remarks().next().unwrap().is_err());
}

#[test]
fn hashes() {
    let hex = |h: [u8; 32]| h.map(|b| format!("{b:02x}")).concat();
    // From the test vectors of BLAKE3.
    let empty = "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262";
    assert_eq!(hex(blake3::hash("")), empty);

    let mut h = blake3::Blake3::new();
    h.update("ab");
    let copy = h.clone();
    h.update("c");
    assert_eq!(h.finish(), blake3::hash("abc"));
    assert_eq!(copy.finish(), blake3::hash("ab"));
    let mut tail = [0; 8];
    h.fill(24, &mut tail);
    assert_eq!(tail, h.finish()[24..]);
    h.reset();
    assert_eq!(hex(h.finish()), empty);

    assert_ne!(blake3::Blake3::keyed(&[1; 32]).finish(), blake3::hash(""));
    assert_ne!(blake3::Blake3::derive("ctx").finish(), blake3::hash(""));
    assert!(!blake3::version().is_empty());
}
