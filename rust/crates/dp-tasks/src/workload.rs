//! How much there is to do.

/// How many frames count.
const FRAMES: usize = 64;

/// How many tasks there were in the last frames.
#[derive(Clone, Debug)]
pub struct Workload {
    frames: [u32; FRAMES],
    /// The place of the last frame.
    last: usize,
    /// In this frame, so far.
    tasks: u32,
}

impl Workload {
    /// Without tasks.
    pub const fn new() -> Self {
        Self {
            frames: [0; FRAMES],
            last: 0,
            tasks: 0,
        }
    }

    /// Counts a task.
    pub fn add(&mut self) {
        self.tasks = self.tasks.wrapping_add(1);
    }

    /// Starts the next frame. Returns how many tasks a frame had on average.
    pub fn next_frame(&mut self) -> u32 {
        self.last = (self.last + 1) % FRAMES;
        self.frames[self.last] = core::mem::take(&mut self.tasks);
        let sum: u64 = self.frames.iter().copied().map(u64::from).sum();
        (sum / FRAMES as u64) as u32
    }
}

impl Default for Workload {
    fn default() -> Self {
        Self::new()
    }
}

/// How many threads there should be for so many tasks, if one can do `per_thread` of them.
/// The user wants at least `least` and at most `most`. If that is a contradiction, there
/// are `least` until there is enough to do for them, and `most` then. The result is
/// from 0 to `limit`.
pub fn thread_count(tasks: u32, per_thread: i32, least: i32, most: i32, limit: usize) -> usize {
    let count = i64::from(tasks / per_thread.clamp(10, 100_000) as u32);
    let (least, most) = (i64::from(least), i64::from(most));
    let count = if count < least {
        least
    } else {
        count.min(most)
    };
    count.clamp(0, limit as i64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_average_is_over_64_frames() {
        let mut workload = Workload::new();
        (0..6400).for_each(|_| workload.add());
        for _ in 0..64 {
            assert_eq!(workload.next_frame(), 100);
        }
        assert_eq!(workload.next_frame(), 0);
    }

    #[test]
    fn the_user_decides_how_many_threads() {
        assert_eq!(thread_count(0, 4000, 0, 32, 1024), 0);
        assert_eq!(thread_count(3999, 4000, 0, 32, 1024), 0);
        assert_eq!(thread_count(8000, 4000, 0, 32, 1024), 2);
        assert_eq!(thread_count(1_000_000, 4000, 0, 32, 1024), 32);
        assert_eq!(thread_count(1_000_000, 4000, 0, 0, 1024), 0);
        assert_eq!(thread_count(100, 0, 0, 32, 1024), 10);
        assert_eq!(thread_count(u32::MAX, 1_000_000, 0, i32::MAX, 1024), 1024);
        assert_eq!(thread_count(0, 4000, 3, 32, 1024), 3);
        assert_eq!(thread_count(0, 4000, 3, 1, 1024), 3);
    }
}
