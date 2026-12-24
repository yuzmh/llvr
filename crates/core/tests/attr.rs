//! Attributes.

use llvr_ana::Verify;
use llvr_core::{At, Attr, Builder, Context, Module};

#[test]
fn functions_and_calls() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let mut b = Builder::new(&module);
    let (ptr, i32) = (ctx.ptr(0), ctx.i32());

    let f = module.add_func("f", i32.func(&[ptr], false));
    f.set_attr("hlsl.shader", "compute");
    f.set_flag("convergent").unwrap();
    f.add_attr(At::Param(0), Attr::int(&ctx, "align", 16).unwrap());
    f.add_attr(At::Param(0), Attr::flag(&ctx, "noalias").unwrap());
    f.add_attr(At::Ret, Attr::range(&ctx, 32, &[0], &[8]).unwrap());

    let shader = f.str_attr(At::Function, "hlsl.shader").unwrap();
    assert_eq!(shader.as_str(), Some(("hlsl.shader", "compute")));
    assert!(f.attr(At::Function, "convergent").unwrap().is_enum());
    assert_eq!(f.attr(At::Param(0), "align").unwrap().value(), Some(16));
    assert_eq!(f.attrs(At::Param(0)).len(), 2);
    assert_eq!(f.attrs(At::Ret).len(), 1);

    b.at_end(f.append_block(""));
    let call = b.call(f, &[f.param(0).unwrap()], "").as_inst().unwrap();
    call.add_attr(At::Param(0), Attr::typed(&ctx, "elementtype", i32).unwrap());
    assert_eq!(call.attrs(At::Param(0))[0].ty(), Some(i32));
    call.remove_attr(At::Param(0), "elementtype");
    assert!(call.attr(At::Param(0), "elementtype").is_none());
    b.ret(*call);

    f.remove_str_attr(At::Function, "hlsl.shader");
    assert!(f.str_attr(At::Function, "hlsl.shader").is_none());
    module.verify().unwrap();
}

#[test]
fn rejects_wrong_values() {
    let ctx = Context::new();

    assert!(Attr::flag(&ctx, "no-such-attribute").is_err());
    assert!(Attr::flag(&ctx, "align").is_err());
    assert!(Attr::flag(&ctx, "byval").is_err());
    assert!(Attr::int(&ctx, "nounwind", 1).is_err());
    assert!(Attr::int(&ctx, "align", 3).is_err());
    assert!(Attr::typed(&ctx, "nounwind", ctx.i8()).is_err());
    assert!(Attr::range(&ctx, 32, &[4], &[4]).is_err());
}

/// The tables of valued attributes must match what LLVM knows.
#[test]
fn tables_are_complete() {
    let id = |name| Attr::kind_id(name).unwrap_or_else(|| panic!("unknown `{name}`"));

    // LLVM numbers attributes by class: flags, types, integers, ranges.
    let mut types: Vec<_> = [
        "byref",
        "byval",
        "elementtype",
        "inalloca",
        "preallocated",
        "sret",
    ]
    .map(id)
    .into();
    types.sort_unstable();
    assert!(types.windows(2).all(|w| w[0] + 1 == w[1]));

    let last = types[types.len() - 1];
    let valued = 13;
    assert_eq!(id("range"), last + valued + 1);
    assert_eq!(Attr::end_kind_id(), id("initializes") + 1);
}
