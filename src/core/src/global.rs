//! Global variables, aliases and indirect functions.

use std::ffi::c_int;

use llvm_sys::{core::*, prelude::*};

use crate::{
    error::{ctext, with_cstr},
    func::Function,
    kind::{DllStorage, Linkage, ThreadLocal, UnnamedAddr, ValueKind, Visibility},
    ty::Type,
    val::Value,
};

refine! {
    /// A global variable.
    Global, "global variable", |v| v.kind() == ValueKind::GlobalVariable
}

refine! {
    /// A global alias.
    Alias, "global alias", |v| v.kind() == ValueKind::GlobalAlias
}

refine! {
    /// An indirect function, resolved when the program is loaded.
    IFunc, "indirect function", |v| v.kind() == ValueKind::GlobalIFunc
}

list! {
    /// Iterates over the global variables of a module.
    Globals -> Global, LLVMValueRef, LLVMGetNextGlobal, LLVMGetPreviousGlobal
}

list! {
    /// Iterates over the aliases of a module.
    Aliases -> Alias, LLVMValueRef, LLVMGetNextGlobalAlias, LLVMGetPreviousGlobalAlias
}

list! {
    /// Iterates over the indirect functions of a module.
    IFuncs -> IFunc, LLVMValueRef, LLVMGetNextGlobalIFunc, LLVMGetPreviousGlobalIFunc
}

/// Asserts that a value is a constant that may be used by a module.
#[track_caller]
pub fn expect_module(v: Value<'_>, module: LLVMModuleRef) {
    // SAFETY: callers pass the module of a valid handle.
    let usable = unsafe { v.usable_in(std::ptr::null_mut(), module) };
    assert!(
        v.is_const() && usable,
        "`{v}` is not a constant of this module"
    );
}

/// Properties shared by functions, variables, aliases and indirect functions.
macro_rules! symbol {
    ($($name:ident)*) => {
        $(
            impl<'m> $name<'m> {
                /// Returns the raw module that contains the symbol.
                pub fn raw_module(self) -> LLVMModuleRef {
                    // SAFETY: this is a global value.
                    unsafe { LLVMGetGlobalParent(self.as_raw()) }
                }

                /// Returns the type of the symbol's value, not of its address.
                pub fn value_type(self) -> Type<'m> {
                    // SAFETY: this is a global value.
                    unsafe { Type::from_raw(LLVMGlobalGetValueType(self.as_raw())) }
                }

                /// Reports whether the symbol has no definition here.
                pub fn is_decl(self) -> bool {
                    // SAFETY: this is a global value.
                    unsafe { LLVMIsDeclaration(self.as_raw()) != 0 }
                }

                /// Returns the linkage.
                pub fn linkage(self) -> Linkage {
                    // SAFETY: this is a global value.
                    unsafe { LLVMGetLinkage(self.as_raw()).into() }
                }

                /// Sets the linkage.
                pub fn set_linkage(self, linkage: Linkage) {
                    // SAFETY: this is a global value.
                    unsafe { LLVMSetLinkage(self.as_raw(), linkage.into()) }
                }

                /// Returns the visibility.
                pub fn visibility(self) -> Visibility {
                    // SAFETY: this is a global value.
                    unsafe { LLVMGetVisibility(self.as_raw()).into() }
                }

                /// Sets the visibility.
                #[track_caller]
                pub fn set_visibility(self, visibility: Visibility) {
                    assert!(
                        visibility == Visibility::Default
                            || !matches!(
                                self.linkage(),
                                Linkage::Internal | Linkage::Private
                            ),
                        "local symbols have default visibility"
                    );

                    // SAFETY: the visibility is allowed by the linkage.
                    unsafe { LLVMSetVisibility(self.as_raw(), visibility.into()) }
                }

                /// Returns the DLL storage class.
                pub fn dll_storage(self) -> DllStorage {
                    // SAFETY: this is a global value.
                    unsafe { LLVMGetDLLStorageClass(self.as_raw()).into() }
                }

                /// Sets the DLL storage class.
                pub fn set_dll_storage(self, class: DllStorage) {
                    // SAFETY: this is a global value.
                    unsafe { LLVMSetDLLStorageClass(self.as_raw(), class.into()) }
                }

                /// Returns whether the address is significant.
                pub fn unnamed_addr(self) -> UnnamedAddr {
                    // SAFETY: this is a global value.
                    unsafe { LLVMGetUnnamedAddress(self.as_raw()).into() }
                }

                /// Sets whether the address is significant.
                pub fn set_unnamed_addr(self, addr: UnnamedAddr) {
                    // SAFETY: this is a global value.
                    unsafe { LLVMSetUnnamedAddress(self.as_raw(), addr.into()) }
                }
            }
        )*
    };
}

symbol!(Function Global Alias IFunc);

