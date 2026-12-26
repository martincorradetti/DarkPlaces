//! `prvm_stringbuffer_t`: lists of texts that belong to a QuakeC program.

use core::ffi::{CStr, c_int, c_void};
use core::marker::PhantomData;
use core::mem::offset_of;

use crate::pool::{Pool, PoolText, PoolVec};
use crate::program::{ExpandableArray, Program};

unsafe extern "C" {
    /// Starts an array with space for `piece` records at a time.
    fn Mem_ExpandableArray_NewArray(
        array: *mut ExpandableArray,
        pool: *mut c_void,
        record: usize,
        piece: c_int,
    );
    /// Behind the last number that is in use.
    fn Mem_ExpandableArray_IndexRange(array: *const ExpandableArray) -> usize;
    /// The record with a number, or null.
    fn Mem_ExpandableArray_RecordAtIndex(
        array: *const ExpandableArray,
        index: usize,
    ) -> *mut c_void;
    /// The first record that isn't in use, cleared.
    fn Mem_ExpandableArray_AllocRecord(array: *mut ExpandableArray) -> *mut c_void;
    fn Mem_ExpandableArray_FreeRecord(array: *mut ExpandableArray, record: *mut c_void);
}

/// The smallest space for texts.
const SMALLEST: usize = 128;

/// A list of texts. Cleared memory is an empty list.
#[repr(C)]
#[derive(Debug)]
pub struct TextList {
    /// Any of them can be missing, but usually not the last one.
    pub texts: PoolVec<Option<PoolText>>,
    /// Which function of the program has created it, if the program tests for leaks.
    pub origin: Option<PoolText>,
    /// Whether it is saved, and whether it is in use.
    pub flags: u8,
}

impl TextList {
    /// The size, and where everything that C uses is, except for the space.
    #[doc(hidden)]
    pub const LAYOUT: [usize; 5] = [
        size_of::<Self>(),
        PoolVec::<Option<PoolText>>::LAYOUT[0],
        PoolVec::<Option<PoolText>>::LAYOUT[1],
        offset_of!(Self, origin),
        offset_of!(Self, flags),
    ];

    /// Sets or removes a text. The list gets longer if needed, but not shorter.
    #[track_caller]
    pub fn set(&mut self, pool: Pool, place: usize, text: Option<&CStr>) {
        // Before anything changes, because it can be in this list.
        let text = text.map(|x| PoolText::new(pool, x));
        if place >= self.texts.space() {
            let mut space = (self.texts.space() * 2).max(SMALLEST);
            while space <= place {
                space *= 2;
            }
            self.texts.set_space(pool, space);
        }
        if place >= self.texts.len() {
            self.texts.set_count(place + 1);
        }
        if let Some(old) = self.texts.get_mut(place) {
            *old = text;
        }
    }

    /// Removes what is missing at the end.
    pub fn trim(&mut self) {
        let count = self.texts.iter().rposition(Option::is_some);
        match count {
            Some(last) => self.texts.set_count(last + 1),
            None => self.texts.clear(),
        }
    }
}

/// All lists of a program.
#[derive(Debug)]
pub struct TextLists<'a> {
    array: *mut ExpandableArray,
    program: PhantomData<&'a mut Program>,
}

impl<'a> TextLists<'a> {
    /// # Safety
    ///
    /// `program` must be loaded, and nothing else may use its lists as long as this is used.
    pub unsafe fn new(program: *mut Program) -> Self {
        Self {
            // SAFETY: the caller guarantees this.
            array: unsafe { &raw mut (*program).string_buffers },
            program: PhantomData,
        }
    }

    /// Behind the last number of a list.
    pub fn end(&self) -> usize {
        // SAFETY: the array is valid.
        unsafe { Mem_ExpandableArray_IndexRange(self.array) }
    }

    fn at(&self, number: usize) -> *mut TextList {
        // SAFETY: the array is valid.
        unsafe { Mem_ExpandableArray_RecordAtIndex(self.array, number).cast() }
    }

    /// The list with this number.
    pub fn get(&mut self, number: usize) -> Option<&mut TextList> {
        // SAFETY: the array has lists, and `self` is borrowed as long as this one is used.
        unsafe { self.at(number).as_mut() }
    }

    /// The same for as long as the lists are used.
    pub fn take(mut self, number: usize) -> Option<&'a mut TextList> {
        // SAFETY: as in `get`, and nothing else can use this anymore.
        self.get(number)
            .map(|x| unsafe { &mut *core::ptr::from_mut(x) })
    }

    /// Creates a list. It gets the first number that isn't in use, which must not be less than
    /// `least`: that is where the search for it starts.
    pub fn add(&mut self, least: usize) -> usize {
        // SAFETY: the array is valid.
        let new = unsafe { Mem_ExpandableArray_AllocRecord(self.array) }.cast::<TextList>();
        (least..self.end())
            .find(|&x| self.at(x) == new)
            .unwrap_or(usize::MAX)
    }

    /// Removes a list with all its texts, unless it is null.
    ///
    /// # Safety
    ///
    /// The list must be one of these, and not be used afterwards.
    pub unsafe fn remove(&mut self, list: *mut TextList) {
        if !list.is_null() {
            // SAFETY: the caller guarantees this. The record is cleared when it is used again.
            unsafe {
                list.drop_in_place();
                Mem_ExpandableArray_FreeRecord(self.array, list.cast());
            }
        }
    }

    /// Removes all lists. The next one gets the number 0.
    ///
    /// # Safety
    ///
    /// `pool` must be the memory of the program.
    pub unsafe fn clear(&mut self, pool: *mut c_void) {
        for number in 0..self.end() {
            // SAFETY: the caller guarantees the pool, and nothing else uses the lists.
            unsafe { self.remove(self.at(number)) };
        }
        // SAFETY: as before. The program still has the memory of the old array.
        unsafe { Mem_ExpandableArray_NewArray(self.array, pool, size_of::<TextList>(), 64) };
    }
}
