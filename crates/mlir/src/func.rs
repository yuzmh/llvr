//! Functions: the dialect `func`.

use crate::{Attr, Builder, Op, Type, Value, sys::*};

/// A function with a body, whose arguments are the inputs. It ends with [`ret`].
pub fn func<'m>(b: &Builder<'m>, name: &str, inputs: &[Type<'m>], results: &[Type<'m>]) -> Op<'m> {
    let op = head(b, name, inputs, results).build();
    op.region(0).add_block(inputs, b.loc());

    op
}

/// A function that is defined elsewhere.
pub fn declare<'m>(
    b: &Builder<'m>,
    name: &str,
    inputs: &[Type<'m>],
    results: &[Type<'m>],
) -> Op<'m> {
    head(b, name, inputs, results)
        .attr("sym_visibility", b.ctx().str("private"))
        .build()
}

fn head<'a, 'm>(
    b: &'a Builder<'m>,
    name: &str,
    inputs: &[Type<'m>],
    results: &[Type<'m>],
) -> crate::OpBuilder<'a, 'm> {
    let ctx = b.ctx();

    b.op("func.func")
        .attr("sym_name", ctx.str(name))
        .attr("function_type", ctx.func(inputs, results).attr())
        .regions(1)
}

/// Sets an attribute of an argument, such as `llvm.noalias`.
///
/// # Panics
///
/// Panics if the operation is not `func.func`, or has no such argument.
#[track_caller]
pub fn set_arg_attr<'m>(func: Op<'m>, pos: usize, name: &str, attr: Attr<'m>) {
    assert!(func.name() == "func.func", "`{}`", func.name());

    let ty = func.attr("function_type").and_then(Attr::as_type);
    let count = ty.map_or(0, |ty| ty.inputs().len());
    assert!(pos < count, "argument {pos} of {count}");

    // SAFETY: the operation is a function, and has the argument.
    unsafe {
        mlirFuncSetArgAttr(
            func.as_raw(),
            pos as isize,
            MlirStringRef::new(name),
            attr.as_raw(),
        );
    }
}

/// Calls the function with a name.
pub fn call<'m>(b: &Builder<'m>, name: &str, args: &[Value<'m>], results: &[Type<'m>]) -> Op<'m> {
    b.op("func.call")
        .attr("callee", b.ctx().symbol(name))
        .operands(args)
        .results(results)
        .build()
}

/// Returns from a function.
pub fn ret<'m>(b: &Builder<'m>, values: &[Value<'m>]) -> Op<'m> {
    b.op("func.return").operands(values).build()
}
