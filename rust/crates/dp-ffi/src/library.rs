//! Loads libraries while the engine runs, so that it also works without them.

use core::ffi::{c_char, c_void};
use core::ptr;

/// `dllfunction_t`: a function to look for in a library, and where to store it.
#[repr(C)]
pub(crate) struct LibraryFunction {
    pub(crate) name: *const c_char,
    pub(crate) place: *mut *mut c_void,
}

impl LibraryFunction {
    /// The end of a list.
    pub(crate) const END: Self = Self {
        name: ptr::null(),
        place: ptr::null_mut(),
    };
}

unsafe extern "C" {
    /// Loads a library, which can have several names. Both lists end with null. Returns
    /// whether it was found and has all of the functions. If not, they are set to null.
    pub(crate) fn Sys_LoadDependency(
        names: *mut *const c_char,
        handle: *mut *mut c_void,
        functions: *const LibraryFunction,
    ) -> bool;
    /// Closes a library, unless that is null, and sets it to null.
    pub(crate) fn Sys_FreeLibrary(handle: *mut *mut c_void);
}

/// Loads a library, see [`Sys_LoadDependency`].
///
/// # Safety
///
/// As for [`Sys_LoadDependency`].
#[cfg(any(feature = "cap_ogg", feature = "snd_xmp"))]
pub(crate) unsafe fn load(
    names: &[*const c_char],
    handle: *mut *mut c_void,
    symbols: impl AsRef<[LibraryFunction]>,
) -> bool {
    // SAFETY: the caller guarantees this. The engine only reads the names.
    unsafe { Sys_LoadDependency(names.as_ptr().cast_mut(), handle, symbols.as_ref().as_ptr()) }
}

/// Declares what is needed from one or more libraries, with the names there. Each one is
/// either `(fn(...) -> ...)` or `(data ...)`, a variable. `Loaded` is what the engine finds,
/// and `Library` has everything. The size of all of these is that of a pointer.
#[cfg(any(feature = "cap_ogg", feature = "snd_xmp"))]
macro_rules! symbols {
    ($($list:ident { $($place:ident: $name:literal, ($($kind:tt)*);)* })*) => {
        #[derive(Clone, Copy)]
        struct Loaded {
            $($($place: Option<$crate::library::symbol!($($kind)*)>,)*)*
        }

        impl Loaded {
            const NONE: Self = Self { $($($place: None,)*)* };

            $(
                /// What to look for in one library.
                ///
                /// # Safety
                ///
                /// `loaded` must exist.
                unsafe fn $list(
                    loaded: *mut Self,
                ) -> impl AsRef<[$crate::library::LibraryFunction]> {
                    [$($crate::library::LibraryFunction {
                        name: $name.as_ptr(),
                        // SAFETY: a place in it.
                        place: unsafe { (&raw mut (*loaded).$place).cast() },
                    },)* $crate::library::LibraryFunction::END]
                }
            )*
        }

        #[derive(Clone, Copy)]
        struct Library {
            $($($place: $crate::library::symbol!($($kind)*),)*)*
        }

        impl Library {
            fn new(loaded: &Loaded) -> Option<Self> {
                Some(Self { $($($place: loaded.$place?,)*)* })
            }
        }
    };
}

/// See [`symbols`].
#[cfg(any(feature = "cap_ogg", feature = "snd_xmp"))]
macro_rules! symbol {
    (fn($($argument:ty),*) $(-> $result:ty)?) => {
        unsafe extern "C" fn($($argument),*) $(-> $result)?
    };
    (data $type:ty) => { core::ptr::NonNull<$type> };
}

#[cfg(any(feature = "cap_ogg", feature = "snd_xmp"))]
pub(crate) use {symbol, symbols};
