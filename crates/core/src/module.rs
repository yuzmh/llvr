//! Modules.

use std::{fmt, marker::PhantomData, path::Path};

use llvm_sys::{core::*, prelude::*};

use crate::{
    ctx::Context,
    error::{Message, Result, ctext, fail, text, with_cstr},
    func::{Function, Functions},
    global::{Alias, Aliases, Global, Globals, IFunc, IFuncs, expect_module},
    kind::TypeKind,
    ty::Type,
    val::Value,
};

/// A unit of IR: functions, global variables and metadata.
///
/// Handles to the contents borrow the module. Building IR takes `&self`, since
/// adding never invalidates a handle. Whatever may delete IR, such as running
/// passes or linking, takes `&mut self` or `self` and so ends every borrow.
///
/// `Display` writes textual IR.
///
/// ```
/// use llvr_core::{Context, Module};
///
/// let ctx = Context::new();
/// let module = Module::new(&ctx, "m");
/// module.add_func("f", ctx.void().func(&[ctx.i32()], false));
///
/// assert!(module.to_string().contains("declare void @f(i32)"));
/// assert_eq!(module.funcs().count(), 1);
/// ```
pub struct Module<'c> {
    raw: LLVMModuleRef,
    life: PhantomData<&'c Context>,
}

impl<'c> Module<'c> {
    /// Creates an empty module.
    pub fn new(ctx: &'c Context, name: &str) -> Self {
        // SAFETY: the context outlives the module.
        with_cstr(name, |p| unsafe {
            Self::from_raw(LLVMModuleCreateWithNameInContext(p, ctx.as_raw()))
        })
    }

    /// Takes ownership of a raw module.
    ///
    /// # Contract
    ///
    /// `raw` must be a valid module that nothing else disposes, and its context
    /// must outlive the inferred lifetime.
    pub fn from_raw(raw: LLVMModuleRef) -> Self {
        Self {
            raw,
            life: PhantomData,
        }
    }

    /// Releases ownership of the raw module.
    pub fn into_raw(self) -> LLVMModuleRef {
        let raw = self.raw;
        std::mem::forget(self);

        raw
    }

    /// Returns the raw module.
    pub fn as_raw(&self) -> LLVMModuleRef {
        self.raw
    }

    /// Returns the raw context.
    pub fn raw_ctx(&self) -> LLVMContextRef {
        // SAFETY: the module is valid.
        unsafe { LLVMGetModuleContext(self.raw) }
    }

    /// Returns the identifier.
    pub fn name(&self) -> &str {
        let mut len = 0;

        // SAFETY: the string is owned by the module, and changing it requires
        // a mutable borrow.
        unsafe { text(LLVMGetModuleIdentifier(self.raw, &mut len), len) }
    }

    /// Sets the identifier.
    pub fn set_name(&mut self, name: &str) {
        // SAFETY: the pointer and length describe `name`.
        unsafe { LLVMSetModuleIdentifier(self.raw, name.as_ptr().cast(), name.len()) }
    }

    /// Returns the name of the source file.
    pub fn source(&self) -> &str {
        let mut len = 0;

        // SAFETY: as for `name`.
        unsafe { text(LLVMGetSourceFileName(self.raw, &mut len), len) }
    }

    /// Sets the name of the source file.
    pub fn set_source(&mut self, name: &str) {
        // SAFETY: the pointer and length describe `name`.
        unsafe { LLVMSetSourceFileName(self.raw, name.as_ptr().cast(), name.len()) }
    }

    /// Returns the data layout string.
    pub fn layout(&self) -> &str {
        // SAFETY: as for `name`.
        unsafe { ctext(LLVMGetDataLayoutStr(self.raw)) }
    }

    /// Returns the target triple.
    pub fn triple(&self) -> &str {
        // SAFETY: as for `name`.
        unsafe { ctext(LLVMGetTarget(self.raw)) }
    }

    /// Sets the target triple.
    pub fn set_triple(&mut self, triple: &str) {
        // SAFETY: LLVM copies the string.
        with_cstr(triple, |p| unsafe { LLVMSetTarget(self.raw, p) })
    }