/// Properties shared by functions and variables.
macro_rules! object {
    ($($name:ident)*) => {
        $(
            impl<'m> $name<'m> {
                /// Returns the section, which is empty by default.
                pub fn section(self) -> &'m str {
                    // SAFETY: section names are owned by the context.
                    unsafe { ctext(LLVMGetSection(self.as_raw())) }
                }

                /// Sets the section.
                pub fn set_section(self, name: &str) {
                    // SAFETY: LLVM copies the name.
                    with_cstr(name, |p| unsafe { LLVMSetSection(self.as_raw(), p) })
                }

                /// Returns the alignment in bytes, or zero if unspecified.
                pub fn align(self) -> u32 {
                    // SAFETY: this is a global object.
                    unsafe { LLVMGetAlignment(self.as_raw()) }
                }

                /// Sets the alignment in bytes.
                #[track_caller]
                pub fn set_align(self, bytes: u32) {
                    assert!(bytes.is_power_of_two(), "invalid alignment {bytes}");

                    // SAFETY: the alignment is a power of two.
                    unsafe { LLVMSetAlignment(self.as_raw(), bytes) }
                }
            }
        )*
    };
}

object!(Function Global);

impl<'m> Global<'m> {
    /// Returns the initializer.
    pub fn init(self) -> Option<Value<'m>> {
        // SAFETY: the result is null for declarations.
        unsafe { Value::wrap(LLVMGetInitializer(self.as_raw())) }
    }

    /// Sets the initializer, or removes it.
    #[track_caller]
    pub fn set_init(self, v: Option<Value<'m>>) {
        if let Some(v) = v {
            expect_module(v, self.raw_module());
            assert!(
                v.ty() == self.value_type(),
                "expected `{}`, got `{}`",
                self.value_type(),
                v.ty()
            );
        }

        let raw = v.map_or(std::ptr::null_mut(), Value::as_raw);

        // SAFETY: the initializer is a constant of the right type, or null.
        unsafe { LLVMSetInitializer(self.as_raw(), raw) }
    }

    /// Reports whether the contents never change.
    pub fn is_constant(self) -> bool {
        // SAFETY: this is a global variable.
        unsafe { LLVMIsGlobalConstant(self.as_raw()) != 0 }
    }

    /// Declares whether the contents never change.
    pub fn set_constant(self, on: bool) {
        // SAFETY: this is a global variable.
        unsafe { LLVMSetGlobalConstant(self.as_raw(), on as c_int) }
    }

    /// Returns the thread-local storage model.
    pub fn thread_local(self) -> ThreadLocal {
        // SAFETY: this is a global variable.
        unsafe { LLVMGetThreadLocalMode(self.as_raw()).into() }
    }

    /// Sets the thread-local storage model.
    pub fn set_thread_local(self, mode: ThreadLocal) {
        // SAFETY: this is a global variable.
        unsafe { LLVMSetThreadLocalMode(self.as_raw(), mode.into()) }
    }

    /// Reports whether something outside the module may initialize the variable.
    pub fn is_extern_init(self) -> bool {
        // SAFETY: this is a global variable.
        unsafe { LLVMIsExternallyInitialized(self.as_raw()) != 0 }
    }

    /// Declares whether something outside the module may initialize the variable.
    pub fn set_extern_init(self, on: bool) {
        // SAFETY: this is a global variable.
        unsafe { LLVMSetExternallyInitialized(self.as_raw(), on as c_int) }
    }

    /// Deletes the variable.
    ///
    /// # Safety
    ///
    /// The variable must have no remaining uses, and no handle to it may be
    /// used afterwards.
    pub unsafe fn delete(self) {
        crate::builder::invalidate();

        // SAFETY: guaranteed by the caller.
        unsafe { LLVMDeleteGlobal(self.as_raw()) }
    }
}

impl<'m> Alias<'m> {
    /// Returns the aliased constant.
    pub fn target(self) -> Value<'m> {
        // SAFETY: this is an alias.
        unsafe { Value::from_raw(LLVMAliasGetAliasee(self.as_raw())) }
    }

    /// Sets the aliased constant.
    #[track_caller]
    pub fn set_target(self, v: Value<'m>) {
        expect_module(v, self.raw_module());
        assert!(v.ty() == self.ty(), "the aliasee has another type");

        // SAFETY: the aliasee is a constant of the right type.
        unsafe { LLVMAliasSetAliasee(self.as_raw(), v.as_raw()) }
    }
}

impl<'m> IFunc<'m> {
    /// Returns the resolver.
    pub fn resolver(self) -> Option<Value<'m>> {
        // SAFETY: this is an indirect function.
        unsafe { Value::wrap(LLVMGetGlobalIFuncResolver(self.as_raw())) }
    }

    /// Sets the resolver.
    #[track_caller]
    pub fn set_resolver(self, v: Value<'m>) {
        expect_module(v, self.raw_module());

        // SAFETY: the resolver is a constant of this module.
        unsafe { LLVMSetGlobalIFuncResolver(self.as_raw(), v.as_raw()) }
    }

    /// Detaches the indirect function from its module without deleting it.
    ///
    /// # Safety
    ///
    /// The function must not be used while detached; it leaks.
    pub unsafe fn detach(self) {
        crate::builder::invalidate();

        // SAFETY: guaranteed by the caller.
        unsafe { LLVMRemoveGlobalIFunc(self.as_raw()) }
    }

    /// Deletes the indirect function.
    ///
    /// # Safety
    ///
    /// The function must have no remaining uses, and no handle to it may be
    /// used afterwards.
    pub unsafe fn delete(self) {
        crate::builder::invalidate();

        // SAFETY: guaranteed by the caller.
        unsafe { LLVMEraseGlobalIFunc(self.as_raw()) }
    }
}
