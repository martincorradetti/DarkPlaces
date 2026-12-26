//! Times each original C function and its Rust replacement on the same input.
//!
//!     cargo bench [-- <filter>]
//!
//! The two versions alternate, and each figure is the fastest of many samples,
//! which is the estimate least disturbed by other work on the machine.

use std::time::{Duration, Instant};

mod bih;
mod cap_avi;
mod cap_ogg;
mod cd_shared;
mod cl_collision;
mod cl_demo;
mod cl_ents;
mod cl_ents4;
mod cl_ents5;
mod cl_ents_nq;
mod cl_ents_qw;
mod collision;
mod com_crc16;
mod com_ents;
mod com_ents4;
mod com_game;
mod com_infostring;
mod com_msg;
mod csprogs;
mod curves;
mod cvar;
mod dpvsimpledecode;
mod filematch;
mod fractalnoise;
mod fs_files;
mod gl_rmain_framedata;
mod hmac;
mod image;
mod mathlib;
mod matrixlib;
mod mdfour;
mod meshqueue;
mod mod_skeletal;
mod model_alias;
mod model_brush_bsp;
mod model_brush_hulls;
mod model_brush_quake3;
mod model_brush_trace;
mod model_brush_tree;
mod model_shared_geometry;
mod model_shared_materials;
mod model_shared_mesh;
mod model_sprite;
mod palette;
mod phys;
mod polygon;
mod portals;
mod protocol;
mod prvm_cmds_buffers;
mod prvm_edict_entities;
mod prvm_edict_loader;
mod prvm_edict_strings;
mod prvm_exec;
mod r_explosion;
mod r_lightning;
mod r_modules;
mod r_sky;
mod r_sprites;
mod r_stats;
mod snd_mem;
mod snd_mix;
mod snd_ogg;
mod snd_sdl;
mod snd_wav;
mod snd_xmp;
mod sv_demo;
mod sv_ents;
mod sv_ents4;
mod sv_ents5;
mod sv_ents_csqc;
mod sv_ents_nq;
mod sv_move;
mod sv_save;
mod svbsp;
mod taskqueue;
mod thread_sdl;
mod utf8lib;
mod wad;
mod world;
mod zone;

const SAMPLES: usize = 200;
const SAMPLE_TIME: Duration = Duration::from_micros(500);

fn sample(calls: u32, f: &mut dyn FnMut()) -> f64 {
    let start = Instant::now();
    for _ in 0..calls {
        f();
    }
    start.elapsed().as_nanos() as f64 / f64::from(calls)
}

struct Bench {
    filter: Option<String>,
}

impl Bench {
    fn compare(&self, name: &str, c: &mut dyn FnMut(), rust: &mut dyn FnMut()) {
        if self.filter.as_ref().is_some_and(|f| !name.contains(f)) {
            return;
        }
        let mut calls = 1;
        while sample(calls, c) * f64::from(calls) < SAMPLE_TIME.as_nanos() as f64 {
            calls *= 2;
        }
        let (mut best_c, mut best_rust) = (f64::INFINITY, f64::INFINITY);
        for _ in 0..SAMPLES {
            best_c = best_c.min(sample(calls, c));
            best_rust = best_rust.min(sample(calls, rust));
        }
        println!(
            "{name:<34} C {best_c:>12.1} ns   Rust {best_rust:>12.1} ns   {:>+6.1}%",
            (best_rust / best_c - 1.0) * 100.0
        );
    }
}

fn main() {
    // cargo passes --bench; anything else that isn't a flag is the filter.
    let filter = std::env::args().skip(1).find(|arg| !arg.starts_with('-'));
    let bench = Bench { filter };
    bih::run(&bench);
    cap_avi::run(&bench);
    cap_ogg::run(&bench);
    cd_shared::run(&bench);
    cl_collision::run(&bench);
    cl_demo::run(&bench);
    cl_ents::run(&bench);
    cl_ents4::run(&bench);
    cl_ents5::run(&bench);
    cl_ents_nq::run(&bench);
    cl_ents_qw::run(&bench);
    collision::run(&bench);
    com_crc16::run(&bench);
    com_ents::run(&bench);
    com_ents4::run(&bench);
    com_game::run(&bench);
    com_infostring::run(&bench);
    com_msg::run(&bench);
    csprogs::run(&bench);
    curves::run(&bench);
    cvar::run(&bench);
    dpvsimpledecode::run(&bench);
    filematch::run(&bench);
    fractalnoise::run(&bench);
    fs_files::run(&bench);
    gl_rmain_framedata::run(&bench);
    hmac::run(&bench);
    image::run(&bench);
    mathlib::run(&bench);
    matrixlib::run(&bench);
    mdfour::run(&bench);
    meshqueue::run(&bench);
    mod_skeletal::run(&bench);
    model_alias::run(&bench);
    model_brush_bsp::run(&bench);
    model_brush_hulls::run(&bench);
    model_brush_trace::run(&bench);
    model_brush_quake3::run(&bench);
    model_brush_tree::run(&bench);
    model_shared_geometry::run(&bench);
    model_shared_materials::run(&bench);
    model_shared_mesh::run(&bench);
    model_sprite::run(&bench);
    palette::run(&bench);
    phys::run(&bench);
    polygon::run(&bench);
    portals::run(&bench);
    protocol::run(&bench);
    prvm_cmds_buffers::run(&bench);
    prvm_edict_entities::run(&bench);
    prvm_edict_loader::run(&bench);
    prvm_edict_strings::run(&bench);
    prvm_exec::run(&bench);
    r_explosion::run(&bench);
    r_lightning::run(&bench);
    r_modules::run(&bench);
    r_sprites::run(&bench);
    r_sky::run(&bench);
    r_stats::run(&bench);
    snd_mem::run(&bench);
    snd_mix::run(&bench);
    snd_ogg::run(&bench);
    snd_sdl::run(&bench);
    snd_wav::run(&bench);
    snd_xmp::run(&bench);
    sv_demo::run(&bench);
    sv_ents::run(&bench);
    sv_ents4::run(&bench);
    sv_ents5::run(&bench);
    sv_ents_csqc::run(&bench);
    sv_ents_nq::run(&bench);
    sv_move::run(&bench);
    sv_save::run(&bench);
    svbsp::run(&bench);
    taskqueue::run(&bench);
    thread_sdl::run(&bench);
    utf8lib::run(&bench);
    wad::run(&bench);
    world::run(&bench);
    zone::run(&bench);
}
