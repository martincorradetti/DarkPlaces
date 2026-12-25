//! Tells AddressSanitizer which bytes the engine must not use. It only knows about whole
//! allocations of the system otherwise. Without the feature `asan`, this does nothing.

#[cfg(feature = "asan")]
unsafe extern "C" {
    fn __asan_poison_memory_region(start: *const u8, size: usize);
    fn __asan_unpoison_memory_region(start: *const u8, size: usize);
}

/// Forbids to use these bytes.
///
/// # Safety
///
/// They must belong to a block.
pub(crate) unsafe fn forbid(start: *const u8, size: usize) {
    #[cfg(feature = "asan")]
    // SAFETY: the caller guarantees this.
    unsafe {
        __asan_poison_memory_region(start, size);
    }
    _ = (start, size);
}

/// Allows it again.
///
/// # Safety
///
/// The same.
pub(crate) unsafe fn allow(start: *const u8, size: usize) {
    #[cfg(feature = "asan")]
    // SAFETY: the caller guarantees this.
    unsafe {
        __asan_unpoison_memory_region(start, size);
    }
    _ = (start, size);
}
