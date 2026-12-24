use dp_ffi::cap_avi::*;
use dp_oracle::cap_avi::*;
use dp_oracle::{Rng, console};

use crate::Bench;

const WIDTH: usize = 640;
const HEIGHT: usize = 480;

/// Records videos. Writing to the file takes hardly any time here.
pub fn run(bench: &Bench) {
    let mut rng = Rng(1);
    let mut picture: Vec<u8> = (0..WIDTH * HEIGHT * 4).map(|_| rng.bits() as u8).collect();
    let picture = picture.as_mut_ptr();
    let sound = vec![[0.3; 8]; SOUND_BLOCK];
    let (scale, range) = colors(1.0);
    let versions = [
        c_SCR_CaptureVideo_Avi_BeginVideo,
        SCR_CaptureVideo_Avi_BeginVideo,
    ];
    // How many pictures with how many copies there are, and how many sounds after each one.
    for (name, pictures, copies, sounds) in [
        ("AVI, start and end", 0, 0, 0),
        ("AVI, 640 x 480, not written", 1, 0, 0),
        ("AVI, 1000 sounds", 1, 0, 1000),
    ] {
        let [mut c, mut rust] = versions.map(|begin| {
            let (scale, range, sound) = (&scale, &range, &sound);
            // SAFETY: only this thread uses the video, and all sizes are right.
            move || unsafe {
                let (name, version) = (c"video/bench".as_ptr(), c"DarkPlaces".as_ptr());
                let (width, height) = (WIDTH as i32, HEIGHT as i32);
                oracle_prepare_video(
                    name,
                    width,
                    height,
                    30.0,
                    1,
                    48000,
                    width,
                    height,
                    1.0,
                    version,
                    false,
                    1 << 40,
                    0,
                );
                oracle_set_colors(&**scale, &**range);
                begin();
                for _ in 0..pictures {
                    oracle_add_picture(copies, picture);
                    for _ in 0..sounds {
                        oracle_add_sound(sound.as_ptr(), sound.len());
                    }
                }
                oracle_end_video();
                oracle_free_video();
                console();
            }
        });
        bench.compare(name, &mut c, &mut rust);
    }
}
