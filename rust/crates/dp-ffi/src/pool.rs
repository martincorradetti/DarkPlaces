//! Memory of the engine's pools with an owner in Rust, which frees it.
//!
//! C code can read all of it, and a pool can free everything in it at once. Then nothing may use or
//! drop the owners anymore, which is easy as long as they are in the pool themselves.

#![allow(dead_code, reason = "which ones are used depends on the features")]

use core::ffi::{CStr, c_char, c_int, c_void};
use core::marker::PhantomData;
use core::mem::{ManuallyDrop, offset_of};
use core::ops::{Deref, DerefMut};
use core::panic::Location;
use core::ptr::{self, NonNull};

use crate::{engine, raw};

/// A memory pool, and the name of the file that uses it, for reports.
#[derive(Clone, Copy, Debug)]
pub struct Pool {
    pool: NonNull<c_void>,
    file: &'static CStr,
}

impl Pool {
    /// # Safety
    ///
    /// `pool` must be a memory pool of the engine, and exist as long as this and all owners of
    /// its memory are used.
    pub unsafe fn new(pool: *mut c_void, file: &'static CStr) -> Self {
        let Some(pool) = NonNull::new(pool) else {
            // SAFETY: the format needs nothing.
            unsafe { engine::Sys_Error(c"There is no memory pool".as_ptr()) }
        };
        Self { pool, file }
    }

    /// Cleared memory for some values, which isn't null. The engine ends if there isn't enough.
    #[track_caller]
    fn allocate<T>(self, count: usize) -> NonNull<T> {
        const { assert!(align_of::<T>() <= 16 && size_of::<T>() > 0) };
        let size = count.saturating_mul(size_of::<T>()).max(1);
        // SAFETY: the pool exists.
        let data = unsafe {
            engine::allocate(
                self.pool.as_ptr(),
                size,
                self.file,
                Location::caller().line(),
            )
        };
        NonNull::new(data.cast()).unwrap_or_else(|| Self::fail())
    }

    /// Cleared memory for some values, which belongs to the pool until that is freed. Null for none.
    #[cfg(feature = "model_alias")]
    #[track_caller]
    pub fn list<T>(self, count: usize) -> *mut T {
        if count == 0 {
            return ptr::null_mut();
        }
        self.allocate(count).as_ptr()
    }

    fn fail() -> ! {
        // SAFETY: the format needs nothing.
        unsafe { engine::Sys_Error(c"Not enough memory".as_ptr()) }
    }
}

/// Frees memory of a pool.
///
/// # Safety
///
/// `data` must come from [`Pool::allocate`] or C, and not be used afterwards.
unsafe fn free<T>(data: NonNull<T>) {
    // SAFETY: the caller guarantees this.
    unsafe { engine::free(data.as_ptr().cast(), c"pool.rs", line!()) };
}

/// A text. `Option<PoolText>` is a `char *`.
#[repr(transparent)]
#[derive(Debug)]
pub struct PoolText(NonNull<c_char>);

impl PoolText {
    /// Copies a text.
    #[track_caller]
    pub fn new(pool: Pool, text: &CStr) -> Self {
        let bytes = text.to_bytes_with_nul();
        let copy = pool.allocate::<c_char>(bytes.len());
        // SAFETY: the memory has this size, and is new.
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr().cast(), copy.as_ptr(), bytes.len()) };
        Self(copy)
    }

    /// The text.
    pub fn text(&self) -> &CStr {
        // SAFETY: it is terminated, and only changes with a mutable reference.
        unsafe { CStr::from_ptr(self.0.as_ptr()) }
    }

    /// Its bytes, without looking for the end first.
    pub fn bytes(&self) -> raw::Bytes<'_> {
        // SAFETY: as in `text`.
        unsafe { raw::Bytes::new(self.0.as_ptr()) }
    }
}

impl Drop for PoolText {
    fn drop(&mut self) {
        // SAFETY: nothing else frees it, and it isn't used again.
        unsafe { free(self.0) };
    }
}

/// A value.
#[repr(transparent)]
#[derive(Debug)]
pub struct PoolBox<T>(NonNull<T>, PhantomData<T>);

impl<T> PoolBox<T> {
    /// Moves a value to memory of its own.
    #[track_caller]
    pub fn new(pool: Pool, value: T) -> Self {
        let place = pool.allocate::<T>(1);
        // SAFETY: the memory is large enough, and new.
        unsafe { place.write(value) };
        Self(place, PhantomData)
    }

