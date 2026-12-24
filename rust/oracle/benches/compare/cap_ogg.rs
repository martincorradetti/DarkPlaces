use dp_ffi::cap_ogg::*;
use dp_oracle::cap_avi::*;
use dp_oracle::cap_ogg::*;
use dp_oracle::snd_ogg::oracle_set_library;
use dp_oracle::{Rng, console};

use crate::Bench;

const WIDTH: usize = 640;
const HEIGHT: usize = 480;

/// Records videos with libraries that do hardly anything.
pub fn run(bench: &Bench) {
    let mut rng = Rng(1);
    let mut picture: Vec<u8> = (0..WIDTH * HEIGHT * 4).map(|_| rng.bits() as u8).collect();
    let picture = picture.as_mut_ptr();
    let sound = vec![[0.3; 8]; 2048];
    let (scale, range) = colors(1.0);
    // SAFETY: nothing else uses the libraries, which are closed at the end.
    unsafe {
        oracle_set_library(4);
        oracle_set_encoder(1, -1, 0, false, true);
        c_SCR_CaptureVideo_Ogg_Init();
        SCR_CaptureVideo_Ogg_Init();
    }
    let versions = [
        c_SCR_CaptureVideo_Ogg_BeginVideo,
        SCR_CaptureVideo_Ogg_BeginVideo,
    ];
    // How many pictures there are, and how many sounds.
    for (name, pictures, sounds) in [
        ("Ogg, start and end", 0, 0),
        ("Ogg, 10 pictures, 640 x 480", 10, 0),
        ("Ogg, 1000 sounds", 0, 1000),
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
                oracle_set_speakers(2);
                oracle_set_colors(&**scale, &**range);
                oracle_set_encoder(1, -1, 0, false, true);
                begin();
                for _ in 0..pictures {
                    oracle_add_picture(1, picture);
                }
                for _ in 0..sounds {
                    oracle_add_sound(sound.as_ptr(), sound.len());
                }
                oracle_end_video();
                oracle_free_video();
                console();
            }
        });
        bench.compare(name, &mut c, &mut rust);
    }
    // SAFETY: as above.
    unsafe {
        c_SCR_CaptureVideo_Ogg_CloseDLL();
        SCR_CaptureVideo_Ogg_CloseDLL();
    }
}
