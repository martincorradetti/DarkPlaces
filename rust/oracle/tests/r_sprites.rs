//! `r_sprites.c` against its Rust replacement: the same pictures in the same order. The
//! queue of the renderer is the real one of each version.

use std::ffi::{c_int, c_void};
use std::sync::{Mutex, PoisonError};

use dp_ffi::meshqueue::{R_MeshQueue_BeginScene, R_MeshQueue_RenderTransparent};
use dp_ffi::model_sprite::*;
use dp_ffi::r_sprites::{MAX_BLENDS, R_Model_Sprite_Draw};
use dp_math::angles::Axes;
use dp_math::matrix::Matrix;
use dp_math::plane::Plane;
use dp_math::vector::{Vec3, dot};
use dp_oracle::r_lightning::oracle_change_value;
use dp_oracle::{Rng, console, meshqueue::*, model_sprite::*, r_sprites::*};

/// The scene and the settings are the same for all threads.
static ENGINE: Mutex<()> = Mutex::new(());

/// `SPR_`
const LABEL: c_int = 5;
const OVERHEAD: c_int = 7;

/// `MATERIALFLAG_`
const FULLBRIGHT: c_int = 0x20;
const SHORT_DEPTH_RANGE: c_int = 0x2_0000;

const SETTINGS: usize = 10;

/// The settings of both versions.
fn settings() -> [[*mut c_void; SETTINGS]; 2] {
    macro_rules! settings {
        ($($c:ident $rust:ident,)*) => {
            [[$((&raw mut $c).cast()),*], [$((&raw const $rust).cast_mut().cast()),*]]
        };
    }
    settings! {
        c_r_labelsprites_scale r_labelsprites_scale,
        c_r_labelsprites_roundtopixels r_labelsprites_roundtopixels,
        c_r_track_sprites r_track_sprites,
        c_r_track_sprites_flags r_track_sprites_flags,
        c_r_track_sprites_scalew r_track_sprites_scalew,
        c_r_track_sprites_scaleh r_track_sprites_scaleh,
        c_r_overheadsprites_perspective r_overheadsprites_perspective,
        c_r_overheadsprites_pushback r_overheadsprites_pushback,
        c_r_overheadsprites_scalex r_overheadsprites_scalex,
        c_r_overheadsprites_scaley r_overheadsprites_scaley,
    }
}

const DEFAULTS: [f32; SETTINGS] = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 5.0, 15.0, 1.0, 1.0];

/// Draws the sprites with both versions, and returns what they printed.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn draw(scene: &Scene, values: &[f32; SETTINGS], sprites: &[Sprite]) -> [String; 2] {
    type Version = (
        unsafe extern "C" fn(),
        unsafe extern "C" fn(*mut c_void),
        unsafe extern "C" fn(),
    );
    let versions: [Version; 2] = [
        (
            c_R_MeshQueue_BeginScene,
            c_R_Model_Sprite_Draw,
            c_R_MeshQueue_RenderTransparent,
        ),
        (
            R_MeshQueue_BeginScene,
            R_Model_Sprite_Draw,
            R_MeshQueue_RenderTransparent,
        ),
    ];
    let mut version = 0;
    versions.map(|(begin, add, render)| {
        // SAFETY: the caller guarantees this.
        unsafe {
            oracle_set_sorting(0, 1024, 0, 8192);
            for (&setting, &value) in settings()[version].iter().zip(values) {
                oracle_change_value(setting, value);
            }
            version += 1;
            oracle_set_sprite_scene(scene);
            begin();
            for (number, sprite) in sprites.iter().enumerate() {
                add(oracle_set_sprite(number as c_int, sprite));
            }
            let left = oracle_catch_call(render);
            let text = String::from_utf8(console()).unwrap();
            format!("{text}left {left}, forgotten {}", oracle_entity_forgotten())
        }
    })
}

/// The sides of what is in view.
fn frustum(origin: Vec3, [forward, left, up]: [Vec3; 3], slope: [f32; 2]) -> [Plane; 4] {
    [
        (left, slope[0], 1.0),
        (left, slope[0], -1.0),
        (up, slope[1], 1.0),
        (up, slope[1], -1.0),
    ]
    .map(|(axis, slope, sign)| {
        let length = (1.0 + slope * slope).sqrt();
        let normal = std::array::from_fn(|i| (forward[i] * slope + sign * axis[i]) / length);
        let mut plane = Plane {
            normal,
            dist: dot(normal, origin),
            ..Plane::default()
        };
        plane.classify();
        plane
    })
}

