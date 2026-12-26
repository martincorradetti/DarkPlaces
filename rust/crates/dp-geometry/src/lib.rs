//! Geometry shared by the engine's collision, portal, decal and shadow code.
//!
//! Results must match the original C code bit for bit, because collision
//! results decide game physics. So the order of floating point operations here
//! is deliberate.

#![forbid(unsafe_code)]

pub mod bih;
pub mod openings;
pub mod patch;
pub mod polygon;
pub mod portals;
pub mod shadow;
