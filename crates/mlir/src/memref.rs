//! Memory with a shape: the dialect `memref`.

use crate::{Builder, DYNAMIC, Op, Type, Value};

/// Reads an element.
///
/// # Panics
///
/// Panics if `mem` is no memory.
#[track_caller]
pub fn load<'m>(b: &Builder<'m>, mem: Value<'m>, at: &[Value<'m>]) -> Value<'m> {
    let elem = mem.ty().elem().expect("the operand is memory");

    b.op("memref.load")
        .operands(&[mem])
        .operands(at)
        .results(&[elem])
        .build()
        .result(0)
}

/// Writes an element.
pub fn store<'m>(b: &Builder<'m>, value: Value<'m>, mem: Value<'m>, at: &[Value<'m>]) -> Op<'m> {
    b.op("memref.store")
        .operands(&[value, mem])
        .operands(at)
        .build()
}

/// Memory of a function, which is free when it returns. `sizes` are those of the
/// dynamic dimensions.
///
/// # Panics
///
/// Panics if their number is wrong.
#[track_caller]
pub fn alloca<'m>(b: &Builder<'m>, ty: Type<'m>, sizes: &[Value<'m>]) -> Value<'m> {
    create(b, "memref.alloca", ty, sizes)
}

/// Memory that is there until [`dealloc`]. `sizes` are those of the dynamic dimensions.
///
/// # Panics
///
/// Panics if their number is wrong.
#[track_caller]
pub fn alloc<'m>(b: &Builder<'m>, ty: Type<'m>, sizes: &[Value<'m>]) -> Value<'m> {
    create(b, "memref.alloc", ty, sizes)
}

#[track_caller]
fn create<'m>(b: &Builder<'m>, name: &str, ty: Type<'m>, sizes: &[Value<'m>]) -> Value<'m> {
    let count = ty.dims().filter(|d| *d == DYNAMIC).count();
    assert!(sizes.len() == count, "`{ty}` needs {count} sizes");

    b.op(name)
        .operands(sizes)
        .attr("operandSegmentSizes", b.ctx().i32s(&[count as i32, 0]))
        .results(&[ty])
        .build()
        .result(0)
}

/// Frees memory of [`alloc`].
pub fn dealloc<'m>(b: &Builder<'m>, mem: Value<'m>) -> Op<'m> {
    b.op("memref.dealloc").operands(&[mem]).build()
}

/// The size of a dimension.
pub fn dim<'m>(b: &Builder<'m>, mem: Value<'m>, pos: Value<'m>) -> Value<'m> {
    b.op("memref.dim")
        .operands(&[mem, pos])
        .results(&[b.ctx().index()])
        .build()
        .result(0)
}
