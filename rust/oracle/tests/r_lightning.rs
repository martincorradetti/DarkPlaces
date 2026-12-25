//! `r_lightning.c` against its Rust replacement: the same textures, polygons, messages
//! and random numbers, in the same order.

use std::ffi::{c_int, c_void};
use std::sync::{Mutex, PoisonError};

use dp_ffi::r_lightning::*;
use dp_ffi::r_modules::{R_Modules_NewMap, R_Modules_Shutdown, R_Modules_Start};
use dp_math::vector::Vec3;
use dp_oracle::fractalnoise::{rand, srand};
use dp_oracle::{Rng, console, r_lightning::*, r_modules::*};

/// Settings, textures and random numbers are the same for all threads.
static ENGINE: Mutex<()> = Mutex::new(());

/// The settings of both versions: thickness, scrolling, distance, three colors, and
/// whether to use the texture of a file.
fn settings() -> [[*mut c_void; 2]; 7] {
    macro_rules! pairs {
        ($($c:ident $rust:ident,)*) => {
            [$([(&raw mut $c).cast(), (&raw const $rust).cast_mut().cast()],)*]
        };
    }
    pairs![
        c_r_lightningbeam_thickness r_lightningbeam_thickness,
        c_r_lightningbeam_scroll r_lightningbeam_scroll,
        c_r_lightningbeam_repeatdistance r_lightningbeam_repeatdistance,
        c_r_lightningbeam_color_red r_lightningbeam_color_red,
        c_r_lightningbeam_color_green r_lightningbeam_color_green,
        c_r_lightningbeam_color_blue r_lightningbeam_color_blue,
        c_r_lightningbeam_qmbtexture r_lightningbeam_qmbtexture,
    ]
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Restart,
    NewMap,
    Change(usize, f32),
    Beam {
        time: f64,
        viewer: Vec3,
        start: Vec3,
        end: Vec3,
        /// Whether there is a file with a texture.
        found: bool,
    },
}

/// Does the actions with one version, and returns everything that was printed.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn run(version: usize, seed: u32, actions: &[Action]) -> String {
    let rust = version == 1;
    // SAFETY: the caller guarantees this. A beam (`beam_t`) starts with the number of its
    // entity, and only the made-up engine reads it.
    unsafe {
        let [init, start, stop, new_map]: [unsafe extern "C" fn(); 4] = if rust {
            [
                R_LightningBeams_Init,
                R_Modules_Start,
                R_Modules_Shutdown,
                R_Modules_NewMap,
            ]
        } else {
            [
                c_R_LightningBeams_Init,
                c_R_Modules_Start,
                c_R_Modules_Shutdown,
                c_R_Modules_NewMap,
            ]
        };
        clear_modules();
        srand(seed);
        init();
        start();
        for (number, &action) in actions.iter().enumerate() {
            match action {
                Action::Restart => {
                    stop();
                    start();
                }
                Action::NewMap => new_map(),
                Action::Change(setting, value) => {
                    oracle_change_value(settings()[setting][version], value);
                }
                Action::Beam {
                    time,
                    viewer,
                    start,
                    end,
                    found,
                } => {
                    oracle_set_lightning(time, &viewer, &start, &end, found);
                    let beam = [number as c_int; 16];
                    let add = if rust {
                        CL_Beam_AddPolygons
                    } else {
                        c_CL_Beam_AddPolygons
                    };
                    add(beam.as_ptr().cast());
                    // The next beam gets its own surface, even with the same material.
                    add(beam.as_ptr().cast());
                    oracle_print_beams();
                }
            }
        }
        new_map();
        stop();
        new_map();
        format!("{}random {}", String::from_utf8(console()).unwrap(), rand())
    }
}

/// A place in a map, often one that is easy to describe.
fn place(rng: &mut Rng) -> Vec3 {
    let round = rng.below(4) == 0;
    std::array::from_fn(|_| {
        let x = (rng.signed() * 4096.0) as f32;
        if round {
            (x / 1024.0).round() * 64.0
        } else {
            x
        }
    })
}

/// A beam, sometimes an unusual one. The time doesn't go so far that the scrolling
/// texture is at a place that is no whole number of C.
fn beam(rng: &mut Rng) -> Action {
    let start = place(rng);
    let end = match rng.below(8) {
        0 => start,                                  // has no direction
        1 => [start[0], start[1], start[2] + 600.0], // straight up
        _ => place(rng),
    };
    let viewer = match rng.below(8) {
        0 => start,
        1 => std::array::from_fn(|i| 2.0 * end[i] - start[i]), // looks along the beam
        _ => place(rng),
    };
    Action::Beam {
        time: match rng.below(8) {
            0 => 0.0,
            1 => rng.below(100) as f64,
            2 => rng.signed() * 1e6,
            _ => rng.signed().abs() * 3600.0,
        },
        viewer,
        start,
        end,
        found: rng.below(2) == 0,
    }
}

fn change(rng: &mut Rng) -> Action {
    let setting = rng.below(7);
    let wide = (rng.signed() * 40.0) as f32;
    let value = match setting {
        0 | 1 => [0.0, 1.0, wide, wide / 100.0][rng.below(4)],
        2 => [0.0, 64.0, 1024.0, 10.0 * wide][rng.below(4)],
        6 => rng.below(3) as f32 - 1.0,
        _ => rng.signed() as f32,
    };
    Action::Change(setting, value)
}

#[test]
fn settings_match() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: this thread has the lock.
    unsafe {
        clear_modules();
        c_R_LightningBeams_Init();
        R_LightningBeams_Init();
        for [c, rust] in settings() {
            assert!(oracle_same_setting(c, rust));
        }
    }
    console();
}

#[test]
fn beams_match() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(82);
    let mut seen = Vec::new();
    for case in 0..40_000 {
        let actions: Vec<_> = (0..1 + rng.below(12))
            .map(|_| match rng.below(20) {
                0 => Action::Restart,
                1 | 2 => Action::NewMap,
                3..9 => change(&mut rng),
                _ => beam(&mut rng),
            })
            .collect();
        let seed = rng.bits() as u32;
        // SAFETY: this thread has the lock.
        let [c, rust] = [0, 1].map(|version| unsafe { run(version, seed, &actions) });
        let different = c.lines().zip(rust.lines()).find(|(c, rust)| c != rust);
        assert_eq!(different, None, "case {case}: {actions:?}");
        assert_eq!(c.len(), rust.len());
        // On Windows, C prints all digits of these numbers.
        seen.push(c.replace(".0000000000000p", "p"));
    }
    for (what, at_least) in [
        ("internal lightningbeam", 30_000),
        ("surface \"cl_beams_builtintexture\" with image 1", 30_000),
        // Without the file, another picture is shown.
        (
            "surface \"textures/particles/lightning\" with image 0",
            2_000,
        ),
        // With it, the setting is changed back.
        ("r_lightningbeam_qmbtexture to 0", 2_000),
        ("surface \"textures/particles/lightning\" with image 2", 100),
        ("keep image 0\nkeep image 1", 1_000),
        ("keep image 2\nkeep image 1", 1_000),
        (" nan", 10_000),
        (" inf", 100),
        ("texture -0x0p+0 0x0p+0", 500), // the start of the texture at time 0
    ] {
        let count = seen.iter().filter(|text| text.contains(what)).count();
        assert!(count >= at_least, "{what}: {count}");
    }
    let vertices: usize = seen
        .iter()
        .map(|text| text.matches("position").count())
        .sum();
    assert!(vertices > 1_000_000, "{vertices}");
}
