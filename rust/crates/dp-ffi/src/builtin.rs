//! What functions of the engine need that QuakeC programs call.

use core::ffi::{CStr, c_char, c_int};
use core::ops::RangeInclusive;

use dp_physics::whole;

use crate::pool::Pool;
use crate::program::{ARGUMENT, PRVM_GetString, Program, RETURN};
use crate::text_list::TextLists;

unsafe extern "C" {
    fn PRVM_SetTempString(program: *mut Program, text: *const c_char, length: usize) -> c_int;
    pub fn VM_Warning(program: *mut Program, format: *const c_char, ...);
}

/// `VM_TEMPSTRING_MAXSIZE`: texts for programs must be shorter.
pub const LONGEST: usize = 16384;

/// A call of a function of the engine by a program.
#[derive(Debug)]
pub struct Call {
    program: *mut Program,
}

impl Call {
    /// If the number of arguments is wrong, the program ends with a message, which needs the
    /// number.
    ///
    /// # Safety
    ///
    /// `program` must be loaded, and is only used from here meanwhile. Because of the message,
    /// nothing in the callers may have to be dropped.
    pub unsafe fn new(program: *mut Program, counts: RangeInclusive<c_int>, wrong: &CStr) -> Self {
        // SAFETY: the caller guarantees this.
        unsafe {
            let count = (*program).argument_count;
            if !counts.contains(&count) {
                ((*program).error)(wrong.as_ptr(), count);
            }
        }
        Self { program }
    }

    /// How many arguments there are.
    pub fn count(&self) -> c_int {
        // SAFETY: the program is loaded.
        unsafe { (*self.program).argument_count }
    }

    pub fn program(&self) -> *mut Program {
        self.program
    }

    /// An argument, from 0 to 7. Those that the program didn't give have an old value.
    pub fn number(&self, argument: usize) -> f32 {
        // SAFETY: each program has these global variables.
        unsafe { *(*self.program).globals.add(ARGUMENT + argument.min(7) * 3) }
    }

    pub fn whole(&self, argument: usize) -> c_int {
        whole(self.number(argument))
    }

    /// The number of the text in an argument. 0 is no text.
    pub fn text_number(&self, argument: usize) -> c_int {
        self.number(argument).to_bits() as c_int
    }

    pub fn text(&self, argument: usize) -> &CStr {
        // SAFETY: the program is loaded, and temporary texts only move with a mutable reference.
        unsafe { CStr::from_ptr(PRVM_GetString(self.program, self.text_number(argument))) }
    }

    fn set_result(&mut self, bits: u32) {
        // SAFETY: each program has this global variable.
        unsafe { *(*self.program).globals.add(RETURN) = f32::from_bits(bits) };
    }

    pub fn return_number(&mut self, number: f32) {
        self.set_result(number.to_bits());
    }

    pub fn return_no_text(&mut self) {
        self.set_result(0);
    }

    /// Returns a copy of a text, or no text if it is too long. If the memory for temporary texts
    /// is full, the program ends.
    pub fn return_text(&mut self, text: &CStr) {
        // SAFETY: the program is loaded.
        let number =
            unsafe { PRVM_SetTempString(self.program, text.as_ptr(), text.to_bytes().len()) };
        self.set_result(number as u32);
    }

    /// The memory of the program.
    pub fn pool(&self, file: &'static CStr) -> Pool {
        // SAFETY: it exists as long as the program.
        unsafe { Pool::new((*self.program).pool, file) }
    }

    /// The lists of texts of the program.
    ///
    /// # Safety
    ///
    /// Only one can be in use at a time.
    pub unsafe fn lists<'a>(&self) -> TextLists<'a> {
        // SAFETY: the program is loaded, and the caller guarantees the rest.
        unsafe { TextLists::new(self.program) }
    }
}

/// Starts a function with a certain number of arguments, or a range of them. Unsafe, as
/// [`Call::new`].
macro_rules! call {
    ($program:expr, $name:literal, $count:literal) => {
        $crate::builtin::Call::new(
            $program,
            $count..=$count,
            const {
                $crate::builtin::message(concat!(
                    $name,
                    " wrong parameter count %i (",
                    $count,
                    " expected ) !\0"
                ))
            },
        )
    };
    ($program:expr, $name:literal, $least:literal to $most:literal) => {
        $crate::builtin::Call::new(
            $program,
            $least..=$most,
            const {
                $crate::builtin::message(concat!(
                    $name,
                    " wrong parameter count %i (",
                    $least,
                    " to ",
                    $most,
                    " expected ) !\0"
                ))
            },
        )
    };
}
pub(crate) use call;

/// Prints what a program did wrong. Unsafe, because the format must fit the arguments.
macro_rules! warning {
    ($call:expr, $format:expr $(, $argument:expr)*) => {
        $crate::builtin::VM_Warning($call.program(), $format.as_ptr() $(, $argument)*)
    };
}
pub(crate) use warning;

/// A text that ends with a zero, for [`call`].
pub const fn message(text: &'static str) -> &'static CStr {
    match CStr::from_bytes_until_nul(text.as_bytes()) {
        Ok(text) => text,
        Err(_) => c"",
    }
}
