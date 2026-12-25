//! From text to LLVM.

#![cfg(all(
    feature = "math",
    feature = "linalg",
    feature = "tensor",
    feature = "arith",
    feature = "scf",
    feature = "affine",
    feature = "func",
    feature = "cf",
    feature = "bufferization",
    feature = "memref",
    feature = "vector",
    feature = "llvm"
))]

use llvr_ana::Verify;
use llvr_mlir::{Context, Module, Pipeline};

const MATMUL: &str = "
func.func @mm(%a: tensor<4x8xf32>, %b: tensor<8x16xf32>, %c: tensor<4x16xf32>) -> tensor<4x16xf32> {
  %r = linalg.matmul ins(%a, %b : tensor<4x8xf32>, tensor<8x16xf32>)
                     outs(%c : tensor<4x16xf32>) -> tensor<4x16xf32>
  return %r : tensor<4x16xf32>
}";

const DOWN: &str = "lower-affine,convert-scf-to-cf,expand-strided-metadata,lower-affine,\
    convert-vector-to-llvm,finalize-memref-to-llvm,convert-arith-to-llvm,convert-func-to-llvm,\
    convert-cf-to-llvm,reconcile-unrealized-casts";

#[test]
fn lowers_tensors_through_loops() {
    let ctx = Context::new();

    for loops in ["convert-linalg-to-loops", "convert-linalg-to-affine-loops"] {
        let mut module = Module::parse(&ctx, MATMUL).unwrap();
        let text = format!(
            "linalg-generalize-named-ops,one-shot-bufferize{{bufferize-function-boundaries}},\
             func.func({loops}),canonicalize,cse,loop-invariant-code-motion,{DOWN}"
        );

        Pipeline::new(&ctx, &text)
            .unwrap()
            .run(&mut module)
            .unwrap();

        let llvm = llvr_core::Context::new();
        let out = module.to_llvm(&llvm).unwrap();
        out.verify().unwrap();
        assert!(out.to_string().contains("fmul float"));
    }
}

/// A kernel for a GPU needs no dialect of its own: its calling convention and the
/// intrinsics are those of LLVM.
#[test]
fn makes_kernels_of_functions() {
    let ctx = Context::new();
    let kernel = |id: &str| {
        format!(
            "func.func @k(%x: memref<?xf32, 1>, %y: memref<?xf32, 1>) {{
               %i = llvm.call_intrinsic \"{id}\"() : () -> i32
               %k = arith.index_cast %i : i32 to index
               %v = memref.load %x[%k] : memref<?xf32, 1>
               %w = math.fma %v, %v, %v : f32
               memref.store %w, %y[%k] : memref<?xf32, 1>
               return
             }}"
        )
    };

    for (id, conv, want) in [
        (
            "llvm.amdgcn.workitem.id.x",
            "amdgpu_kernelcc",
            "amdgpu_kernel void @k",
        ),
        (
            "llvm.nvvm.read.ptx.sreg.tid.x",
            "ptx_kernelcc",
            "ptx_kernel void @k",
        ),
    ] {
        let mut module = Module::parse(&ctx, &kernel(id)).unwrap();
        let text = format!("convert-math-to-llvm,{DOWN}");
        Pipeline::new(&ctx, &text)
            .unwrap()
            .run(&mut module)
            .unwrap();

        let conv = ctx.parse_attr(&format!("#llvm.cconv<{conv}>")).unwrap();
        module.op().find("k").unwrap().set_attr("CConv", conv);
        module.op().verify().unwrap();

        let llvm = llvr_core::Context::new();
        let out = module.to_llvm(&llvm).unwrap();
        out.verify().unwrap();

        let text = out.to_string();
        assert!(text.contains(want), "{text}");
        assert!(
            text.contains(id) && text.contains("ptr addrspace(1)"),
            "{text}"
        );
    }
}
