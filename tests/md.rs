//! Metadata, comdats, classes and process state.

use ollvm::{
    Builder, Class, ComdatKind, Context, FlagBehavior, IntPred, Md, MdKind, Module, TempMd,
};

#[test]
fn nodes() {
    let ctx = Context::new();
    let text = Md::str(&ctx, "hi");
    let one = ctx.i32().val(1).md();
    let node = Md::node(&ctx, &[Some(text), None, Some(one)]);

    assert_eq!(text.as_str(), Some("hi"));
    assert_eq!(one.kind(), MdKind::Constant);
    assert_eq!(one.as_value(), Some(ctx.i32().val(1)));
    assert_eq!(node.operands(), [Some(text), None, Some(one)]);
    assert_eq!(node, Md::node(&ctx, &[Some(text), None, Some(one)]));
    assert_eq!(node.value().md(), node);

    let temp = TempMd::new(&ctx, &[]);
    // SAFETY: the handle is not used after `replace`, and `user` stays unique.
    let user = Md::node(&ctx, &[Some(unsafe { temp.md() })]);
    temp.replace(node);
    assert_eq!(user.operands(), [Some(node)]);
}

#[test]
fn attachments_and_flags() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let node = Md::node(&ctx, &[Some(Md::str(&ctx, "x"))]);
    let kind = ctx.md_kind("my.kind");

    let list = module.get_or_add_named_md("my.list");
    list.push(node);
    list.push(node);
    module.get_or_add_named_md("other");
    assert_eq!(list.nodes(), [node, node]);
    let names: Vec<_> = module.named_mds().rev().map(|n| n.name()).collect();
    assert_eq!(names, ["other", "my.list"]);
    assert!(module.named_md("absent").is_none());

    module.add_flag(FlagBehavior::Warning, "level", ctx.i32().val(3).md());
    assert_eq!(module.flag("level"), Some(ctx.i32().val(3).md()));
    assert_eq!(module.flags()[0].key, "level");

    let f = module.add_func("f", ctx.void().func(&[], false));
    f.add_md(kind, node);
    f.add_md(kind, node);
    assert_eq!(f.mds(), [(kind, node), (kind, node)]);
    f.erase_md(kind);
    assert!(f.mds().is_empty());

    let mut b = Builder::new(&module);
    b.position_at_end(f.append_block(""));
    let ret = b.ret_void();
    ret.set_md(kind, Some(node));
    assert!(ret.has_md());
    assert_eq!(ret.md_at(kind), Some(node));
    assert_eq!(ret.mds(), [(kind, node)]);
    ret.set_md(kind, None);
    assert!(!ret.has_md());
    assert!(ret.source().is_none() && ret.records().next().is_none());
    module.verify().unwrap();
}

#[test]
#[should_panic(expected = "another context")]
fn rejects_foreign_metadata() {
    let (a, b) = (Context::new(), Context::new());
    let _ = Md::node(&a, &[Some(Md::str(&b, "x"))]);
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
    b.position_at_end(f.append_block(""));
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
    assert_eq!(ollvm::rt::version().0, 23);
    assert!(ollvm::rt::is_multithreaded());
    assert!(ollvm::rt::find_symbol("no_such_symbol_exists").is_none());
    // SAFETY: the address is only compared.
    unsafe { ollvm::rt::add_symbol("ollvm_test_symbol", 64 as *mut _) };
    assert_eq!(
        ollvm::rt::find_symbol("ollvm_test_symbol")
            .unwrap()
            .addr()
            .get(),
        64
    );
}
