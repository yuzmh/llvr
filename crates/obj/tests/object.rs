//! Reading of objects.

use llvr_core::{Buffer, Builder, Context, Module};
use llvr_obj::{Binary, BinaryKind};
use llvr_target::{FileType, MachineOpts, Target, TargetMachine};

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
        b.at_end(f.append_block(""));
        let x = b.call(callee, &[f.param(0).unwrap()], "");
        let y = b.add(x, i32.val(1), "");
        b.ret(y);
    }

    let machine = TargetMachine::new(TRIPLE, &MachineOpts::default()).unwrap();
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
    let bitcode = llvr_bit::write(&Module::new(&ctx, "m"));
    let file = Binary::new(&bitcode, Some(&ctx)).unwrap();

    assert_eq!(file.kind(), BinaryKind::Ir);
    assert!(file.sections().next().is_none());
}
