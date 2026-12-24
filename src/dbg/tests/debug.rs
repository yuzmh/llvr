//! Debug information.

use llvr_ana::Verify;
use llvr_core::{Builder, Context, DbgKind, FlagBehavior, MetadataKind, Module};
use llvr_dbg::DiBuilder;
use llvr_dbg::{
    Bits, Checksum, DebugNode, Decl, DiFlags, Encoding, GlobalVar, Lang, MacroKind, Place,
    Subprogram, TypeOpts, Unit, location, set_subprogram, strip, subprogram, version, version_of,
};

const STRUCTURE: u32 = 0x13;

#[test]
fn describes_a_function() {
    let ctx = Context::new();
    let mut module = Module::new(&ctx, "m");
    let version_md = ctx.i32().val(version().into()).md();
    module.add_flag(FlagBehavior::Warning, "Debug Info Version", version_md);

    {
        let di = DiBuilder::new(&module);
        let file = di.file("main.x", "/src");
        let unit = di.unit(Unit::new(Lang::C, file, "llvr"));
        let int = di.basic_type("int", 32, Encoding::Signed, DiFlags::NONE);
        let decl = |scope, name, line| Decl {
            scope: Some(scope),
            name,
            file: Some(file),
            line,
        };

        let sig = di.subroutine_type(Some(file), &[Some(int), Some(int)], DiFlags::NONE);
        let sp = di.subprogram(decl(file, "f", 3), sig, Subprogram::default());
        let block = di.lexical_block(sp, Some(file), 4, 1);
        let param = di.param(decl(sp, "x", 3), 1, int, true, DiFlags::NONE);
        let local = di.local(decl(block, "y", 4), int, true, DiFlags::NONE, 0);
        let label = di.label(decl(sp, "again", 5), true);

        let i32 = ctx.i32();
        let f = module.add_func("f", i32.func(&[i32], false));
        set_subprogram(f, Some(sp));
        assert_eq!(subprogram(f), Some(sp));

        let bb = f.append_block("");
        let mut b = Builder::new(&module);
        b.at_end(bb);
        let loc = location(&ctx, 4, 7, block, None);
        b.set_debug_loc(Some(loc));

        let x = f.param(0).unwrap();
        let slot = b.alloca(i32, "");
        let sum = b.add(x, x, "");
        let ret = b.ret(sum);
        assert_eq!(ret.debug_loc(), Some(loc));
        let source = ret.source().unwrap();
        assert_eq!((source.file, source.dir), ("main.x", "/src"));
        assert_eq!((source.line, source.col), (4, 7));

        di.declare(Place::Before(ret), slot, param, di.expr(&[]), loc);
        let rec = di.assign(Place::End(bb), sum, local, di.expr(&[]), loc);
        di.place_label(Place::Before(ret), label, loc);

        assert_eq!(rec.kind(), DbgKind::Value);
        assert_eq!((rec.var(), rec.debug_loc()), (Some(local), Some(loc)));
        // SAFETY: the record has one operand.
        assert_eq!(unsafe { rec.value(0) }, Some(sum));
        let kinds: Vec<_> = ret.records().map(|r| r.kind()).collect();
        assert_eq!(kinds, [DbgKind::Declare, DbgKind::Value, DbgKind::Label]);
        assert!(ret.records().next_back().unwrap().var().is_none());

        let g = module.add_global("g", i32, 0);
        g.set_init(Some(i32.null()));
        let var = di.global(decl(unit, "g", 1), int, di.expr(&[]), GlobalVar::default());
        g.set_meta(ctx.meta_kind("dbg"), var);
        let (var, expr) = var.global_var().unwrap();
        assert_eq!(
            (var.line(), expr.kind()),
            (Some(1), MetadataKind::Expression)
        );
        assert_eq!((var.scope(), var.file()), (Some(unit), Some(file)));

        assert_eq!(
            (sp.line(), sp.file(), sp.tag()),
            (Some(3), Some(file), Some(0x2e))
        );
        assert_eq!((loc.scope(), loc.inlined_at()), (Some(block), None));
        assert_eq!((int.type_name(), int.size_bits()), (Some("int"), Some(32)));
        assert_eq!(
            (file.line(), file.type_name(), int.col()),
            (None, None, None)
        );

        di.finalize();
    }

    module.verify().unwrap();
    assert_eq!(version_of(&module), version());
    assert!(module.to_string().contains("#dbg_declare"));
    assert!(strip(&mut module));
    assert!(!strip(&mut module));
}

