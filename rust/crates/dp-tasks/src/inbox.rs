//! The tasks of one thread.

use core::ptr;
use core::sync::atomic::{
    AtomicPtr, AtomicU32,
    Ordering::{Acquire, Relaxed, Release},
};

/// How many tasks fit into it.
const CAPACITY: usize = 256;

/// A number in a cache line of its own, because two threads change these all the time.
#[repr(align(64))]
struct Counter(AtomicU32);

/// Tasks that one thread gives to another one, without a lock. Only one thread at a time
/// may add tasks, and only one may take them.
pub struct Inbox<T> {
    /// How many tasks were removed.
    first: Counter,
    /// How many were added.
    next: Counter,
    slots: [AtomicPtr<T>; CAPACITY],
}

impl<T> Inbox<T> {
    /// Without tasks.
    pub const fn new() -> Self {
        Self {
            first: Counter(AtomicU32::new(0)),
            next: Counter(AtomicU32::new(0)),
            slots: [const { AtomicPtr::new(ptr::null_mut()) }; CAPACITY],
        }
    }

    /// Adds a task. Returns false if there is no space. Whoever gets the task also sees
    /// what was written before this.
    pub fn push(&self, task: *mut T) -> bool {
        let next = self.next.0.load(Relaxed);
        if next.wrapping_sub(self.first.0.load(Acquire)) >= CAPACITY as u32 {
            return false;
        }
        self.slot(next).store(task, Relaxed);
        self.next.0.store(next.wrapping_add(1), Release);
        true
    }

    /// The first task, if there is one. It stays here until [`remove`](Self::remove).
    pub fn front(&self) -> Option<*mut T> {
        let first = self.first.0.load(Relaxed);
        (first != self.next.0.load(Acquire)).then(|| self.slot(first).load(Relaxed))
    }

    /// Removes the first task. There must be one.
    pub fn remove(&self) {
        let first = self.first.0.load(Relaxed);
        self.first.0.store(first.wrapping_add(1), Release);
    }

    fn slot(&self, place: u32) -> &AtomicPtr<T> {
        &self.slots[place as usize % CAPACITY]
    }
}

impl<T> Default for Inbox<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_can_be_full() {
        let inbox = Inbox::new();
        let mut tasks = [0; CAPACITY + 1];
        let places = tasks.each_mut().map(ptr::from_mut);
        for round in 0..3 {
            assert_eq!(inbox.front(), None);
            for (i, &place) in places.iter().enumerate() {
                assert_eq!(inbox.push(place), i < CAPACITY, "{round}");
            }
            for &place in &places[..CAPACITY] {
                assert_eq!(inbox.front(), Some(place));
                inbox.remove();
            }
        }
    }

    #[test]
    fn another_thread_gets_everything() {
        const COUNT: usize = 100_000;
        let inbox = Inbox::new();
        let tasks: Vec<_> = (0..COUNT).map(|_| AtomicU32::new(0)).collect();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for (i, task) in tasks.iter().enumerate() {
                    task.store(i as u32 + 1, Relaxed);
                    while !inbox.push(ptr::from_ref(task).cast_mut()) {
                        std::thread::yield_now();
                    }
                }
            });
            for (i, task) in tasks.iter().enumerate() {
                let got = loop {
                    match inbox.front() {
                        Some(got) => break got,
                        None => std::thread::yield_now(),
                    }
                };
                assert_eq!(got.cast_const(), ptr::from_ref(task));
                assert_eq!(task.load(Relaxed), i as u32 + 1);
                inbox.remove();
            }
        });
        assert_eq!(inbox.front(), None);
    }
}
