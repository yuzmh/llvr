//! The cost of building IR through the wrapper instead of llvm-sys.
//!
//! `cargo bench --bench build` prints nanoseconds for each instruction: the
//! minimum and the median over all samples. The variants of a workload are
//! interleaved, so changes of the clock frequency affect all of them.

use std::cell::Cell;
use std::ffi::{CString, c_char};
use std::hint::black_box;
use std::time::Instant;

use llvm_sys::core::*;
use llvm_sys::prelude::*;
use llvm_sys::{LLVMTypeKind, LLVMValueKind};
use ollvm::{Builder, Context, Func, GepFlags, IntPred, Module};

/// Repetitions of the instruction sequence in one function.
const LEN: usize = 200;

/// Measured functions for each variant.
const SAMPLES: usize = 1500;

/// Checks that a raw variant performs before it calls LLVM.
trait Check {
    fn new(func: LLVMValueRef) -> Self;
    fn ints(&self, a: LLVMValueRef, b: LLVMValueRef);
    fn made(&self, _v: LLVMValueRef, _ty: LLVMTypeRef) {}
}

/// No checks, as C would call LLVM.
struct Raw;

impl Check for Raw {
    fn new(_: LLVMValueRef) -> Self {
        Self
    }

    fn ints(&self, _: LLVMValueRef, _: LLVMValueRef) {}
}

/// Only checks which function owns the operands.
struct Owner(LLVMValueRef);

impl Owner {
    fn owned(&self, v: LLVMValueRef) -> bool {
        // SAFETY: the values are valid.
        unsafe {
            match LLVMGetValueKind(v) {
                LLVMValueKind::LLVMInstructionValueKind => {
                    LLVMGetBasicBlockParent(LLVMGetInstructionParent(v)) == self.0
                }
                LLVMValueKind::LLVMArgumentValueKind => LLVMGetParamParent(v) == self.0,
                _ => true,
            }
        }
    }
}

impl Check for Owner {
    fn new(func: LLVMValueRef) -> Self {
        Self(func)
    }

    fn ints(&self, a: LLVMValueRef, b: LLVMValueRef) {
        assert!(self.owned(a) && self.owned(b));
    }
}

/// Only checks the types of the operands.
struct Types;

impl Check for Types {
    fn new(_: LLVMValueRef) -> Self {
        Self
    }

    fn ints(&self, a: LLVMValueRef, b: LLVMValueRef) {
        // SAFETY: the values are valid.
        unsafe {
            let ty = LLVMTypeOf(a);
            assert!(ty == LLVMTypeOf(b));
            assert!(LLVMGetTypeKind(ty) == LLVMTypeKind::LLVMIntegerTypeKind);
        }
    }
}

/// Both checks, remembering the last `N` checked values by address.
struct Cached<const N: usize> {
    owner: Owner,
    slots: [Cell<(LLVMValueRef, LLVMTypeRef)>; N],
}

impl<const N: usize> Cached<N> {
    fn slot(&self, v: LLVMValueRef) -> &Cell<(LLVMValueRef, LLVMTypeRef)> {
        &self.slots[(v.addr() >> 4 ^ v.addr() >> 10) % N]
    }

    #[inline]
    fn ty(&self, v: LLVMValueRef) -> LLVMTypeRef {
        let (key, ty) = self.slot(v).get();

        if key == v { ty } else { self.miss(v) }
    }

    #[cold]
    fn miss(&self, v: LLVMValueRef) -> LLVMTypeRef {
        assert!(self.owner.owned(v));

        // SAFETY: the value is valid.
        let ty = unsafe { LLVMTypeOf(v) };
        self.slot(v).set((v, ty));

        ty
    }
}

impl<const N: usize> Check for Cached<N> {
    fn new(func: LLVMValueRef) -> Self {
        Self {
            owner: Owner(func),
            slots: [const { Cell::new((std::ptr::null_mut(), std::ptr::null_mut())) }; N],
        }
    }

    fn ints(&self, a: LLVMValueRef, b: LLVMValueRef) {
        let ty = self.ty(a);
        assert!(ty == self.ty(b));

        // SAFETY: the type is valid.
        assert!(unsafe { LLVMGetTypeKind(ty) } == LLVMTypeKind::LLVMIntegerTypeKind);
    }

