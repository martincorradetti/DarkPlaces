use dp_ffi::cd_shared::*;
use dp_oracle::cd_shared::*;
use dp_oracle::console;
use dp_oracle::dpvsimpledecode::oracle_set_video_channel;

use crate::Bench;

/// What the engine does in each frame, and what a new map does. Files only cost what the made-up
/// engine takes for them.
pub fn run(bench: &Bench) {
    // SAFETY: nothing else uses the player, and all are C strings.
    unsafe {
        c_CDAudio_Init();
        CDAudio_Init();
        oracle_set_video_channel(7);
        oracle_set_music(c"\nmusic/cdtracks/track07.ogg\n".as_ptr(), 1.0, 1.0);
        c_CDAudio_Play(7, true);
        CDAudio_Play(7, true);
        c_CDAudio_Update();
        CDAudio_Update();
        console();
        bench.compare("CDAudio_Update", &mut || c_CDAudio_Update(), &mut || {
            CDAudio_Update()
        });
        bench.compare(
            "CDAudio_Play",
            &mut || {
                c_CDAudio_Play(7, true);
                console();
            },
            &mut || {
                CDAudio_Play(7, true);
                console();
            },
        );
    }
}
