//! Sharing work between threads: the queues that tasks wait in, and how many threads there
//! should be for them.
//!
//! Derived from `taskqueue.c`. One thread gives tasks to the others. They come from one
//! queue, a [`Ring`], and each of the other threads has an [`Inbox`].

#![forbid(unsafe_code)]

mod inbox;
mod ring;
mod workload;

pub use inbox::Inbox;
pub use ring::Ring;
pub use workload::{Workload, thread_count};
