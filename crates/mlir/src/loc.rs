//! Locations.

use crate::{Context, sys::*};

handle! {
    /// The place in a source that an operation comes from.
    ///
    /// Passes keep it, errors name it, and the translation to LLVM makes debug
    /// locations of it.
    Loc, MlirLocation
}
print!(Loc, mlirLocationPrint);

impl Context {
    /// The location of what has no source.
    pub fn unknown(&self) -> Loc<'_> {
        // SAFETY: the context is valid.
        unsafe { Loc::from_raw(mlirLocationUnknownGet(self.as_raw())) }
    }

    /// A place in a file.
    pub fn loc(&self, file: &str, line: u32, col: u32) -> Loc<'_> {
        let file = MlirStringRef::new(file);

        // SAFETY: MLIR copies the name.
        unsafe { Loc::from_raw(mlirLocationFileLineColGet(self.as_raw(), file, line, col)) }
    }

    /// The location of what was made of several.
    pub fn fused<'c>(&'c self, locs: &[Loc<'c>]) -> Loc<'c> {
        // SAFETY: handles are their raw pointers. A null attribute means none.
        unsafe {
            Loc::from_raw(mlirLocationFusedGet(
                self.as_raw(),
                locs.len() as isize,
                locs.as_ptr().cast(),
                mlirAttributeGetNull(),
            ))
        }
    }
}

impl<'c> Loc<'c> {
    /// Gives the place a name, such as that of a variable.
    pub fn named(self, name: &str) -> Self {
        let name = MlirStringRef::new(name);

        // SAFETY: MLIR copies the name.
        unsafe {
            Self::from_raw(mlirLocationNameGet(
                mlirLocationGetContext(self.raw),
                name,
                self.raw,
            ))
        }
    }

    /// The place in an inlined function, and the call of it.
    pub fn inlined(self, caller: Loc<'c>) -> Self {
        // SAFETY: both locations are valid.
        unsafe { Self::from_raw(mlirLocationCallSiteGet(self.raw, caller.raw)) }
    }

    /// Reports whether nothing is known.
    pub fn is_unknown(self) -> bool {
        // SAFETY: the location is valid.
        unsafe { mlirLocationIsAUnknown(self.raw) }
    }
}
