//! Collision detection: convex brushes, and traces of points, lines and brushes
//! against them, and the grid that finds the objects nearby.
//!
//! Results must match the original C code bit for bit, because they decide how
//! everything in the game moves. So the order of floating point operations here is
//! deliberate, and so are some results that look wrong. Those are listed in
//! `KNOWN_BUGS.md`.

#![forbid(unsafe_code)]

pub mod brush;
pub mod bsp;
pub mod cache;
pub mod compile;
pub mod grid;
pub mod hull;
pub mod obstacle;
pub mod sweep;
pub mod trace;
pub mod tree;