fn place(rng: &mut Rng, size: f64) -> Vec3 {
    std::array::from_fn(|_| (rng.signed() * size) as f32)
}

fn number(rng: &mut Rng, least: f64, most: f64) -> f32 {
    (least + rng.signed().abs() * (most - least)) as f32
}

fn scene(rng: &mut Rng) -> Scene {
    let origin = if rng.below(8) == 0 {
        [0.0; 3]
    } else {
        place(rng, 1000.0)
    };
    let angles = match rng.below(8) {
        0 => [0.0; 3],
        1 => [90.0, 0.0, 0.0],
        2 => [0.0, 90.0 * rng.below(4) as f32, 0.0],
        _ => place(rng, 180.0),
    };
    let Axes {
        forward, left, up, ..
    } = Axes::new(angles);
    let axes = [forward, left, up];
    let slope = [number(rng, 0.2, 2.0), number(rng, 0.2, 1.5)];
    let mut sides = frustum(origin, axes, slope);
    if rng.below(8) == 0 {
        // Its normal is an axis.
        let axis = rng.below(3);
        let mut normal = [0.0; 3];
        normal[axis] = 1.0;
        sides[rng.below(4)] = Plane {
            normal,
            dist: origin[axis] + number(rng, -100.0, 100.0),
            axis: axis as c_int,
            signs: 0,
        };
    }
    let pixels = [
        320 + rng.below(3000) as c_int,
        200 + rng.below(2000) as c_int,
    ];
    let units = match rng.below(3) {
        0 => pixels,
        1 => [640, 480],
        _ => [
            160 + rng.below(3000) as c_int,
            120 + rng.below(2000) as c_int,
        ],
    };
    Scene {
        origin,
        axes,
        slope,
        frustum: sides,
        pixels,
        units,
        reflection: (rng.below(8) == 0).into(),
        edges: (rng.below(6) == 0).into(),
        patience: if rng.below(10) == 0 {
            1 + rng.below(6) as c_int
        } else {
            0
        },
        quiet: 0,
    }
}

fn setting_values(rng: &mut Rng) -> [f32; SETTINGS] {
    let mut values = DEFAULTS;
    for value in &mut values {
        *value = match rng.below(6) {
            0 => 0.0,
            1 => rng.below(4) as f32,
            2 | 3 => *value * number(rng, 0.1, 4.0),
            _ => *value,
        };
    }
    // These are only used as whole numbers.
    values[1] = (rng.below(4) > 0).into();
    values[2] = (rng.below(6) > 0).into();
    values[3] = rng.below(4) as f32;
    values
}

fn sprite(rng: &mut Rng, scene: &Scene) -> Sprite {
    let pictures = 1 + rng.below(4);
    let [forward, left, up] = scene.axes;
    let [x, y, z] = match rng.below(12) {
        // Nudged to where the viewer is, and right beside.
        0 => [1.0, 0.0, 0.0],
        1 => [1.0, rng.signed(), rng.signed()],
        // Exactly behind.
        2 => [-100.0, 0.0, 0.0],
        // In front.
        3..6 => [
            20.0 + rng.signed().abs() * 500.0,
            rng.signed() * 20.0,
            rng.signed() * 20.0,
        ],
        _ => std::array::from_fn(|_| rng.signed() * 500.0),
    }
    .map(|x| x as f32);
    let origin = std::array::from_fn(|i| {
        f64::from(scene.origin[i] + forward[i] * x + left[i] * y + up[i] * z)
    });
    let scale = match rng.below(4) {
        0 => number(rng, 0.0, 5.0),
        _ => 1.0,
    };
    let angles = place(rng, 180.0).map(f64::from);
    let extents = std::array::from_fn(|_| {
        let [width, height] = [1.0, 1.0].map(|x: f32| x * (1 + rng.below(64)) as f32);
        // Where in the picture the place of the sprite is.
        let [x, y] = std::array::from_fn(|_| match rng.below(4) {
            0 => 0.5,
            1 => 0.0,
            2 => 1.0,
            _ => rng.signed() as f32 * 1.5,
        });
        [
            height * (1.0 - y),
            -height * y,
            -width * x,
            width * (1.0 - x),
        ]
    });
    let count = 1 + rng.below(if scene.edges != 0 { 5 } else { MAX_BLENDS });
    let count = if rng.below(2) == 0 { 1 } else { count };
    let mut blends = [Blend::default(); MAX_BLENDS];
    for blend in &mut blends[..count] {
        blend.number = rng.below(pictures) as c_int;
        blend.part = match rng.below(5) {
            0 => 0.0,
            1 => 0.01,
            2 => number(rng, 0.0, 0.02),
            _ => number(rng, 0.0, 1.0),
        };
    }
    if rng.below(20) == 0 {
        blends[0].number = -1;
        blends[0].part = 0.0;
    }
    Sprite {
        // The first and the last don't exist.
        kind: rng.below(10) as c_int - 1,
        pictures: pictures as c_int,
        extents,
        materials: std::array::from_fn(|_| {
            rng.bits() as c_int & 0xffff | [0, FULLBRIGHT, SHORT_DEPTH_RANGE][rng.below(3)]
        }),
        shown: std::array::from_fn(|i| {
            if rng.below(4) == 0 {
                rng.below(pictures) as c_int
            } else {
                i as c_int
            }
        }),
        matrix: Matrix::entity(origin, angles, scale.into()),
        scale,
        alpha: number(rng, 0.0, 1.0),
        color: std::array::from_fn(|_| number(rng, 0.0, 2.0)),
        flags: [0, 0, 0x40, 0x10_0000, 0x10_0040][rng.below(5)] | rng.below(64) as c_int,
        blends,
    }
}

