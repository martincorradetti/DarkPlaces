//! Mathematical functions that don't depend on the state of the engine.
//!
//! Results must match the original C code bit for bit, so the order of floating
//! point operations here is deliberate.

#![forbid(unsafe_code)]

pub mod angles;
pub mod matrix;
pub mod noise;
pub mod normals;
pub mod plane;
pub mod random;
pub mod vector;