    /// Gives it to C code, which gives it back with [`from_raw`](Self::from_raw).
    pub fn into_raw(self) -> NonNull<T> {
        ManuallyDrop::new(self).0
    }

    /// Takes it back.
    ///
    /// # Safety
    ///
    /// `value` must come from [`into_raw`](Self::into_raw), and only the result may use it.
    pub unsafe fn from_raw(value: NonNull<T>) -> Self {
        Self(value, PhantomData)
    }
}

impl<T> Deref for PoolBox<T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: it belongs to this.
        unsafe { self.0.as_ref() }
    }
}

impl<T> DerefMut for PoolBox<T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: as in `deref`.
        unsafe { self.0.as_mut() }
    }
}

impl<T> Drop for PoolBox<T> {
    fn drop(&mut self) {
        // SAFETY: neither the value nor the memory is used again.
        unsafe {
            self.0.drop_in_place();
            free(self.0);
        }
    }
}

/// Bytes, which C code can free after it got them.
#[derive(Debug)]
pub struct PoolBytes {
    data: NonNull<u8>,
    count: usize,
}

impl PoolBytes {
    /// So many zeros.
    #[track_caller]
    pub fn new(pool: Pool, count: usize) -> Self {
        let data = pool.allocate(count);
        Self { data, count }
    }

    /// Gives them to C code.
    pub fn into_raw(self) -> *mut u8 {
        ManuallyDrop::new(self).data.as_ptr()
    }
}

impl Deref for PoolBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        // SAFETY: there are this many, and they belong to this.
        unsafe { raw::slice(self.data.as_ptr(), self.count) }
    }
}

impl DerefMut for PoolBytes {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as in `deref`.
        unsafe { raw::slice_mut(self.data.as_ptr(), self.count) }
    }
}

impl Drop for PoolBytes {
    fn drop(&mut self) {
        // SAFETY: nothing else frees them, and they aren't used again.
        unsafe { free(self.data) };
    }
}

/// Numbers and lists of them, for which any bits are valid.
///
/// # Safety
///
/// This must be true for the type.
pub unsafe trait Plain: Copy {}
// SAFETY: these are plain numbers.
unsafe impl Plain for u8 {}
// SAFETY: as above.
unsafe impl Plain for u16 {}
// SAFETY: as above.
unsafe impl Plain for u32 {}
// SAFETY: as above.
unsafe impl Plain for c_int {}
// SAFETY: as above.
unsafe impl Plain for f32 {}
// SAFETY: as above.
unsafe impl<T: Plain, const N: usize> Plain for [T; N] {}
#[cfg(feature = "model_brush_tree")]
// SAFETY: it consists of plain numbers.
unsafe impl Plain for dp_geometry::bih::Leaf {}
#[cfg(feature = "model_brush_tree")]
// SAFETY: as above.
unsafe impl Plain for dp_geometry::bih::Node {}

/// An array, which is a pointer in C. Its owner knows how long it is. Null if it is empty.
#[repr(transparent)]
#[derive(Debug)]
pub struct PoolArray<T: Plain>(Option<NonNull<T>>, PhantomData<T>);

impl<T: Plain> PoolArray<T> {
    /// So many zeros.
    #[track_caller]
    pub fn new(pool: Pool, count: usize) -> Self {
        Self((count > 0).then(|| pool.allocate(count)), PhantomData)
    }

    /// A copy of some values.
    #[track_caller]
    pub fn copy_of(pool: Pool, values: &[T]) -> Self {
        let mut array = Self::new(pool, values.len());
        // SAFETY: it has this length.
        unsafe { array.get_mut(values.len()) }.copy_from_slice(values);
        array
    }

    /// The values.
    ///
    /// # Safety
    ///
    /// The array must have at least this many.
    pub unsafe fn get(&self, count: usize) -> &[T] {
        // SAFETY: the caller guarantees the length, and they belong to this.
        self.0
            .map_or(&[], |data| unsafe { raw::slice(data.as_ptr(), count) })
    }

    /// The values, to change them.
    ///
    /// # Safety
    ///
    /// As for [`get`](Self::get).
    pub unsafe fn get_mut(&mut self, count: usize) -> &mut [T] {
        // SAFETY: as above.
        self.0.map_or(&mut [], |data| unsafe {
            raw::slice_mut(data.as_ptr(), count)
        })
    }