#[test]
fn types() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let di = DiBuilder::new(&module);
    let sum = "d41d8cd98f00b204e9800998ecf8427e";
    let file = di.file_with_checksum("a.x", "/", (Checksum::Md5, sum), "text");
    assert_eq!((file.source(), file.dir()), (Some("text"), Some("/")));
    let unit = di.unit(Unit::new(Lang::Rust, file, "llvr"));
    let decl = |name| Decl {
        scope: Some(unit),
        name,
        file: Some(file),
        line: 1,
    };
    let none = DiFlags::NONE;
    let int = di.basic_type("int", 32, Encoding::Signed, none);

    // A list node that points to itself.
    let temp = di.temp_type(STRUCTURE, decl("Node"), TypeOpts::default());
    // SAFETY: the pointer stays unique, and the temporary is not used again.
    let next = di.pointer_type(Some(unsafe { temp.md() }), Bits::new(64), 0, "");
    let member = di.member_type(decl("next"), Bits::new(64), 0, none, next);
    let opts = TypeOpts {
        bits: Bits::new(64),
        ..Default::default()
    };
    let node = di.struct_type(decl("Node"), opts, &[member]);
    temp.replace(node);
    assert!(next.operands().contains(&Some(node)));
    assert_eq!(member.offset_bits(), Some(0));

    let one = ctx.i32().val(1).md();
    let var = di.expr(&[]);
    let dims = [di.subrange(0, 4)];
    let members = [
        di.enumerator("A", 1, false),
        di.wide_enumerator("B", 128, &[1, 2], true),
    ];
    let all = [
        di.unspecified_type("void"),
        di.nullptr_type(),
        di.member_pointer_type(int, node, Bits::new(64), none),
        di.reference_type(0x10, int),
        di.qualified_type(0x26, Some(int)),
        di.object_pointer_type(next, true),
        di.artificial_type(int),
        di.typedef(decl("Int"), int, 0),
        di.set_type(decl("Set"), Bits::new(8), int),
        di.subrange_type(
            decl("R"),
            Bits::new(32),
            none,
            int,
            [Some(one), Some(one), None, None],
        ),
        di.array_type(Bits::new(128), int, &dims),
        di.vector_type(Bits::new(128), int, &dims),
        di.dynamic_array_type(
            decl("D"),
            Bits::new(0),
            int,
            &dims,
            [Some(var), None, None, None],
            Some(one),
        ),
        di.union_type(decl("U"), opts, &[member]),
        di.class_type(decl("C"), opts, 0, &[member], None),
        di.bit_field_type(decl("b"), 3, (1, 0), none, int),
        di.static_member_type(decl("s"), int, none, Some(ctx.i32().val(5)), 0),
        di.inheritance(node, node, 0, 0, none),
        di.enum_type(decl("E"), Bits::new(32), &members, Some(int)),
        di.forward_decl(STRUCTURE, decl("F"), opts),
        di.objc_ivar(decl("i"), Bits::new(32), 0, none, int, None),
    ];

    for ty in all {
        assert!(ty.size_bits().is_some() && ty.tag().is_some(), "{ty}");
        assert!(ty.align_bits().is_some() && ty.di_flags().is_some(), "{ty}");
    }

    assert_eq!(di.array(&[int, node]).operands().len(), 2);
    assert_eq!(di.type_array(&[None, Some(int)]).operands()[0], None);
    di.objc_property(decl("p"), ("get", "set"), 0, int);

    let space = di.namespace(Some(unit), "ns", false);
    let module_md = di.module(Some(unit), "Mod", "", "", "");
    let using = di.import(decl(""), space, &[]);
    for entity in [module_md, using] {
        assert_eq!(
            di.import(decl(""), entity, &[]).kind(),
            MetadataKind::ImportedEntity
        );
    }
    di.import(decl("Int"), int, &[]);

    // SAFETY: only the returned handle is used.
    let class = unsafe { di.replace_elems(di.struct_type(decl("G"), opts, &[]), &[member]) };
    assert_eq!(class.kind(), MetadataKind::CompositeType);

    let macros = di.macro_file(None, 0, file);
    di.macro_def(Some(macros), 1, MacroKind::Define, "X", "1");
    di.finalize();
    module.verify().unwrap();
}

#[test]
#[should_panic(expected = "expected a type")]
fn rejects_wrong_kinds() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let di = DiBuilder::strict(&module);
    di.artificial_type(di.file("a", "b"));
}

#[test]
#[should_panic(expected = "expected a scope in a subprogram")]
fn rejects_locations_outside_subprograms() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let di = DiBuilder::new(&module);
    location(&ctx, 1, 1, di.file("a", "b"), None);
}
