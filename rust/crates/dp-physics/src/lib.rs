//! How things move through the world.
//!
//! Results must match the original C code bit for bit, because all machines in a game
//! and recorded demos rely on them. So the order of floating point operations here is
//! deliberate.

#![forbid(unsafe_code)]

pub mod monster;
