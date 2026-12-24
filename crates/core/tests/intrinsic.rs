//! Intrinsics.

use llvr_ana::Verify;
use llvr_core::{Builder, Context, Linkage, Module, intrinsic};

const TABLE: &str = include_str!("../src/intrinsic/table.txt");

/// Every line of the table must describe an intrinsic of the linked LLVM.
#[test]
fn table_matches_llvm() {
    for line in TABLE.lines() {
        let fields: Vec<_> = line.split(' ').collect();

        assert_eq!(
            intrinsic::is_overloaded(fields[1]),
            Some(fields[2] != "-"),
            "{line}"
        );
    }

    // Identifiers are dense, so the counts agree only if none is missing.
    let last = TABLE
        .lines()
        .filter_map(|l| intrinsic::id(l.split(' ').nth(1)?));
    assert_eq!(last.max(), Some(TABLE.lines().count() as u32));
}

/// Declares every intrinsic with types that satisfy its description.
#[test]
fn all_can_be_declared() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let (i32, f64, ptr) = (ctx.i32(), ctx.f64(), ctx.ptr(0));

    for line in TABLE.lines() {
        let fields: Vec<_> = line.split(' ').collect();
        let types: Vec<_> = fields[2]
            .split(',')
            .filter(|s| *s != "-")
            .map(|spec| {
                let elem = match spec.as_bytes()[0] {
                    b'f' => f64,
                    b'p' => ptr,
                    _ => i32,
                };
                // 840 has every divisor from two to eight.
                if spec.contains(['v', 'V', 'D', 'Q', 'B', '/']) {
                    elem.vector(840)
                } else {
                    elem
                }
            })
            .collect();

        let f = module
            .intrinsic(fields[1], &types)
            .unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(f.intrinsic(), Some(fields[1]));
        assert_eq!(
            f.value_type(),
            intrinsic::ty(&ctx, fields[1], &types).unwrap()
        );
    }
}

#[test]
fn calls() {
    let ctx = Context::new();
    let module = Module::new(&ctx, "m");
    let v4 = ctx.f32().vector(4);
    let f = module.add_func("f", ctx.f32().func(&[v4], false));
    let mut b = Builder::new(&module);
    b.at_end(f.append_block(""));

    let x = f.param(0).unwrap();
    let root = b.intrinsic(intrinsic::SQRT, &[v4], &[x], "root").unwrap();
    let start = ctx.f32().real(0.0);
    let sum = b
        .intrinsic(intrinsic::VECTOR_REDUCE_FADD, &[v4], &[start, root], "")
        .unwrap();
    b.ret(sum);

    module.verify().unwrap();
    assert!(module.func("llvm.sqrt.v4f32").is_some());
    assert_eq!(
        intrinsic::amdgcn::WORKITEM_ID_X,
        "llvm.amdgcn.workitem.id.x"
    );
}

#[test]
fn rejects_wrong_types() {
    let (ctx, other) = (Context::new(), Context::new());
    let module = Module::new(&ctx, "m");
    let i32 = ctx.i32();

    assert!(module.intrinsic("llvm.nonsense", &[]).is_err());
    assert!(module.intrinsic("llvm.sqrt.f32", &[ctx.f32()]).is_err());
    assert!(module.intrinsic(intrinsic::SQRT, &[]).is_err());
    assert!(module.intrinsic(intrinsic::SQRT, &[i32]).is_err());
    assert!(module.intrinsic(intrinsic::TRAP, &[i32]).is_err());
    assert!(
        module
            .intrinsic(intrinsic::VECTOR_REDUCE_ADD, &[i32])
            .is_err()
    );
    assert!(
        module
            .intrinsic(intrinsic::VECTOR_DEINTERLEAVE3, &[i32.vector(4)])
            .is_err()
    );
    assert!(intrinsic::ty(&ctx, intrinsic::ABS, &[other.i32()]).is_err());

    module
        .add_global("llvm.abs.i32", i32, 0)
        .set_linkage(Linkage::External);
    assert!(module.intrinsic(intrinsic::ABS, &[i32]).is_err());
}
