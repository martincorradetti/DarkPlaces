use std::ffi::c_char;
use std::hint::black_box;
use std::ptr::null_mut;

use dp_ffi::snd_wav::{S_LoadWavFile, wav_fetcher};
use dp_ffi::sound::{Fetcher, Sfx};
use dp_oracle::{Rng, sound::*};

use crate::Bench;

/// One second of mono sound.
fn file(bits: u16) -> Vec<u8> {
    let data = Rng(92).bytes(22050 * usize::from(bits) / 8);
    let mut file = b"RIFF".to_vec();
    file.extend((data.len() as u32 + 36).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend([1, 0, 1, 0]);
    file.extend(22050_u32.to_le_bytes());
    file.extend([0; 6]);
    file.extend(bits.to_le_bytes());
    file.extend(b"data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    file
}

pub fn run(bench: &Bench) {
    for bits in [8, 16] {
        let file = file(bits);
        let mut sfx = new_sound("bench.wav");
        let name = c"bench.wav".as_ptr();
        // SAFETY: a complete sound that is only used here, and freed in the end. The
        // samples are in it.
        unsafe {
            oracle_set_sound_file(file.as_ptr(), file.len());
            let load = |function: unsafe extern "C" fn(*const c_char, *mut Sfx) -> bool| {
                let mut sfx = new_sound("bench.wav");
                assert!(function(name, &mut sfx));
                wav_fetcher.freesfx.unwrap()(&mut sfx);
            };
            bench.compare(
                &format!("S_LoadWavFile, {bits} bits, 1 s"),
                &mut || load(c_S_LoadWavFile),
                &mut || load(S_LoadWavFile),
            );
            let sfx = &raw mut sfx;
            assert!(S_LoadWavFile(name, sfx));
            let mut samples = [vec![0.0_f32; 4096], vec![0.0_f32; 4096]];
            let [c_samples, rust_samples] = &mut samples;
            let fetch = |fetcher: &Fetcher, samples: &mut [f32]| {
                let get = fetcher.getsamplesfloat.unwrap();
                get(null_mut(), sfx, 100, 1000, samples.as_mut_ptr());
                black_box(samples);
            };
            bench.compare(
                &format!("getsamplesfloat, {bits} bits, 1000"),
                &mut || fetch(&c_wav_fetcher, c_samples),
                &mut || fetch(&wav_fetcher, rust_samples),
            );
            wav_fetcher.freesfx.unwrap()(sfx);
            // The benchmarks of other files have their own.
            oracle_set_sound_file(std::ptr::null(), 0);
        }
    }
}
