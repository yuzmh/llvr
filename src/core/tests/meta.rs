//! Metadata, comdats, classes and process state.

use llvr_ana::Verify;
use llvr_core::{
    Builder, Class, ComdatKind, Context, FlagBehavior, IntPred, Metadata, MetadataKind, Module,
    TempMetadata,
};

#[test]
fn nodes() {
    let ctx = Context::new();
    let text = Metadata::str(&ctx, "hi");
    let one = ctx.i32().val(1).md();
    let node = Metadata::node(&ctx, &[Some(text), None, Some(one)]);

    assert_eq!(text.as_str(), Some("hi"));
    assert_eq!(one.kind(), MetadataKind::Constant);
    assert_eq!(one.as_value(), Some(ctx.i32().val(1)));
    assert_eq!(node.operands(), [Some(text), None, Some(one)]);
    assert_eq!(node, Metadata::node(&ctx, &[Some(text), None, Some(one)]));
    assert_eq!(node.value().md(), node);

    let temp = TempMetadata::new(&ctx, &[]);
    // SAFETY: the handle is not used after `replace`, and `user` stays unique.
    let user = Metadata::node(&ctx, &[Some(unsafe { temp.md() })]);
    temp.replace(node);
    assert_eq!(user.operands(), [Some(node)]);
}

#[test]
fn attachments_and_flags() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let node = Metadata::node(&ctx, &[Some(Metadata::str(&ctx, "x"))]);
    let kind = ctx.meta_kind("my.kind");

    let list = module.ensure_named_meta("my.list");
    list.push(node);
    list.push(node);
    module.ensure_named_meta("other");
    assert_eq!(list.nodes(), [node, node]);
    let names: Vec<_> = module.named_metas().rev().map(|n| n.name()).collect();
    assert_eq!(names, ["other", "my.list"]);
    assert!(module.named_meta("absent").is_none());

    module.add_flag(FlagBehavior::Warning, "level", ctx.i32().val(3).md());
    assert_eq!(module.flag("level"), Some(ctx.i32().val(3).md()));
    assert_eq!(module.flags()[0].key, "level");

    let f = module.add_func("f", ctx.void().func(&[], false));
    f.add_meta(kind, node);
    f.add_meta(kind, node);
    assert_eq!(f.metas(), [(kind, node), (kind, node)]);
    f.erase_meta(kind);
    assert!(f.metas().is_empty());

    let mut b = Builder::new(&module);
    b.at_end(f.append_block(""));
    let ret = b.ret_void();
    ret.set_meta(kind, Some(node));
    assert!(ret.has_meta());
    assert_eq!(ret.meta_at(kind), Some(node));
    assert_eq!(ret.metas(), [(kind, node)]);
    ret.set_meta(kind, None);
    assert!(!ret.has_meta());
    assert!(ret.source().is_none() && ret.records().next().is_none());
    module.verify().unwrap();
}

#[test]
#[should_panic(expected = "another context")]
fn rejects_foreign_metadata() {
    let (a, b) = (Context::new(), Context::new());
    let _ = Metadata::node(&a, &[Some(Metadata::str(&b, "x"))]);
}

#[test]
fn comdats() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let g = module.add_global("g", ctx.i32(), 0);
    let group = module.comdat("g");
    group.set_kind(ComdatKind::Largest);

    assert!(g.comdat().is_none());
    g.set_comdat(Some(group));
    assert_eq!(g.comdat(), Some(group));
    assert_eq!(module.comdat("g").kind(), ComdatKind::Largest);
    g.set_comdat(None);
    assert!(g.comdat().is_none());
}

#[test]
fn classes() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let i32 = ctx.i32();
    let f = module.add_func("f", ctx.i1().func(&[i32], false));
    let mut b = Builder::new(&module);
    b.at_end(f.append_block(""));
    let x = f.param(0).unwrap();
    let cmp = b.icmp(IntPred::Eq, x, x, "");
    b.ret(cmp);

    assert!(x.is_a(Class::Argument) && !x.is_a(Class::Instruction));
    assert!(cmp.is_a(Class::Cmp) && cmp.is_a(Class::ICmp) && !cmp.is_a(Class::FCmp));
    assert!(f.is_a(Class::GlobalObject));
    // Every test accepts every kind of value.
    for class in Class::ALL {
        for v in [x, cmp, *f, i32.val(1), f.entry().unwrap().value()] {
            v.is_a(*class);
        }
    }
}

#[test]
fn process() {
    assert_eq!(llvr_core::rt::version().0, 23);
    assert!(llvr_core::rt::is_multithreaded());
    assert!(llvr_core::rt::find_symbol("no_such_symbol_exists").is_none());
    // SAFETY: the address is only compared.
    unsafe { llvr_core::rt::add_symbol("llvr_test_symbol", 64 as *mut _) };
    assert_eq!(
        llvr_core::rt::find_symbol("llvr_test_symbol")
            .unwrap()
            .addr()
            .get(),
        64
    );
}
