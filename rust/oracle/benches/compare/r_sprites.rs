use dp_ffi::meshqueue::{R_MeshQueue_BeginScene, R_MeshQueue_RenderTransparent};
use dp_ffi::model_sprite::*;
use dp_ffi::r_sprites::R_Model_Sprite_Draw;
use dp_math::matrix::Matrix;
use dp_math::plane::Plane;
use dp_oracle::meshqueue::*;
use dp_oracle::model_sprite::*;
use dp_oracle::r_lightning::oracle_change_value;
use dp_oracle::r_sprites::*;

use crate::Bench;

/// Adds four sprites to the queue and draws them, but only with a made-up renderer.
pub fn run(bench: &Bench) {
    let side = |normal| Plane {
        normal,
        dist: 0.0,
        axis: 3,
        signs: 0,
    };
    let scene = Scene {
        axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        slope: [1.0, 0.75],
        frustum: [
            side([0.7, 0.7, 0.0]),
            side([0.7, -0.7, 0.0]),
            side([0.6, 0.0, 0.8]),
            side([0.6, 0.0, -0.8]),
        ],
        pixels: [1024, 768],
        units: [1024, 768],
        quiet: 1,
        ..Scene::default()
    };
    // SAFETY: nothing else uses it.
    unsafe {
        oracle_set_sorting(0, 1024, 0, 8192);
        oracle_set_sprite_scene(&scene);
        for setting in [
            (&raw mut c_r_track_sprites).cast(),
            (&raw mut c_r_track_sprites_flags).cast(),
            (&raw mut c_r_track_sprites_scalew).cast(),
            (&raw mut c_r_track_sprites_scaleh).cast(),
            (&raw mut c_r_labelsprites_scale).cast(),
            (&raw mut c_r_labelsprites_roundtopixels).cast(),
            (&raw const r_track_sprites).cast_mut().cast(),
            (&raw const r_track_sprites_flags).cast_mut().cast(),
            (&raw const r_track_sprites_scalew).cast_mut().cast(),
            (&raw const r_track_sprites_scaleh).cast_mut().cast(),
            (&raw const r_labelsprites_scale).cast_mut().cast(),
            (&raw const r_labelsprites_roundtopixels).cast_mut().cast(),
        ] {
            oracle_change_value(setting, 1.0);
        }
    }
    for (name, kind, height) in [
        ("4 sprites", 2, 0.0),
        ("4 labels in view", 5, 0.0),
        ("4 labels out of view", 5, 900.0),
        ("4 overhead sprites", 7, 0.0),
    ] {
        let mut blends = [Blend::default(); 8];
        blends[0].part = 1.0;
        let sprite = Sprite {
            kind,
            pictures: 1,
            extents: [[16.0, -16.0, 0.0, 32.0]; 4],
            materials: [0x20; 4],
            shown: [0; 4],
            matrix: Matrix::translation([500.0, 20.0, height]),
            scale: 1.0,
            alpha: 1.0,
            color: [1.0; 3],
            flags: 0,
            blends,
        };
        // SAFETY: as above. The sprites stay as they are while they are drawn.
        unsafe {
            let sprites = [0, 1, 2, 3].map(|number| oracle_set_sprite(number, &sprite));
            bench.compare(
                name,
                &mut || {
                    c_R_MeshQueue_BeginScene();
                    for sprite in sprites {
                        c_R_Model_Sprite_Draw(sprite);
                    }
                    c_R_MeshQueue_RenderTransparent();
                },
                &mut || {
                    R_MeshQueue_BeginScene();
                    for sprite in sprites {
                        R_Model_Sprite_Draw(sprite);
                    }
                    R_MeshQueue_RenderTransparent();
                },
            );
        }
    }
}
