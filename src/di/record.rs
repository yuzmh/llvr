//! Variables, labels, locations and their records.

use std::ffi::c_uint;

use llvm_sys::debuginfo::*;
use llvm_sys::prelude::*;

use super::{Bits, Decl, DiBuilder, DiFlags, node};
use crate::block::Block;
use crate::ctx::Context;
use crate::fix::{LLVMDIBuilderCreateLabel, LLVMDIBuilderInsertLabelAtEnd};
use crate::inst::Inst;
use crate::md::{Md, MdKind, TempMd};
use crate::record::Record;
use crate::val::Value;

/// Where a record is inserted.
#[derive(Clone, Copy, Debug)]
pub enum Place<'m> {
    /// Before an instruction.
    Before(Inst<'m>),
    /// At the end of a block, before its terminator if there is one.
    End(Block<'m>),
}

impl Place<'_> {
    /// LLVM would insert after the terminator, where records are lost.
    fn before_terminator(self) -> Self {
        match self {
            Self::End(block) => block.terminator().map_or(self, Self::Before),
            Self::Before(_) => self,
        }
    }
}

/// The options of a global variable.
#[derive(Clone, Copy, Debug, Default)]
pub struct GlobalVar<'a, 'm> {
    /// The mangled name.
    pub linkage_name: &'a str,
    /// Whether the variable is only visible in its unit.
    pub local: bool,
    /// The declaration of the static member that this defines.
    pub member: Option<Md<'m>>,
    /// The alignment in bits, or zero for the natural one.
    pub align: u32,
}

impl<'c> Md<'c> {
    /// Creates a source location in a subprogram or one of its blocks.
    #[track_caller]
    pub fn location(
        ctx: &'c Context,
        line: u32,
        col: u32,
        scope: Md<'c>,
        inlined_at: Option<Md<'c>>,
    ) -> Self {
        scope.expect_ctx(ctx.as_raw());
        assert!(node::is_local(scope), "expected a scope in a subprogram");

        let at = inlined_at.map_or(std::ptr::null_mut(), |md| {
            md.expect_ctx(ctx.as_raw());
            assert!(md.kind() == MdKind::Location, "expected a location");

            md.as_raw()
        });

        // SAFETY: the kinds of the nodes are checked.
        unsafe {
            Self::from_raw(
                LLVMDIBuilderCreateDebugLocation(ctx.as_raw(), line, col, scope.as_raw(), at),
                ctx.as_raw(),
            )
        }
    }
}

/// Variables and labels.
impl<'m> DiBuilder<'m> {
    /// Creates an expression from DWARF operations and their arguments.
    pub fn expr(&self, ops: &[u64]) -> Md<'m> {
        // SAFETY: LLVM only reads the operations.
        self.out(unsafe {
            LLVMDIBuilderCreateExpression(self.raw, ops.as_ptr().cast_mut(), ops.len())
        })
    }

    /// Creates an expression for a constant value.
    pub fn const_expr(&self, v: u64) -> Md<'m> {
        // SAFETY: the builder is valid.
        self.out(unsafe { LLVMDIBuilderCreateConstantValueExpression(self.raw, v) })
    }

    /// Describes a global variable, to attach as `dbg` metadata.
    #[track_caller]
    pub fn global(
        &self,
        decl: Decl<'_, 'm>,
        ty: Md<'m>,
        expr: Md<'m>,
        opts: GlobalVar<'_, 'm>,
    ) -> Md<'m> {
        // SAFETY: the kinds of the nodes are checked, and LLVM copies the names.
        self.out(unsafe {
            LLVMDIBuilderCreateGlobalVariableExpression(
                self.raw,
                self.scope_of(decl.scope),
                decl.name.as_ptr().cast(),
                decl.name.len(),
                opts.linkage_name.as_ptr().cast(),
                opts.linkage_name.len(),
                self.file_of(decl.file),
                decl.line,
                self.type_of(Some(ty)),
                opts.local.into(),
                self.expect(expr, MdKind::Expression),
                self.member_of(opts.member),
                opts.align,
            )
        })
    }

    /// Declares a global variable that is described later.
    #[track_caller]
    pub fn temp_global<'b>(
        &'b self,
        decl: Decl<'_, 'm>,
        ty: Md<'m>,
        opts: GlobalVar<'_, 'm>,
    ) -> TempMd<'b> {
        // SAFETY: the kinds of the nodes are checked, LLVM copies the names, and
        // the result is a temporary node owned by the caller.
        unsafe {
            TempMd::from_md(self.out(LLVMDIBuilderCreateTempGlobalVariableFwdDecl(
                self.raw,
                self.scope_of(decl.scope),
                decl.name.as_ptr().cast(),
                decl.name.len(),
                opts.linkage_name.as_ptr().cast(),
                opts.linkage_name.len(),
                self.file_of(decl.file),
                decl.line,
                self.type_of(Some(ty)),
                opts.local.into(),
                self.member_of(opts.member),
                opts.align,
            )))
        }
    }

    #[track_caller]
    fn member_of(&self, member: Option<Md<'m>>) -> LLVMMetadataRef {
        member.map_or(std::ptr::null_mut(), |md| {
            self.expect(md, MdKind::DerivedType)
        })
    }

    /// Describes a local variable. `keep` preserves it when it is optimized out.
    #[track_caller]
    pub fn local(
        &self,
        decl: Decl<'_, 'm>,
        ty: Md<'m>,
        keep: bool,
        flags: DiFlags,
        align: u32,
    ) -> Md<'m> {
        // SAFETY: the kinds of the nodes are checked, and LLVM copies the name.
        self.out(unsafe {
            LLVMDIBuilderCreateAutoVariable(
                self.raw,
                self.local_scope(decl.scope),
                decl.name.as_ptr().cast(),
                decl.name.len(),
                self.file_of(decl.file),
                decl.line,
                self.type_of(Some(ty)),
                keep.into(),
                flags.0 as LLVMDIFlags,
                align,
            )
        })
    }

    /// Describes a parameter, counted from one.
    #[track_caller]
    pub fn param(
        &self,
        decl: Decl<'_, 'm>,
        idx: u32,
        ty: Md<'m>,
        keep: bool,
        flags: DiFlags,
    ) -> Md<'m> {
        assert!(idx > 0, "parameters are counted from one");

        // SAFETY: the kinds of the nodes are checked, and LLVM copies the name.
        self.out(unsafe {
            LLVMDIBuilderCreateParameterVariable(
                self.raw,
                self.local_scope(decl.scope),
                decl.name.as_ptr().cast(),
                decl.name.len(),
                idx as c_uint,
                self.file_of(decl.file),
                decl.line,
                self.type_of(Some(ty)),
                keep.into(),
                flags.0 as LLVMDIFlags,
            )
        })
    }

    /// Describes a label. `keep` preserves it when it is optimized out.
    #[track_caller]
    pub fn label(&self, decl: Decl<'_, 'm>, keep: bool) -> Md<'m> {
        // SAFETY: the kinds of the nodes are checked, and LLVM copies the name.
        self.out(unsafe {
            LLVMDIBuilderCreateLabel(
                self.raw,
                self.local_scope(decl.scope),
                decl.name.as_ptr().cast(),
                decl.name.len(),
                self.file_of(decl.file),
                decl.line,
                keep.into(),
            )
        })
    }
}