    fn made(&self, v: LLVMValueRef, ty: LLVMTypeRef) {
        self.slot(v).set((v, ty));
    }
}

/// A position in a new function `i32 (i32, i32, ptr)`.
struct Site<'m> {
    ctx: &'m Context,
    module: &'m Module<'m>,
    func: Func<'m>,
}

impl Site<'_> {
    /// Times the construction of `LEN` repetitions with llvm-sys.
    fn raw<C: Check>(&self, name: &str, body: impl Fn(LLVMBuilderRef, &C, *const c_char)) -> f64 {
        let name = CString::new(name).unwrap();

        // SAFETY: the builder is disposed before the context.
        unsafe {
            let b = LLVMCreateBuilderInContext(self.ctx.as_raw());
            LLVMPositionBuilderAtEnd(b, self.func.append_block("").as_raw());

            let start = Instant::now();
            let check = C::new(self.func.as_raw());
            body(b, &check, name.as_ptr());
            let time = start.elapsed();

            LLVMDisposeBuilder(b);

            time.as_nanos() as f64
        }
    }

    /// Integer arithmetic with llvm-sys.
    fn raw_arith<C: Check>(&self, name: &str) -> f64 {
        self.raw::<C>(name, |b, check, p| {
            // SAFETY: the operands have the right types and belong to the function.
            unsafe {
                let ty = self.ctx.i32().as_raw();
                let func = self.func.as_raw();
                let (x, y) = (LLVMGetParam(func, 0), LLVMGetParam(func, 1));
                let mut v = x;

                macro_rules! op {
                    ($f:ident, $a:expr, $b:expr) => {{
                        check.ints($a, $b);
                        let v = $f(b, $a, $b, p);
                        check.made(v, ty);
                        v
                    }};
                }

                for _ in 0..LEN {
                    let a = op!(LLVMBuildAdd, v, y);
                    let m = op!(LLVMBuildMul, a, x);
                    let s = op!(LLVMBuildSub, m, v);
                    let e = op!(LLVMBuildXor, s, a);
                    let h = op!(LLVMBuildShl, e, y);
                    v = op!(LLVMBuildAnd, h, m);
                }

                black_box(v);
            }
        })
    }

    /// Integer arithmetic with the wrapper.
    fn arith(&self, name: &str) -> f64 {
        let mut b = Builder::new(self.module);
        b.position_at_end(self.func.append_block(""));

        let start = Instant::now();
        let (x, y) = (self.func.param(0).unwrap(), self.func.param(1).unwrap());
        let mut v = x;

        for _ in 0..LEN {
            let a = b.add(v, y, name);
            let m = b.mul(a, x, name);
            let s = b.sub(m, v, name);
            let e = b.xor(s, a, name);
            let h = b.shl(e, y, name);
            v = b.and(h, m, name);
        }

        black_box(v);
        start.elapsed().as_nanos() as f64
    }

    /// Address computation, a load, a comparison and a store with llvm-sys.
    fn raw_memory(&self, name: &str) -> f64 {
        self.raw::<Raw>(name, |b, _, p| {
            // SAFETY: the operands have the right types and belong to the function.
            unsafe {
                let ty = self.ctx.i32().as_raw();
                let func = self.func.as_raw();
                let ptr = LLVMGetParam(func, 2);
                let mut i = LLVMGetParam(func, 0);

                for _ in 0..LEN {
                    let at =
                        LLVMBuildGEPWithNoWrapFlags(b, ty, ptr, &mut i, 1, p, GepFlags::INBOUNDS.0);
                    let v = LLVMBuildLoad2(b, ty, at, p);
                    let c = LLVMBuildICmp(b, IntPred::Slt.into(), v, i, p);
                    i = LLVMBuildSelect(b, c, v, i, p);
                    LLVMBuildStore(b, i, at);
                }
            }
        })
    }

    /// The same with the wrapper.
    fn memory(&self, name: &str) -> f64 {
        let mut b = Builder::new(self.module);
        b.position_at_end(self.func.append_block(""));

        let start = Instant::now();
        let ty = self.ctx.i32();
        let ptr = self.func.param(2).unwrap();
        let mut i = self.func.param(0).unwrap();

        for _ in 0..LEN {
            let at = b.gep(ty, ptr, &[i], GepFlags::INBOUNDS, name);
            let v = b.load(ty, at, name);
            let c = b.icmp(IntPred::Slt, v, i, name);
            i = b.select(c, v, i, name);
            b.store(i, at);
        }

        start.elapsed().as_nanos() as f64
    }

    /// Calls of the function itself with llvm-sys.
    fn raw_calls(&self, name: &str) -> f64 {
        self.raw::<Raw>(name, |b, _, p| {
            // SAFETY: the operands have the right types and belong to the function.
            unsafe {
                let func = self.func.as_raw();
                let ty = LLVMGlobalGetValueType(func);
                let mut args = [0, 1, 2].map(|i| LLVMGetParam(func, i));

                for _ in 0..LEN {
                    args[0] = LLVMBuildCall2(b, ty, func, args.as_mut_ptr(), 3, p);
                }
            }
        })
    }

    /// The same with the wrapper.
    fn calls(&self, name: &str) -> f64 {
        let mut b = Builder::new(self.module);
        b.position_at_end(self.func.append_block(""));

        let start = Instant::now();
        let mut args = [0, 1, 2].map(|i| self.func.param(i).unwrap());

        for _ in 0..LEN {
            args[0] = b.call(self.func, &args, name);
        }

        start.elapsed().as_nanos() as f64
    }
}

