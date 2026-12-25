//! How much is allocated from frame to frame.
//!
//! Nobody says when a frame ends. It is over when something is allocated in a later one, and
//! those without allocations are what is missing between the others.

/// What was allocated in some time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// How many blocks.
    pub blocks: u64,
    /// Their size together.
    pub bytes: u64,
}

impl Usage {
    fn add(&mut self, other: Self) {
        self.blocks += other.blocks;
        self.bytes += other.bytes;
    }
}

/// From how many blocks on a frame belongs to each group of [`Span::groups`].
pub const GROUPS: [u64; 4] = [1, 10, 100, 1000];

/// Some frames in a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    /// The first frame.
    pub start: u32,
    /// How many frames allocated about how many blocks, see [`GROUPS`].
    pub groups: [u32; 4],
    /// All frames together.
    pub all: Usage,
    /// The frame with the most blocks.
    pub most: (u32, Usage),
    /// The frame with the most bytes.
    pub largest: (u32, Usage),
}

impl Span {
    fn add(&mut self, frame: u32, usage: Usage) {
        if usage.blocks == 0 {
            return;
        }
        let group = GROUPS.partition_point(|&least| least <= usage.blocks) - 1;
        self.groups[group] += 1;
        self.all.add(usage);
        if usage.blocks > self.most.1.blocks {
            self.most = (frame, usage);
        }
        if usage.bytes > self.largest.1.bytes {
            self.largest = (frame, usage);
        }
    }

    /// How many frames of it are over in this frame, and how many of those allocated nothing.
    pub fn frames(&self, now: u32) -> (u32, u32) {
        let all = now.saturating_sub(self.start);
        (all, all.saturating_sub(self.groups.iter().sum()))
    }
}

/// All frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frames {
    /// The current one.
    number: u32,
    now: Usage,
    /// Before the first frame, which has the number 1.
    pub start: Usage,
    /// Since the first frame.
    pub whole: Span,
    /// Since [`Frames::restart`].
    pub recent: Span,
}

impl Frames {
    /// Before the first frame.
    pub const fn new() -> Self {
        let none = Usage {
            blocks: 0,
            bytes: 0,
        };
        let span = Span {
            start: 1,
            groups: [0; 4],
            all: none,
            most: (0, none),
            largest: (0, none),
        };
        Self {
            number: 0,
            now: none,
            start: none,
            whole: span,
            recent: span,
        }
    }

    /// The current frame.
    pub fn number(&self) -> u32 {
        self.number
    }

    /// Says which frame it is now. A thread that says so too late doesn't change anything.
    pub fn advance(&mut self, number: u32) {
        if number <= self.number {
            return;
        }
        let usage = core::mem::take(&mut self.now);
        if self.number == 0 {
            self.start = usage;
        } else {
            self.whole.add(self.number, usage);
            self.recent.add(self.number, usage);
        }
        self.number = number;
    }

    /// Counts a block in the current frame.
    pub fn count(&mut self, size: usize) {
        self.now.add(Usage {
            blocks: 1,
            bytes: size as u64,
        });
    }

    /// Starts [`Frames::recent`] again with the current frame.
    pub fn restart(&mut self) {
        self.recent = Span {
            start: self.number.max(1),
            ..Span::default()
        };
    }
}
