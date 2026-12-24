//! A queue that goes on at the start of its memory after the end.

/// Which places of a queue are in use. The caller has the memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ring {
    /// The first one.
    first: usize,
    /// Behind the last one. The same as the first one if there are none.
    next: usize,
}

impl Ring {
    /// An empty queue.
    pub const fn new() -> Self {
        Self { first: 0, next: 0 }
    }

    /// How many places are needed to add `more` tasks to a queue with space for `capacity`.
    /// `None` if they fit. Call [`grow`](Self::grow) when they are there.
    pub fn growth(self, capacity: usize, more: usize) -> Option<usize> {
        let used = if self.next < self.first {
            capacity + self.next - self.first
        } else {
            self.next - self.first
        };
        // One place stays free.
        (more > 0 && used + more >= capacity).then(|| ((capacity + more) * 2).max(1024))
    }

    /// Continues with more memory, which starts with the first `capacity` places that there
    /// were before. There must be at least twice as many now.
    pub fn grow<T: Copy>(&mut self, slots: &mut [Option<T>], capacity: usize) {
        if self.next < self.first {
            slots.copy_within(..self.next, capacity);
            self.next += capacity;
        }
    }

    /// Adds a task at the end. There must be a free place, see [`growth`](Self::growth).
    pub fn push<T>(&mut self, slots: &mut [Option<T>], task: T) {
        slots[self.next] = Some(task);
        self.next = following(self.next, slots.len());
    }

    /// The first task.
    pub fn front<T: Copy>(self, slots: &[Option<T>]) -> Option<T> {
        if self.first == self.next {
            return None;
        }
        slots[self.first]
    }

    /// Removes the first task.
    pub fn pop<T: Copy>(&mut self, slots: &[Option<T>]) -> Option<T> {
        let task = self.front(slots)?;
        self.first = following(self.first, slots.len());
        Some(task)
    }
}

fn following(place: usize, capacity: usize) -> usize {
    if place + 1 >= capacity { 0 } else { place + 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_keep_their_order() {
        let mut ring = Ring::new();
        assert_eq!(ring.growth(0, 1), Some(1024));
        assert_eq!(ring.growth(0, 600), Some(1200));
        assert_eq!(ring.growth(0, 0), None);
        let mut slots = vec![None; 4];
        for task in 0..10 {
            assert_eq!(ring.front(&slots), None);
            assert_eq!(ring.growth(4, 3), None);
            ring.push(&mut slots, task);
            ring.push(&mut slots, task + 100);
            assert_eq!(ring.growth(4, 1), None);
            assert_eq!(ring.front(&slots), Some(task));
            assert_eq!(ring.pop(&slots), Some(task));
            assert_eq!(ring.pop(&slots), Some(task + 100));
            assert_eq!(ring.pop(&slots), None);
        }
    }

    #[test]
    fn it_can_grow_anywhere() {
        for first in 0..4 {
            let mut slots = vec![None; 4];
            let mut ring = Ring { first, next: first };
            (0..3).for_each(|task| ring.push(&mut slots, task));
            assert_eq!(ring.growth(4, 1), Some(1024));
            slots.resize(8, None);
            ring.grow(&mut slots, 4);
            (3..7).for_each(|task| ring.push(&mut slots, task));
            (0..7).for_each(|task| assert_eq!(ring.pop(&slots), Some(task)));
            assert_eq!(ring.pop(&slots), None);
        }
    }
}
