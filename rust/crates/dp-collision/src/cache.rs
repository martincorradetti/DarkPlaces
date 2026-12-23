//! Remembers the results of traces, since lights and other effects often repeat the
//! same ones each frame.

/// What a trace depends on.
pub trait Key: Copy + PartialEq {
    /// A number that is the same for equal keys, and usually different otherwise.
    fn hash(&self) -> u32;
}

/// What [`TraceCache::look_up`] found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Found {
    /// The trace has been done before, and its result is in this place.
    Known(usize),
    /// It has to be done, and then stored in this place.
    Missing(usize),
}

#[derive(Clone, Copy, Debug)]
struct Entry<K, R> {
    key: K,
    result: R,
    hash: u32,
    bucket: usize,
    /// The next one in the same bucket, or 0.
    next: usize,
    /// When it was last used, or 0 if it is free.
    used: u8,
}

/// Results of traces by what they depend on.
#[derive(Debug)]
pub struct TraceCache<K, R> {
    /// Number 0 stays free, because it marks the end of a bucket.
    entries: Vec<Option<Entry<K, R>>>,
    /// The first entry of each.
    buckets: Vec<usize>,
    first_free: usize,
    last_used: usize,
    /// Counts frames, from 1 to 255.
    frame: u8,
}

impl<K: Key, R: Copy + Default> TraceCache<K, R> {
    /// How many entries it starts with, including the one that stays free.
    pub const INITIAL_SIZE: usize = 128;

    /// A cache without memory. [`reset`](Self::reset) gives it some.
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
            buckets: Vec::new(),
            first_free: 1,
            last_used: 0,
            frame: 1,
        }
    }

    /// Forgets everything and makes room for `size` entries.
    pub fn reset(&mut self, size: usize) {
        // Frees the old memory first.
        *self = Self::new();
        self.entries = vec![None; size];
        self.buckets = vec![0; size];
    }

    /// How many entries there is room for.
    pub fn size(&self) -> usize {
        self.entries.len()
    }

    /// Starts a new frame. Entries that weren't used in the current one can be
    /// replaced from now on.
    pub fn next_frame(&mut self) {
        if self.frame == u8::MAX {
            self.remove_unused();
            self.frame = 1;
        } else {
            self.frame += 1;
        }
    }

    fn used(&self, entry: usize) -> u8 {
        self.entries[entry].as_ref().map_or(0, |entry| entry.used)
    }

    /// Removes the entries that weren't used in this frame.
    fn remove_unused(&mut self) {
        self.buckets.fill(0);
        self.first_free = self.entries.len();
        let end = self.last_used + 1;
        self.last_used = 0;
        for (i, slot) in self.entries.iter_mut().enumerate().take(end).skip(1) {
            match slot {
                Some(entry) if entry.used == self.frame => {
                    entry.next = self.buckets[entry.bucket];
                    self.buckets[entry.bucket] = i;
                    self.last_used = i;
                }
                _ => {
                    self.first_free = self.first_free.min(i);
                    *slot = None;
                }
            }
        }
    }

    /// Looks for a trace. If it is missing, it gets a place, where its result should
    /// be stored. Until then, the next search for it finds an empty result.
    pub fn look_up(&mut self, key: &K) -> Found {
        if self.entries.is_empty() {
            self.reset(Self::INITIAL_SIZE);
        }
        let hash = key.hash();
        let bucket = hash as usize % self.buckets.len();
        let mut next = self.buckets[bucket];
        while let Some(entry) = &mut self.entries[next] {
            if entry.hash == hash && entry.key == *key {
                entry.used = self.frame;
                return Found::Known(next);
            }
            next = entry.next;
        }

        let size = self.entries.len();
        let mut place = (self.first_free..size).find(|&i| self.used(i) == 0);
        if place.is_none() {
            place = (1..size).find(|&i| self.used(i) != self.frame);
            if place.is_some() {
                self.remove_unused();
            } else {
                self.reset(size * 2);
            }
        }
        let place = place.unwrap_or(1);
        self.first_free = place + 1;
        self.last_used = self.last_used.max(place);
        // After making the cache larger, this can be the wrong bucket for the larger
        // number of them, as in the original. The trace is then done once more.
        self.entries[place] = Some(Entry {
            key: *key,
            result: R::default(),
            hash,
            bucket,
            next: self.buckets[bucket],
            used: self.frame,
        });
        self.buckets[bucket] = place;
        Found::Missing(place)
    }

    /// The result in a place, if there is one.
    pub fn result(&self, place: usize) -> Option<&R> {
        self.entries.get(place)?.as_ref().map(|entry| &entry.result)
    }

    /// Stores the result of a trace that was missing.
    pub fn store(&mut self, place: usize, result: R) {
        if let Some(Some(entry)) = self.entries.get_mut(place) {
            entry.result = result;
        }
    }
}

impl<K: Key, R: Copy + Default> Default for TraceCache<K, R> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Key for u32 {
        fn hash(&self) -> u32 {
            self / 2
        }
    }

    #[test]
    fn results_are_found_again() {
        let mut cache = TraceCache::new();
        cache.reset(8);
        for frame in 0..600 {
            for key in frame..frame + 5 {
                match cache.look_up(&key) {
                    Found::Known(place) => assert_eq!(cache.result(place), Some(&(key * 10))),
                    Found::Missing(place) => {
                        assert!(frame == 0 || key == frame + 4);
                        cache.store(place, key * 10);
                    }
                }
            }
            cache.next_frame();
        }
        assert_eq!(cache.size(), 8);
    }

    #[test]
    fn the_cache_grows_when_one_frame_needs_more() {
        let mut cache = TraceCache::<u32, u32>::new();
        cache.reset(4);
        for key in 0..20 {
            cache.look_up(&key);
        }
        assert_eq!(cache.size(), 16);
    }
}