/// Records, which connect code to its description.
impl<'m> DiBuilder<'m> {
    /// Checks a place and returns the function that contains it.
    #[track_caller]
    fn func_at(&self, at: Place<'m>) -> LLVMValueRef {
        let block = match at {
            Place::Before(inst) => inst.block().expect("the instruction is detached"),
            Place::End(block) => block,
        };
        let func = block.func().expect("the block belongs to no function");
        assert!(
            func.raw_module() == self.module,
            "the function belongs to another module"
        );

        func.as_raw()
    }

    #[track_caller]
    fn expect_record(&self, at: Place<'m>, v: Value<'m>, var: Md<'m>, expr: Md<'m>, loc: Md<'m>) {
        let func = self.func_at(at);
        assert!(
            v.usable_in(func, self.module),
            "`{v}` belongs to another function or module"
        );

        self.expect(var, MdKind::LocalVariable);
        self.expect(expr, MdKind::Expression);
        self.expect(loc, MdKind::Location);
    }

    fn record(&self, raw: LLVMDbgRecordRef) -> Record<'m> {
        // SAFETY: LLVM returns a record of this context.
        unsafe { Record::from_raw(raw, self.ctx) }
    }

    /// Records the address at which a variable is stored.
    #[track_caller]
    pub fn declare(
        &self,
        at: Place<'m>,
        addr: Value<'m>,
        var: Md<'m>,
        expr: Md<'m>,
        loc: Md<'m>,
    ) -> Record<'m> {
        self.expect_record(at, addr, var, expr, loc);
        let (addr, var) = (addr.as_raw(), var.as_raw());
        let (expr, loc) = (expr.as_raw(), loc.as_raw());

        // SAFETY: the value, the place and the kinds of the nodes are checked.
        self.record(unsafe {
            match at.before_terminator() {
                Place::Before(inst) => LLVMDIBuilderInsertDeclareRecordBefore(
                    self.raw,
                    addr,
                    var,
                    expr,
                    loc,
                    inst.as_raw(),
                ),
                Place::End(block) => LLVMDIBuilderInsertDeclareRecordAtEnd(
                    self.raw,
                    addr,
                    var,
                    expr,
                    loc,
                    block.as_raw(),
                ),
            }
        })
    }

    /// Records that a variable has a new value.
    #[track_caller]
    pub fn assign(
        &self,
        at: Place<'m>,
        v: Value<'m>,
        var: Md<'m>,
        expr: Md<'m>,
        loc: Md<'m>,
    ) -> Record<'m> {
        self.expect_record(at, v, var, expr, loc);
        let (v, var) = (v.as_raw(), var.as_raw());
        let (expr, loc) = (expr.as_raw(), loc.as_raw());

        // SAFETY: the value, the place and the kinds of the nodes are checked.
        self.record(unsafe {
            match at.before_terminator() {
                Place::Before(inst) => LLVMDIBuilderInsertDbgValueRecordBefore(
                    self.raw,
                    v,
                    var,
                    expr,
                    loc,
                    inst.as_raw(),
                ),
                Place::End(block) => LLVMDIBuilderInsertDbgValueRecordAtEnd(
                    self.raw,
                    v,
                    var,
                    expr,
                    loc,
                    block.as_raw(),
                ),
            }
        })
    }

    /// Records the position of a label.
    #[track_caller]
    pub fn place_label(&self, at: Place<'m>, label: Md<'m>, loc: Md<'m>) -> Record<'m> {
        self.func_at(at);
        let label = self.expect(label, MdKind::Label);
        let loc = self.expect(loc, MdKind::Location);

        // SAFETY: the place and the kinds of the nodes are checked.
        self.record(unsafe {
            match at.before_terminator() {
                Place::Before(inst) => {
                    LLVMDIBuilderInsertLabelBefore(self.raw, label, loc, inst.as_raw())
                }
                Place::End(block) => {
                    LLVMDIBuilderInsertLabelAtEnd(self.raw, label, loc, block.as_raw())
                }
            }
        })
    }
}

impl Bits {
    /// A size with the natural alignment.
    pub fn new(size: u64) -> Self {
        Self { size, align: 0 }
    }
}