    /// Makes it shorter.
    ///
    /// # Safety
    ///
    /// As for [`get`](Self::get).
    #[track_caller]
    pub unsafe fn truncate(&mut self, pool: Pool, count: usize) {
        let Some(data) = self.0.filter(|_| count > 0) else {
            *self = Self(None, PhantomData);
            return;
        };
        let size = count * size_of::<T>();
        let line = Location::caller().line();
        // SAFETY: it is from this engine's pools, and only this uses it.
        let data = unsafe {
            engine::reallocate(
                pool.pool.as_ptr(),
                data.as_ptr().cast(),
                size,
                pool.file,
                line,
            )
        };
        self.0 = NonNull::new(data.cast());
    }

    /// Leaves it to the pool.
    pub fn leak(self) -> *mut T {
        let this = ManuallyDrop::new(self);
        this.0.map_or(ptr::null_mut(), NonNull::as_ptr)
    }

    /// Where it is, for C code.
    pub fn as_ptr(&self) -> *const T {
        self.0.map_or(ptr::null(), |data| data.as_ptr())
    }
}

impl<T: Plain> Drop for PoolArray<T> {
    fn drop(&mut self) {
        if let Some(data) = self.0 {
            // SAFETY: nothing else frees it, and it isn't used again.
            unsafe { free(data) };
        }
    }
}

/// Values one after the other. In C, these are two `int`, for how many there is space and how many
/// there are, and a pointer, which is null if there is no space. If everything is zero, it is empty.
#[repr(C)]
#[derive(Debug)]
pub struct PoolVec<T> {
    space: c_int,
    count: c_int,
    data: *mut T,
    values: PhantomData<T>,
}

impl<T: Default> PoolVec<T> {
    /// Where the number of values and the pointer are, for a comparison with C.
    pub const LAYOUT: [usize; 2] = [offset_of!(Self, count), offset_of!(Self, data)];

    /// How many values there is space for.
    pub fn space(&self) -> usize {
        usize::try_from(self.space).unwrap_or(0)
    }

    /// Makes space for so many values, but not less than there are.
    #[track_caller]
    pub fn set_space(&mut self, pool: Pool, space: usize) {
        let count = self.len();
        let Ok(space) = c_int::try_from(space.max(count)) else {
            Pool::fail();
        };
        if space == 0 {
            self.clear();
            return;
        }
        let data = pool.allocate::<T>(space as usize).as_ptr();
        let old = core::mem::replace(&mut self.data, data);
        self.space = space;
        if let Some(old) = NonNull::new(old) {
            // SAFETY: the values move to the new memory, which has space for them, and the old
            // memory is not used again.
            unsafe {
                ptr::copy_nonoverlapping(old.as_ptr(), data, count);
                free(old);
            }
        }
    }

    /// Changes how many values there are, as far as there is space. New ones are the default.
    pub fn set_count(&mut self, count: usize) {
        let count = count.min(self.space());
        for place in self.len()..count {
            // SAFETY: there is space for this many, and this one isn't in use.
            unsafe { self.data.add(place).write(T::default()) };
        }
        let old = self.len();
        self.count = count as c_int;
        for place in count..old {
            // SAFETY: it was in use, and isn't anymore.
            unsafe { self.data.add(place).drop_in_place() };
        }
    }
}

impl<T> PoolVec<T> {
    /// Removes all values, and the space for them.
    pub fn clear(&mut self) {
        let values: *mut [T] = &raw mut **self;
        // Before anything is dropped, so that nothing can find the values again.
        (self.space, self.count) = (0, 0);
        let data = core::mem::replace(&mut self.data, ptr::null_mut());
        // SAFETY: the values and the memory are not used again.
        unsafe {
            values.drop_in_place();
            if let Some(data) = NonNull::new(data) {
                free(data);
            }
        }
    }
}

impl<T> Deref for PoolVec<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        // SAFETY: there are this many, or C has cleared everything.
        unsafe { raw::slice(self.data, usize::try_from(self.count).unwrap_or(0)) }
    }
}

impl<T> DerefMut for PoolVec<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        // SAFETY: as in `deref`.
        unsafe { raw::slice_mut(self.data, usize::try_from(self.count).unwrap_or(0)) }
    }
}

impl<T> Drop for PoolVec<T> {
    fn drop(&mut self) {
        self.clear();
    }
}
