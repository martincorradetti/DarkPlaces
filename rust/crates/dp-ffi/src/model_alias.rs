//! Replaces `model_alias.c`; declared in `model_alias.h` and `model_shared.h`.
//!
//! Loads models of triangles that move, which includes players, weapons and items, moves their
//! vertices, finds places on them where something is attached, and traces lines and boxes to them.

// The names are from C, but aren't exported to the oracle.
#![cfg_attr(feature = "oracle", allow(non_snake_case, non_upper_case_globals))]

mod animate;
mod load;
mod trace;

pub use animate::*;
pub use load::*;

use core::ffi::{CStr, c_char, c_void};

use dp_math::vector::Vec3;

use crate::engine::{Con_Printf, OwnSetting, Setting};
use crate::model::Model;
use crate::poses::{FrameBlend, Skeleton};

const FILE: &CStr = c"model_alias.rs";

/// Defines settings.
macro_rules! settings {
    ($($name:ident: $flags:expr, $value:literal, $description:literal;)*) => {
        $(
            #[doc = concat!("See its description: ", stringify!($name))]
            #[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
            pub static $name: OwnSetting = OwnSetting::new(
                $flags,
                match CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes()) {
                    Ok(name) => name,
                    Err(_) => panic!(),
                },
                $value,
                $description,
            );
        )*
    };
}

settings! {
    r_skeletal_debugbone: Setting::CLIENT, c"-1", c"development cvar for testing skeletal model code";
    r_skeletal_debugbonecomponent: Setting::CLIENT, c"3", c"development cvar for testing skeletal model code";
    r_skeletal_debugbonevalue: Setting::CLIENT, c"100", c"development cvar for testing skeletal model code";
    r_skeletal_debugtranslatex: Setting::CLIENT, c"1", c"development cvar for testing skeletal model code";
    r_skeletal_debugtranslatey: Setting::CLIENT, c"1", c"development cvar for testing skeletal model code";
    r_skeletal_debugtranslatez: Setting::CLIENT, c"1", c"development cvar for testing skeletal model code";
    mod_alias_supporttagscale: Setting::CLIENT | Setting::SERVER, c"1", c"support scaling factors in bone/tag attachment matrices as supported by MD3";
    mod_alias_force_animated: Setting::CLIENT | Setting::SERVER, c"", c"if set to an non-empty string, overrides the is-animated flag of any alias models (for benchmarking)";
}

/// Registers the settings, and prepares the table for normals.
#[unsafe(no_mangle)]
pub extern "C" fn Mod_AliasInit() {
    for setting in [
        &r_skeletal_debugbone,
        &r_skeletal_debugbonecomponent,
        &r_skeletal_debugbonevalue,
        &r_skeletal_debugtranslatex,
        &r_skeletal_debugtranslatey,
        &r_skeletal_debugtranslatez,
        &mod_alias_supporttagscale,
        &mod_alias_force_animated,
    ] {
        setting.register();
    }
    animate::prepare_table();
    // SAFETY: the formats need nothing.
    unsafe {
        if animate::register_sse() {
            Con_Printf(c"Skeletal animation uses SSE code path\n".as_ptr());
        } else if cfg!(any(target_arch = "x86", target_arch = "x86_64")) {
            Con_Printf(
                c"Skeletal animation uses generic code path (SSE disabled or not detected)\n"
                    .as_ptr(),
            );
        } else {
            Con_Printf(
                c"Skeletal animation uses generic code path (SSE not compiled in)\n".as_ptr(),
            );
        }
    }
}

/// The value of `mod_alias_force_animated`, if it has one.
fn forced_animation() -> Option<bool> {
    let string: *const c_char = mod_alias_force_animated.string();
    // SAFETY: the value of a setting is a text.
    let is_set = unsafe { !string.is_null() && *string != 0 };
    is_set.then(|| mod_alias_force_animated.integer() != 0)
}

/// A function that moves vertices, by the types that this module uses.
type Move = unsafe extern "C" fn(
    *const Model,
    *const FrameBlend,
    *const Skeleton,
    *mut Vec3,
    *mut Vec3,
    *mut Vec3,
    *mut Vec3,
);

/// Moves the vertices of a model with the function that it has for this. Only finds positions.
///
/// # Safety
///
/// The model must be loaded as far as its function needs it, and there must be room for all vertices.
unsafe fn move_vertices(
    model: *const Model,
    frames: *const c_void,
    skeleton: *const c_void,
    positions: *mut Vec3,
) {
    use core::ptr::null_mut as none;
    // SAFETY: the caller guarantees this.
    unsafe {
        if let Some(animate) = (*model).animate {
            animate(model, frames, skeleton, positions, none(), none(), none());
        }
    }
}