    /// Returns the module-level assembly.
    pub fn asm(&self) -> &str {
        let mut len = 0;

        // SAFETY: as for `name`.
        unsafe { text(LLVMGetModuleInlineAsm(self.raw, &mut len), len) }
    }

    /// Replaces the module-level assembly.
    pub fn set_asm(&mut self, code: &str) {
        // SAFETY: the pointer and length describe `code`.
        unsafe { LLVMSetModuleInlineAsm2(self.raw, code.as_ptr().cast(), code.len()) }
    }

    /// Appends module-level assembly.
    pub fn append_asm(&mut self, code: &str) {
        // SAFETY: the pointer and length describe `code`.
        unsafe { LLVMAppendModuleInlineAsm(self.raw, code.as_ptr().cast(), code.len()) }
    }

    /// Prints the module to stderr.
    pub fn dump(&self) {
        // SAFETY: the module is valid.
        unsafe { LLVMDumpModule(self.raw) }
    }

    /// Writes textual IR to a file.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be written.
    pub fn write_ir(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref().to_string_lossy();
        let mut msg = std::ptr::null_mut();

        // SAFETY: the message is owned on failure.
        with_cstr(&path, |p| unsafe {
            if LLVMPrintModuleToFile(self.raw, p, &mut msg) != 0 {
                return Err(fail(msg));
            }

            Ok(())
        })
    }
}

/// Functions and globals.
impl<'c> Module<'c> {
    /// Adds a function. LLVM renames it if the name is taken.
    #[track_caller]
    pub fn add_func<'m>(&'m self, name: &str, ty: Type<'c>) -> Function<'m> {
        self.expect_func(ty);

        // SAFETY: the type is a function type of this context.
        with_cstr(name, |p| unsafe {
            Function::from_raw(LLVMAddFunction(self.raw, p, ty.as_raw()))
        })
    }

    #[track_caller]
    fn expect_func(&self, ty: Type<'c>) {
        assert!(
            ty.kind() == TypeKind::Function,
            "`{ty}` is not a function type"
        );
        ty.expect_ctx(self.raw_ctx());
    }

    #[track_caller]
    fn expect_data(&self, ty: Type<'c>) {
        ty.expect_elem(self.raw_ctx());
    }

    /// Returns the function with a name, adding it if needed.
    ///
    /// # Errors
    ///
    /// Fails if the name belongs to another kind of symbol.
    #[track_caller]
    pub fn ensure_func<'m>(&'m self, name: &str, ty: Type<'c>) -> Result<Function<'m>> {
        self.expect_func(ty);

        // SAFETY: the type is a function type of this context.
        let v = unsafe {
            Value::from_raw(LLVMGetOrInsertFunction(
                self.raw,
                name.as_ptr().cast(),
                name.len(),
                ty.as_raw(),
            ))
        };

        v.try_into()
    }

