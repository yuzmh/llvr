//! Mutation that safe code may combine with iteration and borrowed handles.

use llvr_core::{Builder, Context, Module};

fn module(ctx: &Context) -> Module<'_> {
    let module = Module::new(ctx, "m");
    let i32 = ctx.i32();
    module.add_func("f", i32.func(&[i32], false));

    module
}

/// The end that an iterator remembers may move in front of its position.
#[test]
fn iterates_while_blocks_move() {
    let ctx = Context::new();
    let module = module(&ctx);
    let f = module.func("f").unwrap();
    let [a, b, c] = ["a", "b", "c"].map(|name| f.append_block(name));

    let mut iter = f.blocks();
    assert_eq!(iter.next_back(), Some(c));
    b.move_before(a);
    assert_eq!(iter.collect::<Vec<_>>(), [a, c]);

    let mut iter = f.blocks();
    assert_eq!(iter.next(), Some(b));
    a.move_after(c);
    assert_eq!(iter.rev().collect::<Vec<_>>(), [c, b]);
}

/// Adding edges moves the operands of a phi, and so its uses.
#[test]
fn keeps_uses_while_operands_move() {
    let ctx = Context::new();
    let module = module(&ctx);
    let f = module.func("f").unwrap();
    let entry = f.append_block("entry");
    let mut b = Builder::new(&module);
    b.at_end(entry);

    let x = f.param(0).unwrap();
    assert!(!x.is_used() && x.uses().is_empty());
    let phi = b.phi(ctx.i32(), "phi");
    phi.add_incoming(&[(x, entry), (x, entry)]);

    let uses = x.uses();
    assert_eq!(uses.len(), 2);

    for used in uses {
        phi.add_incoming(&[(x, entry); 100]);
        assert_eq!((used.value, used.user), (x, *phi));
    }

    assert_eq!(x.uses().len(), 202);
    assert_eq!(phi.operand_use(0).unwrap().value, x);
    assert!(phi.operand_use(1000).is_none());
}

/// Setting the name of a collector overwrites the previous one.
#[test]
fn copies_names_of_collectors() {
    let ctx = Context::new();
    let module = module(&ctx);
    let f = module.func("f").unwrap();
    assert_eq!(f.gc(), None);

    f.set_gc("a-name-too-long-for-the-small-string-optimization");
    let name = f.gc().unwrap();
    f.set_gc("another-name-that-is-longer-than-the-first-one-of-them-all");
    assert_eq!(name, "a-name-too-long-for-the-small-string-optimization");
}

mod recursion {
    use super::*;

    #[test]
    #[should_panic(expected = "a struct cannot contain itself")]
    fn direct() {
        let ctx = Context::new();
        let ty = ctx.named_struct("a");
        ty.set_body(&[ty.array(2)], false);
    }

    #[test]
    #[should_panic(expected = "a struct cannot contain itself")]
    fn indirect() {
        let ctx = Context::new();
        let (a, b) = (ctx.named_struct("a"), ctx.named_struct("b"));
        b.set_body(&[ctx.i8(), ctx.struct_type(&[a], false)], false);
        a.set_body(&[b.array(0)], false);
    }

    #[test]
    fn shared_members() {
        let ctx = Context::new();
        let (a, b) = (ctx.named_struct("a"), ctx.named_struct("b"));
        a.set_body(&[ctx.ptr(0)], false);
        b.set_body(&[a, a], false);
        assert!(b.is_sized());
    }
}

/// Handles and builders are what the C interface returns.
#[test]
fn adds_no_memory() {
    use std::mem::size_of;

    let ptr = size_of::<*const ()>();
    assert_eq!(size_of::<Builder<'_>>(), ptr);
    assert_eq!(size_of::<Module<'_>>(), ptr);
    assert_eq!(size_of::<llvr_core::Type<'_>>(), ptr);
    assert_eq!(size_of::<llvr_core::Value<'_>>(), ptr);
    assert_eq!(size_of::<llvr_core::Function<'_>>(), ptr);
    assert_eq!(size_of::<llvr_core::Instruction<'_>>(), ptr);
    assert_eq!(size_of::<llvr_core::Block<'_>>(), ptr);
}
