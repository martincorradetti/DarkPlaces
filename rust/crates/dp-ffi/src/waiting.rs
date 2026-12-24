//! Space for the parts of a tree that a search looks at later.

use core::mem::MaybeUninit;

use dp_collision::tree::{SPACE, Stack};

/// Nodes that wait for their turn. Clearing the space would take longer than most traces.
pub struct Waiting<T> {
    count: usize,
    values: [MaybeUninit<T>; SPACE],
}

impl<T: Copy> Waiting<T> {
    #[inline(always)]
    pub const fn new() -> Self {
        Self {
            count: 0,
            values: [const { MaybeUninit::uninit() }; SPACE],
        }
    }
}

impl<T: Copy> Stack<T> for Waiting<T> {
    #[inline(always)]
    fn len(&self) -> usize {
        self.count
    }

    #[inline(always)]
    fn push(&mut self, value: T) {
        self.values[self.count] = MaybeUninit::new(value);
        self.count += 1;
    }

    #[inline(always)]
    fn pop(&mut self) -> Option<T> {
        self.count = self.count.checked_sub(1)?;
        // SAFETY: `push` has written everything up to the old count.
        Some(unsafe { self.values[self.count].assume_init() })
    }
}
