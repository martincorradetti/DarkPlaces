use std::ptr::null_mut;

use dp_ffi::collision::{Collision_Init, Trace};
use dp_ffi::mod_skeletal::FrameBlend;
use dp_ffi::model::Model;
use dp_ffi::model_alias::*;
use dp_math::matrix::Matrix;
use dp_oracle::collision::c_Collision_Init;
use dp_oracle::files::with_files;
use dp_oracle::model_alias::*;
use dp_oracle::model_sprite::oracle_model_size;
use dp_oracle::models::{Counts, Format};
use dp_oracle::{Rng, console};

use crate::Bench;

/// A model from each version, and the file.
struct Models {
    functions: [Load; 2],
    file: Vec<u8>,
    copy: Vec<u8>,
    animations: Option<Vec<u8>>,
    memory: [Vec<u64>; 2],
}

impl Models {
    /// About as large as a player.
    fn new(format: Format, functions: [Load; 2]) -> Self {
        let skeletal = !matches!(format, Format::Mdl | Format::Md2 | Format::Md3);
        let counts = Counts {
            surfaces: 2,
            vertices: 1000,
            triangles: 700,
            bones: if skeletal { 60 } else { 4 },
            frames: 30,
        };
        // SAFETY: nothing is loaded now.
        let size = unsafe { oracle_model_size() }.div_ceil(8);
        // Random files aren't always correct. It has to move, so that traces need its vertices.
        for seed in 1.. {
            let (file, animations) = format.file(&mut Rng(seed), counts);
            let mut models = Self {
                functions,
                file,
                copy: Vec::new(),
                animations,
                memory: [vec![0; size], vec![0; size]],
            };
            if [0, 1].iter().all(|&version| models.load(version)) && models.model(1).mesh.animated {
                return models;
            }
        }
        unreachable!()
    }

    /// Whether it worked.
    fn load(&mut self, version: usize) -> bool {
        // The C version changes numbers in it.
        self.copy.clone_from(&self.file);
        self.copy.push(0);
        let (file, function) = (&mut self.copy, self.functions[version]);
        let length = self.file.len();
        let files = self
            .animations
            .as_deref()
            .map(|file| (c"bench.psa", Some(file)));
        let model = self.memory[version].as_mut_ptr().cast();
        let failed = with_files(files.as_slice(), || {
            // SAFETY: there is a whole model, and the file has one byte more than it says.
            unsafe {
                oracle_program_memory(version as i32, &mut 0, true);
                let buffer = file.as_mut_ptr();
                let end = buffer.add(length).cast();
                let name = c"bench.psk".as_ptr();
                oracle_load_alias(function, model, version as i32, name, buffer.cast(), end)
            }
        });
        console();
        !failed && self.model(version).mesh.vertex_count > 0
    }

    fn model(&self, version: usize) -> &Model {
        // SAFETY: it is one, or cleared.
        unsafe { &*self.memory[version].as_ptr().cast() }
    }
}

fn frames() -> [FrameBlend; 8] {
    std::array::from_fn(|i| FrameBlend {
        frame: i as i32 + 3,
        share: [0.75, 0.25, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0][i],
    })
}

fn animate(model: &Model, frames: &[FrameBlend; 8], out: &mut [Vec<[f32; 3]>; 4]) {
    let [positions, normals, tangents, bitangents] = out.each_mut().map(|x| x.as_mut_ptr());
    let function = model.animate.expect("all have one");
    let frames = frames.as_ptr().cast();
    // SAFETY: there is room for all vertices.
    unsafe {
        function(
            model,
            frames,
            null_mut(),
            positions,
            normals,
            tangents,
            bitangents,
        )
    };
}

fn trace(model: &Model, frames: &[FrameBlend; 8]) {
    let mut trace = Trace::new();
    let function = model.trace_line.expect("all have one");
    // SAFETY: the model is loaded, and the function only reads it.
    unsafe {
        function(
            (&raw const *model).cast_mut(),
            frames.as_ptr().cast(),
            null_mut(),
            (&raw mut trace).cast(),
            &[-100.0, 3.0, 4.0],
            &[100.0, 5.0, 2.0],
            1,
            0,
            0,
        );
    }
    std::hint::black_box(trace.fraction);
}

pub fn run(bench: &Bench) {
    // SAFETY: only one benchmark runs at a time.
    unsafe {
        c_Collision_Init();
        Collision_Init();
        c_Mod_AliasInit();
        Mod_AliasInit();
        oracle_set_aliases(1, 1, 1, c"".as_ptr(), 0, 0, false);
    }
    let formats: [(&str, Format, [Load; 2]); 7] = [
        ("MDL", Format::Mdl, [c_Mod_IDP0_Load, Mod_IDP0_Load]),
        ("MD2", Format::Md2, [c_Mod_IDP2_Load, Mod_IDP2_Load]),
        ("MD3", Format::Md3, [c_Mod_IDP3_Load, Mod_IDP3_Load]),
        (
            "ZYM",
            Format::Zym,
            [c_Mod_ZYMOTICMODEL_Load, Mod_ZYMOTICMODEL_Load],
        ),
        (
            "DPM",
            Format::Dpm,
            [c_Mod_DARKPLACESMODEL_Load, Mod_DARKPLACESMODEL_Load],
        ),
        ("PSK", Format::Psk, [c_Mod_PSKMODEL_Load, Mod_PSKMODEL_Load]),
        (
            "IQM",
            Format::Iqm,
            [c_Mod_INTERQUAKEMODEL_Load, Mod_INTERQUAKEMODEL_Load],
        ),
    ];
    let frames = frames();
    for (name, format, functions) in formats {
        let models = std::cell::RefCell::new(Models::new(format, functions));
        let load = |version: usize| assert!(models.borrow_mut().load(version));
        bench.compare(
            &format!("model_alias.c, load {name}"),
            &mut || load(0),
            &mut || load(1),
        );

        let models = models.borrow();
        let count = models.model(1).mesh.vertex_count as usize;
        let mut out = [(); 4].map(|()| vec![[0.0; 3]; count]);
        let mut other = out.clone();
        // MD2 has the same functions as MDL, and the others with bones have the same as IQM.
        if matches!(format, Format::Mdl | Format::Md3 | Format::Iqm) {
            bench.compare(
                &format!("model_alias.c, move the vertices of {name}"),
                &mut || animate(models.model(0), &frames, &mut out),
                &mut || animate(models.model(1), &frames, &mut other),
            );
            bench.compare(
                &format!("model_alias.c, line through {name}"),
                &mut || trace(models.model(0), &frames),
                &mut || trace(models.model(1), &frames),
            );
        }
        if matches!(format, Format::Md3 | Format::Iqm) {
            let mut matrix = Matrix([[0.0; 4]; 4]);
            let mut other = matrix;
            // SAFETY: the models are loaded, and the rest exists.
            bench.compare(
                &format!("Mod_Alias_GetTagMatrix, {name}"),
                &mut || unsafe {
                    let model = models.model(0);
                    c_Mod_Alias_GetTagMatrix(model, frames.as_ptr(), null_mut(), 2, &mut matrix);
                },
                &mut || unsafe {
                    let model = models.model(1);
                    Mod_Alias_GetTagMatrix(model, frames.as_ptr(), null_mut(), 2, &mut other);
                },
            );
        }
    }
    // SAFETY: nothing uses the models any more.
    unsafe {
        oracle_program_memory(0, &mut 0, true);
        oracle_program_memory(1, &mut 0, true);
    }
}