    /// Looks up a function.
    pub fn func(&self, name: &str) -> Option<Function<'_>> {
        // SAFETY: the pointer and length describe `name`.
        unsafe {
            Function::wrap(LLVMGetNamedFunctionWithLength(
                self.raw,
                name.as_ptr().cast(),
                name.len(),
            ))
        }
    }

    /// Iterates over the functions, including declarations.
    pub fn funcs(&self) -> Functions<'_> {
        // SAFETY: both ends are null if there are no functions.
        unsafe {
            Functions::new(
                LLVMGetFirstFunction(self.raw),
                LLVMGetLastFunction(self.raw),
            )
        }
    }

    /// Adds a global variable in an address space.
    #[track_caller]
    pub fn add_global<'m>(&'m self, name: &str, ty: Type<'c>, space: u32) -> Global<'m> {
        self.expect_data(ty);

        // SAFETY: the type is valid for a variable.
        with_cstr(name, |p| unsafe {
            Global::from_raw(LLVMAddGlobalInAddressSpace(self.raw, ty.as_raw(), p, space))
        })
    }

    /// Looks up a global variable.
    pub fn global(&self, name: &str) -> Option<Global<'_>> {
        // SAFETY: the pointer and length describe `name`.
        unsafe {
            Global::wrap(LLVMGetNamedGlobalWithLength(
                self.raw,
                name.as_ptr().cast(),
                name.len(),
            ))
        }
    }

    /// Iterates over the global variables.
    pub fn globals(&self) -> Globals<'_> {
        // SAFETY: both ends are null if there are no variables.
        unsafe { Globals::new(LLVMGetFirstGlobal(self.raw), LLVMGetLastGlobal(self.raw)) }
    }

    /// Adds an alias of a constant address.
    #[track_caller]
    pub fn add_alias<'m>(&'m self, name: &str, ty: Type<'c>, target: Value<'m>) -> Alias<'m> {
        expect_module(target, self.raw);
        assert!(target.ty().is_ptr(), "the aliasee must be a pointer");
        ty.expect_ctx(self.raw_ctx());

        // SAFETY: the target is a constant pointer of this module.
        with_cstr(name, |p| unsafe {
            Alias::from_raw(LLVMAddAlias2(
                self.raw,
                ty.as_raw(),
                target.ty().space(),
                target.as_raw(),
                p,
            ))
        })
    }

    /// Looks up an alias.
    pub fn alias(&self, name: &str) -> Option<Alias<'_>> {
        // SAFETY: the pointer and length describe `name`.
        unsafe {
            Alias::wrap(LLVMGetNamedGlobalAlias(
                self.raw,
                name.as_ptr().cast(),
                name.len(),
            ))
        }
    }

    /// Iterates over the aliases.
    pub fn aliases(&self) -> Aliases<'_> {
        // SAFETY: both ends are null if there are no aliases.
        unsafe {
            Aliases::new(
                LLVMGetFirstGlobalAlias(self.raw),
                LLVMGetLastGlobalAlias(self.raw),
            )
        }
    }

    /// Adds an indirect function.
    #[track_caller]
    pub fn add_ifunc<'m>(
        &'m self,
        name: &str,
        ty: Type<'c>,
        space: u32,
        resolver: Function<'m>,
    ) -> IFunc<'m> {
        self.expect_func(ty);
        expect_module(*resolver, self.raw);

        // SAFETY: the type and resolver are valid.
        unsafe {
            IFunc::from_raw(LLVMAddGlobalIFunc(
                self.raw,
                name.as_ptr().cast(),
                name.len(),
                ty.as_raw(),
                space,
                resolver.as_raw(),
            ))
        }
    }

    /// Looks up an indirect function.
    pub fn ifunc(&self, name: &str) -> Option<IFunc<'_>> {
        // SAFETY: the pointer and length describe `name`.
        unsafe {
            IFunc::wrap(LLVMGetNamedGlobalIFunc(
                self.raw,
                name.as_ptr().cast(),
                name.len(),
            ))
        }
    }

    /// Iterates over the indirect functions.
    pub fn ifuncs(&self) -> IFuncs<'_> {
        // SAFETY: both ends are null if there are no indirect functions.
        unsafe {
            IFuncs::new(
                LLVMGetFirstGlobalIFunc(self.raw),
                LLVMGetLastGlobalIFunc(self.raw),
            )
        }
    }
}

impl Clone for Module<'_> {
    /// Copies the module within its context.
    fn clone(&self) -> Self {
        // SAFETY: the module is valid and the copy is owned.
        unsafe { Self::from_raw(LLVMCloneModule(self.raw)) }
    }
}

impl Drop for Module<'_> {
    fn drop(&mut self) {
        // SAFETY: the module is owned, and every borrower is gone.
        unsafe { LLVMDisposeModule(self.raw) }
    }
}

impl fmt::Display for Module<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // SAFETY: the module is valid and the string is owned.
        f.write_str(&unsafe { Message::from_raw(LLVMPrintModuleToString(self.raw)) })
    }
}

impl fmt::Debug for Module<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Module({:?})", self.name())
    }
}