/// Which edge of the screen a label is put at: above, to the left, below or to the right.
/// `None` if it is in view.
fn edge(scene: &Scene, sprite: &Sprite) -> Option<usize> {
    let [forward, left, up] = scene.axes;
    let origin: Vec3 = std::array::from_fn(|i| sprite.matrix.0[i][3] - forward[i]);
    let mut sides = scene.frustum.iter();
    if !sides.any(|side| dot(origin, side.normal) - side.dist < -1.0 / 32.0) {
        return None;
    }
    let offset = std::array::from_fn(|i| origin[i] - scene.origin[i]);
    let x = dot(offset, left) * scene.slope[1];
    let y = dot(offset, up) * scene.slope[0];
    Some(match (x.abs() < y.abs(), x < 0.0, y < 0.0) {
        (true, _, false) => 0,
        (true, _, true) => 2,
        (false, false, _) => 1,
        (false, true, _) => 3,
    })
}

#[test]
fn sprites_match() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(84);
    let mut kinds = [0; 10];
    // For each way to turn them, and each edge.
    let mut tracked = [[0; 4]; 4];
    let mut seen = [0; 6];
    for case in 0..60_000 {
        let scene = scene(&mut rng);
        let values = setting_values(&mut rng);
        let sprites: Vec<_> = (0..1 + rng.below(4))
            .map(|_| sprite(&mut rng, &scene))
            .collect();
        // SAFETY: this thread has the lock.
        let [c, rust] = unsafe { draw(&scene, &values, &sprites) };
        let different = c.lines().zip(rust.lines()).find(|(c, rust)| c != rust);
        assert_eq!(
            different, None,
            "case {case}: {scene:?} {values:?} {sprites:?}"
        );
        assert_eq!(c.len(), rust.len());

        for (i, what) in ["left true", "forgotten false", "nan", "line", "unknown"]
            .iter()
            .enumerate()
        {
            seen[i] += c.matches(what).count();
        }
        seen[5] += usize::from(c.matches("draw picture").count() > sprites.len());
        for sprite in &sprites {
            // Whether one of its pictures is drawn, if nothing abandons the frame.
            let is_drawn = scene.patience == 0
                && sprite.blends[0].number >= 0
                && sprite.blends.iter().any(|blend| blend.part >= 0.01)
                && !((LABEL..OVERHEAD).contains(&sprite.kind) && scene.reflection != 0);
            if !is_drawn {
                continue;
            }
            kinds[(sprite.kind + 1) as usize] += 1;
            if (LABEL..OVERHEAD).contains(&sprite.kind) && values[2] != 0.0 {
                if let Some(edge) = edge(&scene, sprite) {
                    tracked[values[3] as usize][edge] += 1;
                }
            }
        }
    }
    assert!(kinds.iter().all(|&count| count > 8_000), "{kinds:?}");
    assert!(
        tracked.as_flattened().iter().all(|&count| count > 400),
        "{tracked:?}"
    );
    assert!(seen.iter().all(|&count| count > 500), "{seen:?}");
}
