//! COMDAT groups.

use std::fmt;
use std::marker::PhantomData;

use llvm_sys::comdat::*;
use llvm_sys::prelude::*;

use crate::error::with_cstr;
use crate::func::Function;
use crate::global::Global;
use crate::module::Module;
use crate::val::Value;

mirror! {
    /// How a linker resolves duplicate groups.
    ComdatKind = LLVMComdatSelectionKind {
        Any = LLVMAnyComdatSelectionKind,
        ExactMatch = LLVMExactMatchComdatSelectionKind,
        Largest = LLVMLargestComdatSelectionKind,
        NoDuplicates = LLVMNoDuplicatesComdatSelectionKind,
        SameSize = LLVMSameSizeComdatSelectionKind,
    }
}

/// A group of symbols that a linker keeps or discards together.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Comdat<'m> {
    raw: LLVMComdatRef,
    module: LLVMModuleRef,
    life: PhantomData<Value<'m>>,
}

impl Comdat<'_> {
    /// Returns the raw group.
    pub fn as_raw(self) -> LLVMComdatRef {
        self.raw
    }

    /// Returns how duplicates are resolved.
    pub fn kind(self) -> ComdatKind {
        // SAFETY: the group is valid.
        unsafe { LLVMGetComdatSelectionKind(self.raw).into() }
    }

    /// Sets how duplicates are resolved.
    pub fn set_kind(self, kind: ComdatKind) {
        // SAFETY: the group is valid.
        unsafe { LLVMSetComdatSelectionKind(self.raw, kind.into()) }
    }
}

impl fmt::Debug for Comdat<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Comdat({:p}, {:?})", self.raw, self.kind())
    }
}

impl Module<'_> {
    /// Returns the COMDAT group with a name, creating it if needed.
    pub fn comdat(&self, name: &str) -> Comdat<'_> {
        // SAFETY: the module is valid.
        let raw = with_cstr(name, |p| unsafe { LLVMGetOrInsertComdat(self.as_raw(), p) });

        Comdat {
            raw,
            module: self.as_raw(),
            life: PhantomData,
        }
    }
}

macro_rules! members {
    ($($name:ident)*) => {
        $(
            impl<'m> $name<'m> {
                /// Returns the COMDAT group.
                pub fn comdat(self) -> Option<Comdat<'m>> {
                    // SAFETY: the result is null if there is no group.
                    let raw = unsafe { LLVMGetComdat(self.as_raw()) };

                    (!raw.is_null()).then_some(Comdat {
                        raw,
                        module: self.raw_module(),
                        life: PhantomData,
                    })
                }

                /// Moves the symbol to a COMDAT group, or removes it from one.
                #[track_caller]
                pub fn set_comdat(self, comdat: Option<Comdat<'m>>) {
                    let raw = comdat.map_or(std::ptr::null_mut(), |c| {
                        assert!(
                            c.module == self.raw_module(),
                            "the group belongs to another module"
                        );

                        c.raw
                    });

                    // SAFETY: the group is null or belongs to the module.
                    unsafe { LLVMSetComdat(self.as_raw(), raw) }
                }
            }
        )*
    };
}

members!(Function Global);
