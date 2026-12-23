//! Four numbers at once, for loops that run for each vertex.
//!
//! The compiler finds such calculations in ordinary code too, but not reliably:
//! small changes made these loops half as fast. On x86-64 this uses SSE, which all
//! of these processors have, and arrays elsewhere.

pub use imp::Lanes;

#[cfg(target_arch = "x86_64")]
#[allow(unused_unsafe, reason = "newer compilers don't need it for arithmetic")]
mod imp {
    use core::arch::x86_64::{
        __m128, _mm_add_ps, _mm_loadu_ps, _mm_mul_ps, _mm_shuffle_ps, _mm_storeu_ps,
    };
    use core::ops::{Add, Mul};

    /// Four numbers.
    #[derive(Clone, Copy)]
    pub struct Lanes(__m128);

    impl Lanes {
        /// # Safety
        ///
        /// There must be four numbers, with any alignment.
        #[inline(always)]
        pub unsafe fn load(from: *const f32) -> Self {
            // SAFETY: the caller guarantees this.
            Self(unsafe { _mm_loadu_ps(from) })
        }

        /// # Safety
        ///
        /// There must be room for four numbers, with any alignment.
        #[inline(always)]
        pub unsafe fn store(self, to: *mut f32) {
            // SAFETY: the caller guarantees this.
            unsafe { _mm_storeu_ps(to, self.0) };
        }

        /// The first three numbers, each four times.
        #[inline(always)]
        pub fn spread(self) -> [Self; 3] {
            // SAFETY: every x86-64 processor has SSE.
            unsafe {
                [
                    Self(_mm_shuffle_ps::<0x00>(self.0, self.0)),
                    Self(_mm_shuffle_ps::<0x55>(self.0, self.0)),
                    Self(_mm_shuffle_ps::<0xaa>(self.0, self.0)),
                ]
            }
        }
    }

    impl Add for Lanes {
        type Output = Self;

        #[inline(always)]
        fn add(self, other: Self) -> Self {
            // SAFETY: every x86-64 processor has SSE.
            Self(unsafe { _mm_add_ps(self.0, other.0) })
        }
    }

    impl Mul for Lanes {
        type Output = Self;

        #[inline(always)]
        fn mul(self, other: Self) -> Self {
            // SAFETY: every x86-64 processor has SSE.
            Self(unsafe { _mm_mul_ps(self.0, other.0) })
        }
    }
}

#[cfg(not(target_arch = "x86_64"))]
mod imp {
    use core::array;
    use core::ops::{Add, Mul};

    /// Four numbers.
    #[derive(Clone, Copy)]
    pub struct Lanes([f32; 4]);

    impl Lanes {
        /// # Safety
        ///
        /// There must be four numbers, with any alignment.
        #[inline(always)]
        pub unsafe fn load(from: *const f32) -> Self {
            // SAFETY: the caller guarantees this.
            Self(unsafe { from.cast::<[f32; 4]>().read_unaligned() })
        }

        /// # Safety
        ///
        /// There must be room for four numbers, with any alignment.
        #[inline(always)]
        pub unsafe fn store(self, to: *mut f32) {
            // SAFETY: the caller guarantees this.
            unsafe { to.cast::<[f32; 4]>().write_unaligned(self.0) };
        }

        /// The first three numbers, each four times.
        #[inline(always)]
        pub fn spread(self) -> [Self; 3] {
            array::from_fn(|i| Self([self.0[i]; 4]))
        }
    }

    impl Add for Lanes {
        type Output = Self;

        #[inline(always)]
        fn add(self, other: Self) -> Self {
            Self(array::from_fn(|i| self.0[i] + other.0[i]))
        }
    }

    impl Mul for Lanes {
        type Output = Self;

        #[inline(always)]
        fn mul(self, other: Self) -> Self {
            Self(array::from_fn(|i| self.0[i] * other.0[i]))
        }
    }
}
