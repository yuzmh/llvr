//! Kernels in the dialect `gpu`.

#![cfg(all(
    feature = "gpu",
    feature = "rocdl",
    feature = "nvvm",
    feature = "arith",
    feature = "memref",
    feature = "llvm"
))]

use llvr_ana::Verify;
use llvr_mlir::{Builder, Context, DYNAMIC, Module, Pipeline, gpu, memref};

fn kernel(ctx: &Context) -> Module<'_> {
    let module = Module::new(ctx);
    module.op().set_attr("gpu.container_module", ctx.unit());

    let mut b = Builder::new(&module);
    let f32 = ctx.f32();
    let space = |name: &str| {
        let text = format!("#gpu.address_space<{name}>");
        Some(ctx.parse_attr(&text).unwrap())
    };
    let global = f32.memref(&[DYNAMIC], None, space("global"));
    let shared = f32.memref(&[64], None, space("workgroup"));

    let code = gpu::module(&b, "code");
    b.within(code.body(), |b| {
        let k = gpu::kernel(b, "k", &[global], &[shared]);
        k.set_attr("known_block_size", ctx.i32s(&[64, 1, 1]));
        let (x, s) = (k.body().arg(0), k.body().arg(1));

        b.within(k.body(), |b| {
            let t = gpu::position(b, "gpu.thread_id", 0);
            let i = gpu::position(b, "gpu.global_id", 0);
            let v = memref::load(b, x, &[i]);
            memref::store(b, v, s, &[t]);
            b.op("gpu.barrier").build();
            let v = memref::load(b, s, &[t]);
            memref::store(b, v, x, &[i]);
            b.op("gpu.return").build()
        })
    });

    drop(b);
    module.op().verify().unwrap();

    module
}

#[test]
fn lowers_kernels() {
    let ctx = Context::new();

    for (pass, want) in [
        (
            "convert-gpu-to-rocdl{chipset=gfx1032}",
            [
                "amdgpu_kernel void @k",
                "llvm.amdgcn.workitem.id.x",
                "\"amdgpu-flat-work-group-size\"=\"64,64\"",
            ],
        ),
        (
            "convert-gpu-to-nvvm",
            [
                "ptx_kernel void @k",
                "llvm.nvvm.read.ptx.sreg.tid.x",
                "\"nvvm.maxntid\"=\"64,1,1\"",
            ],
        ),
    ] {
        let mut module = kernel(&ctx);
        let text = format!("gpu.module({pass},reconcile-unrealized-casts)");
        Pipeline::new(&ctx, &text)
            .unwrap()
            .run(&mut module)
            .unwrap();

        let llvm = llvr_core::Context::new();
        let out = module.op().find("code").unwrap().to_llvm(&llvm).unwrap();
        out.verify().unwrap();

        let text = out.to_string();

        for part in want {
            assert!(text.contains(part), "no `{part}` in\n{text}");
        }
    }
}