type Case = (&'static str, fn(&Site<'_>, &str) -> f64);

/// Measures the variants of one workload and prints a table.
fn compare(title: &str, insts: usize, name: &str, cases: &[Case]) {
    let mut times = vec![Vec::with_capacity(SAMPLES); cases.len()];

    // The first samples warm up the caches and the allocator.
    for sample in 0..SAMPLES + SAMPLES / 10 {
        for ((_, run), out) in cases.iter().zip(&mut times) {
            let ctx = Context::new();
            let module = Module::new(&ctx, "m");
            let (i32, ptr) = (ctx.i32(), ctx.ptr(0));
            let func = module.add_func("f", i32.func(&[i32, i32, ptr], false));

            let time = run(
                &Site {
                    ctx: &ctx,
                    module: &module,
                    func,
                },
                name,
            );

            if sample >= SAMPLES / 10 {
                out.push(time / (LEN * insts) as f64);
            }
        }
    }

    println!("\n{title:<28} {:>8} {:>8} {:>9}", "min", "median", "extra");
    let mut base = None;

    for ((label, _), times) in cases.iter().zip(&mut times) {
        times.sort_by(f64::total_cmp);
        let (min, median) = (times[0], times[SAMPLES / 2]);
        let base = *base.get_or_insert(median);

        println!(
            "  {label:<26} {min:>8.1} {median:>8.1} {:>+8.1}%",
            (median / base - 1.0) * 100.0
        );
    }
}

fn main() {
    let arith: &[Case] = &[
        ("llvm-sys", |s, n| s.raw_arith::<Raw>(n)),
        ("+ owner check", |s, n| s.raw_arith::<Owner>(n)),
        ("+ type check", |s, n| s.raw_arith::<Types>(n)),
        ("+ both, 16 cached", |s, n| s.raw_arith::<Cached<16>>(n)),
        ("+ both, 64 cached", |s, n| s.raw_arith::<Cached<64>>(n)),
        ("+ both, 256 cached", |s, n| s.raw_arith::<Cached<256>>(n)),
        ("ollvm", |s, n| s.arith(n)),
    ];

    println!("nanoseconds for each instruction, {SAMPLES} samples");
    compare("arithmetic, unnamed", 6, "", arith);
    compare("arithmetic, named", 6, "value", arith);

    let memory: &[Case] = &[
        ("llvm-sys", |s, n| s.raw_memory(n)),
        ("ollvm", |s, n| s.memory(n)),
    ];
    compare("memory, unnamed", 5, "", memory);
    compare("memory, named", 5, "value", memory);

    let calls: &[Case] = &[
        ("llvm-sys", |s, n| s.raw_calls(n)),
        ("ollvm", |s, n| s.calls(n)),
    ];
    compare("calls, unnamed", 1, "", calls);
}
