//! `model_alias.c` against its Rust replacement: the same models from random files of all seven
//! formats, the same messages, and the same vertices, bones, tags and traces in any pose.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::mem::offset_of;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::collision::{Collision_Init, Trace};
use dp_ffi::mod_skeletal::{FrameBlend, Skeleton};
use dp_ffi::model::{Bone, Mesh, Model, Scene, SkinFrame, Surface, Tag, Texture};
use dp_ffi::model_alias::*;
use dp_ffi::model_brush_trace::*;
use dp_math::matrix::Matrix;
use dp_math::vector::{Transform, Vec3};
use dp_model::alias::{ByteVertex, Md3Vertex};
use dp_oracle::collision::c_Collision_Init;
use dp_oracle::files::with_files;
use dp_oracle::mod_skeletal::oracle_debug_bone;
use dp_oracle::model_alias::*;
use dp_oracle::model_brush_trace::{
    c_Mod_CollisionBIH_PointSuperContents_Mesh, c_Mod_CollisionBIH_TraceBox,
    c_Mod_CollisionBIH_TraceBrush, c_Mod_CollisionBIH_TraceLine,
    c_Mod_CollisionBIH_TracePoint_Mesh,
};
use dp_oracle::model_sprite::{
    oracle_allocations, oracle_change_setting, oracle_error, oracle_model_size, oracle_same_setting,
};
use dp_oracle::models::{Counts, Format};
use dp_oracle::{Rng, console};

/// The model that is loaded and the settings are the same for all threads, so only one test runs at
/// a time. All settings have their default values at the start.
fn engine() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let guard = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: nothing else uses them now.
    unsafe {
        c_Collision_Init();
        Collision_Init();
        c_Mod_AliasInit();
        Mod_AliasInit();
        oracle_set_aliases(1, 1, 1, c"".as_ptr(), 0, 0, false);
        oracle_debug_bone(-1, 3, 100.0, [1.0; 3].as_ptr());
    }
    force_animated(c"");
    console();
    guard
}

/// Changes a setting of both versions.
macro_rules! set {
    ($c:ident, $rust:ident, $value:expr) => {{
        let value = $value as c_int;
        // SAFETY: nothing else uses them now.
        unsafe {
            oracle_change_setting((&raw mut $c).cast(), value);
            oracle_change_setting((&raw const $rust).cast_mut().cast(), value);
        }
    }};
}

/// Whether models count as moving, whatever they do. Nothing if that depends on them.
fn force_animated(text: &'static CStr) {
    let number = i32::from(text == c"1");
    set!(c_mod_alias_force_animated, mod_alias_force_animated, number);
    // SAFETY: nothing else uses the settings now, and the text always exists.
    unsafe {
        oracle_change_text((&raw mut c_mod_alias_force_animated).cast(), text.as_ptr());
        let setting = (&raw const mod_alias_force_animated).cast_mut();
        oracle_change_text(setting.cast(), text.as_ptr());
    }
}

#[test]
fn layouts_match() {
    let rust = [
        size_of::<Tag>(),
        offset_of!(Tag, transform),
        size_of::<ByteVertex>(),
        offset_of!(ByteVertex, normal),
        size_of::<Md3Vertex>(),
        offset_of!(Md3Vertex, pitch),
        offset_of!(Md3Vertex, yaw),
        size_of::<[[i8; 3]; 2]>(),
        3,
        size_of::<Vec3>(),
        offset_of!(Mesh, morph_frames),
        offset_of!(Mesh, md3_vertices),
        offset_of!(Mesh, byte_vertices),
        offset_of!(Mesh, morph_tangents),
        offset_of!(Mesh, morph_scales),
        offset_of!(Mesh, morph_scale),
        offset_of!(Mesh, morph_scale) + size_of::<Vec3>(),
        offset_of!(Model, skin_scenes),
        offset_of!(Model, tag_count),
        offset_of!(Model, tag_frames),
        offset_of!(Model, tags),
        offset_of!(Model, pose_count),
        offset_of!(Model, pose_scale),
        offset_of!(Model, pose_scale_inverse),
        offset_of!(Model, animate),
        offset_of!(Model, draw_debug),
        offset_of!(Model, draw_prepass),
        offset_of!(Model, shadow_functions),
        offset_of!(Model, shadow_functions) + size_of::<*const c_void>(),
        offset_of!(Model, draw_light),
        offset_of!(Model, point_contents),
        offset_of!(Model, no_blending),
        offset_of!(Model, effects),
        size_of::<Model>(),
        // `mod_alias`, `ST_RAND` and the flags, which load.rs repeats.
        3,
        1,
        0x40,
        0x200,
        0x4000,
        0x1,
        0x2,
        0x100,
        0x200,
        1,
        0x1000,
    ];
    let mut c = [0; 64];
    // SAFETY: there is room for them.
    let count = unsafe { oracle_alias_layout(c.as_mut_ptr()) };
    assert_eq!(rust, c[..count]);
}

#[test]
fn settings_match() {
    let _guard = engine();
    macro_rules! compare {
        ($($c:ident $rust:ident,)*) => {
            $(
                // SAFETY: both are settings.
                let same = unsafe {
                    oracle_same_setting((&raw const $c).cast(), (&raw const $rust).cast())
                };
                assert!(same, stringify!($rust));
            )*
        };
    }
    compare! {
        c_r_skeletal_debugbone r_skeletal_debugbone,
        c_r_skeletal_debugbonecomponent r_skeletal_debugbonecomponent,
        c_r_skeletal_debugbonevalue r_skeletal_debugbonevalue,
        c_r_skeletal_debugtranslatex r_skeletal_debugtranslatex,
        c_r_skeletal_debugtranslatey r_skeletal_debugtranslatey,
        c_r_skeletal_debugtranslatez r_skeletal_debugtranslatez,
        c_r_skeletal_use_sse r_skeletal_use_sse,
        c_mod_alias_supporttagscale mod_alias_supporttagscale,
        c_mod_alias_force_animated mod_alias_force_animated,
    }
    // SAFETY: both are tables of this size, which don't change now.
    let tables = unsafe {
        [
            c_mod_md3_sin,
            (&raw const mod_md3_sin).cast::<[f32; 320]>().read(),
        ]
    };
    assert_eq!(tables[0].map(f32::to_bits), tables[1].map(f32::to_bits));
    // SAFETY: these print whether they use SSE.
    unsafe {
        c_Mod_AliasInit();
        let c = console();
        Mod_AliasInit();
        assert_eq!(c, console());
        assert!(!c.is_empty());
    }
}

fn load_functions(format: Format) -> [Load; 2] {
    match format {
        Format::Mdl => [c_Mod_IDP0_Load, Mod_IDP0_Load],
        Format::Md2 => [c_Mod_IDP2_Load, Mod_IDP2_Load],
        Format::Md3 => [c_Mod_IDP3_Load, Mod_IDP3_Load],
        Format::Zym => [c_Mod_ZYMOTICMODEL_Load, Mod_ZYMOTICMODEL_Load],
        Format::Dpm => [c_Mod_DARKPLACESMODEL_Load, Mod_DARKPLACESMODEL_Load],
        Format::Psk => [c_Mod_PSKMODEL_Load, Mod_PSKMODEL_Load],
        Format::Iqm => [c_Mod_INTERQUAKEMODEL_Load, Mod_INTERQUAKEMODEL_Load],
    }
}

/// A model that one version loaded. Its memory exists until this is dropped.
struct Loaded {
    memory: Vec<u64>,
    /// 0 for C, 1 for Rust.
    version: c_int,
    error: Option<String>,
    /// What was printed.
    messages: [Vec<String>; 3],
}

impl Loaded {
    fn new(version: usize, function: Load, name: &CStr, file: &[u8]) -> Self {
        // The engine puts a zero behind each file. Files start at places for any numbers.
        let mut buffer = vec![0_u64; file.len() / 8 + 1];
        // SAFETY: there is room for the file and for a model, and the file ends where it says.
        unsafe {
            let buffer: *mut u8 = buffer.as_mut_ptr().cast();
            buffer.copy_from_nonoverlapping(file.as_ptr(), file.len());
            let end = buffer.add(file.len()).cast();
            let version = version as c_int;
            let mut memory = vec![0; oracle_model_size().div_ceil(8)];
            let model = memory.as_mut_ptr().cast();
            let before = oracle_allocations();
            let failed =
                oracle_load_alias(function, model, version, name.as_ptr(), buffer.cast(), end);
            let error = failed.then(|| {
                let error = CStr::from_ptr(oracle_error());
                error.to_string_lossy().into_owned()
            });
            if version == 1 {
                let kept = oracle_program_memory(version, &mut 0, false);
                let blocks = oracle_allocations() - before;
                assert_eq!(blocks as usize, kept, "temporary memory is freed");
            }
            Self {
                memory,
                version,
                error,
                messages: printed(),
            }
        }
    }

    fn model(&self) -> &Model {
        // SAFETY: it is one, or cleared.
        unsafe { &*self.memory.as_ptr().cast() }
    }

    fn pointer(&self) -> *mut Model {
        self.memory.as_ptr().cast_mut().cast()
    }

    /// The number of blocks and bytes.
    fn size(&self) -> (usize, usize) {
        let mut bytes = 0;
        // SAFETY: only counts them.
        let blocks = unsafe { oracle_program_memory(self.version, &mut bytes, false) };
        (blocks, bytes)
    }
}

impl Drop for Loaded {
    fn drop(&mut self) {
        // SAFETY: nothing uses the model any more.
        unsafe { oracle_program_memory(self.version, &mut 0, true) };
    }
}

/// What was printed since the last call, and separately what was wrong with triangles, and which images
/// it looked for or names it cut. These come at other times in the Rust version. Warnings about texts
/// that are too long have the name and line of a function, and the lines are different.
fn printed() -> [Vec<String>; 3] {
    let text = String::from_utf8_lossy(&console()).into_owned();
    let (mut all, mut elements, mut images) = (Vec::new(), Vec::new(), Vec::new());
    for line in text.lines() {
        if let Some((function, rest)) = line.split_once(": src string unterminated") {
            let (function, _) = function.rsplit_once(':').unwrap();
            images.push(format!("{} is too long{rest}", function.replace("c_", "")));
        } else if let Some(rest) = line.strip_prefix("Mod_ValidateElements(") {
            // Addresses, and where it was called.
            let numbers: Vec<_> = rest.split(", ").take(3).collect();
            let (_, wrong) = rest.split_once("invalid in element3i").unwrap();
            elements.push(format!("{}: {wrong}", numbers.join(", ")));
        } else if line.contains(" index (") {
            elements.push(line.to_owned());
        } else if line.starts_with("external ") || line.starts_with("truncated ") {
            images.push(line.to_owned());
        } else {
            all.push(line.to_owned());
        }
    }
    [all, elements, images]
}

/// Numbers as they are. Which NaN an operation returns isn't defined.
fn bits(x: &f32) -> u32 {
    if x.is_nan() { 0x7fc0_0000 } else { x.to_bits() }
}

/// Everything in a model, with a name for each part.
struct Description(Vec<(&'static str, Vec<u32>)>);

impl Description {
    fn ints(&mut self, name: &'static str, values: &[c_int]) {
        self.0
            .push((name, values.iter().map(|&x| x as u32).collect()));
    }

    fn floats(&mut self, name: &'static str, values: &[f32]) {
        self.0.push((name, values.iter().map(bits).collect()));
    }

    /// A list, or that there is none.
    ///
    /// # Safety
    ///
    /// It must be null or have this many.
    unsafe fn list<T>(
        &mut self,
        name: &'static str,
        list: *const T,
        count: c_int,
        values: impl Fn(&T) -> Vec<u32>,
    ) {
        // Where an empty list is doesn't matter.
        let mut all = vec![u32::from(!list.is_null() && count > 0)];
        if !list.is_null() && count > 0 {
            // SAFETY: the caller guarantees this.
            let list = unsafe { std::slice::from_raw_parts(list, count as usize) };
            all.extend(list.iter().flat_map(values));
        }
        self.0.push((name, all));
    }
}

fn of_ints<const N: usize>(values: &[c_int; N]) -> Vec<u32> {
    values.iter().map(|&x| x as u32).collect()
}

fn of_floats<const N: usize>(values: &[f32; N]) -> Vec<u32> {
    values.iter().map(bits).collect()
}

fn of_text<const N: usize>(text: &[c_char; N]) -> Vec<u32> {
    text.iter().map(|&x| x as u32).collect()
}

fn of_scene(scene: &Scene) -> Vec<u32> {
    let mut all = of_text(&scene.name);
    all.extend(of_ints(&[
        scene.first_frame,
        scene.frame_count,
        scene.loops,
    ]));
    all.push(bits(&scene.frame_rate));
    all
}

/// Which of the two versions of a function it is, or something else.
fn which(function: Option<*const c_void>, versions: [*const c_void; 2]) -> c_int {
    match function {
        None => 0,
        Some(function) if versions.contains(&function) => 1,
        Some(_) => 2,
    }
}

/// # Safety
///
/// It must be a model from one of the loaders, or cleared.
unsafe fn describe(model: &Model) -> Description {
    let mut all = Description(Vec::new());
    let mesh = &model.mesh;
    // SAFETY: the caller guarantees this. The lists have as many elements as the model says.
    unsafe {
        let format = if model.data_type.is_null() {
            c""
        } else {
            CStr::from_ptr(model.data_type)
        };
        let format = format.to_bytes().iter().map(|&x| x.into());
        all.0.push(("format", format.collect()));
        all.ints(
            "numbers",
            &[
                model.kind,
                model.effects as c_int,
                model.frame_count,
                model.skin_count,
                model.sync,
                model.submodel_surfaces[0],
                model.submodel_surfaces[1],
                model.tag_count,
                model.tag_frames,
                model.bone_count,
                model.pose_count,
                model.texture_count,
                model.textures_per_skin,
                model.surface_count,
                model.no_blending.into(),
                mesh.triangle_count,
                mesh.vertex_count,
                mesh.morph_frames,
                mesh.blend_count,
                mesh.animated.into(),
            ],
        );
        all.floats("scales", &[model.pose_scale, model.pose_scale_inverse]);
        let bounds = model
            .bounds
            .iter()
            .flat_map(|bounds| [bounds.mins, bounds.maxs]);
        let bounds: Vec<Vec3> = bounds.collect();
        all.floats("bounds", bounds.as_flattened());
        all.floats("radius", &[model.radius, model.radius_squared]);
        all.list("skin scenes", model.skin_scenes, model.skin_count, of_scene);
        let scenes = |scene: &Scene| {
            let mut all = of_scene(scene);
            if model.bone_count == 0 {
                // Names in files without bones have up to 16 letters.
                all[16..scene.name.len()].fill(0);
            }
            all
        };
        all.list("scenes", model.scenes, model.frame_count, scenes);
        let surfaces = model.surface_count;
        all.list("sorted", model.sorted_surfaces, surfaces, |&x| {
            vec![x as u32]
        });
        let textures = model.texture_list as usize;
        all.list("surfaces", model.surfaces, surfaces, |surface: &Surface| {
            let texture = (surface.texture as usize).wrapping_sub(textures) / size_of::<Texture>();
            let bounds = surface.bounds;
            let mut all = of_ints(&[
                surface.first_vertex,
                surface.vertex_count,
                surface.first_triangle,
                surface.triangle_count,
                texture as c_int,
            ]);
            all.extend(of_floats(&bounds.mins));
            all.extend(of_floats(&bounds.maxs));
            all
        });
        all.list(
            "textures",
            model.texture_list,
            model.texture_count,
            |texture: &Texture| {
                let mut all: Vec<u32> = texture.name.iter().map(|&x| x.into()).collect();
                let skin = texture.skin.cast::<SkinFrame>() as usize;
                all.extend(of_ints(&[
                    texture.base_material,
                    texture.material,
                    skin as c_int,
                ]));
                all
            },
        );
        let tags = model.tag_count * model.tag_frames;
        all.list("tags", model.tags, tags, |tag: &Tag| {
            let mut all = of_text(&tag.name);
            all.extend(tag.transform.as_flattened().iter().map(bits));
            all
        });
        let bones = model.bone_count;
        all.list("bones", model.bones, bones, |bone: &Bone| {
            let mut all = of_text(&bone.name);
            all.extend(of_ints(&[bone.flags, bone.parent]));
            all
        });
        let poses = model.pose_count * bones;
        all.list("poses", model.poses, poses, |pose| {
            of_ints(&pose.map(c_int::from))
        });
        let rows = |rows: &Transform| rows.as_flattened().iter().map(bits).collect();
        all.list("inverses", model.base_pose_inverse, bones, rows);

        let vertices = mesh.vertex_count;
        all.list("elements", mesh.elements, mesh.triangle_count, of_ints);
        let short = |triangle: &[u16; 3]| of_ints(&triangle.map(c_int::from));
        all.list(
            "short elements",
            mesh.short_elements,
            mesh.triangle_count,
            short,
        );
        all.list("positions", mesh.vertices, vertices, of_floats);
        all.list("normals", mesh.normals, vertices, of_floats);
        all.list("tangents", mesh.tangents[0], vertices, of_floats);
        all.list("bitangents", mesh.tangents[1], vertices, of_floats);
        all.list("texcoords", mesh.texcoords, vertices, of_floats);
        all.list("colors", mesh.colors, vertices, of_floats);
        let bytes = |bytes: &[u8; 4]| of_ints(&bytes.map(c_int::from));
        all.list("vertex bones", mesh.skeletal[0], vertices, bytes);
        all.list("influences", mesh.skeletal[1], vertices, bytes);
        all.list("blends", mesh.blends, vertices, |&x| vec![x.into()]);
        let weights = mesh.blend_weights.cast::<[u8; 8]>();
        let weights = if mesh.blend_count > 0 {
            weights
        } else {
            null()
        };
        all.list("weights", weights, mesh.blend_count, |x| {
            of_ints(&x.map(c_int::from))
        });
        let morphs = vertices * mesh.morph_frames;
        all.list(
            "MD3 vertices",
            mesh.md3_vertices,
            morphs,
            |v: &Md3Vertex| {
                let mut all = of_ints(&v.position.map(c_int::from));
                all.extend([v.pitch, v.yaw].map(u32::from));
                all
            },
        );
        all.list(
            "byte vertices",
            mesh.byte_vertices,
            morphs,
            |v: &ByteVertex| {
                let mut all = of_ints(&v.position.map(c_int::from));
                all.push(v.normal.into());
                all
            },
        );
        all.list(
            "morph tangents",
            mesh.morph_tangents,
            morphs,
            |v: &[[i8; 3]; 2]| v.as_flattened().iter().map(|&x| x as u32).collect(),
        );
        all.list(
            "morph scales",
            mesh.morph_scales,
            mesh.morph_frames,
            |v: &[Vec3; 2]| v.as_flattened().iter().map(bits).collect(),
        );
        all.floats("morph scale", mesh.morph_scale.as_flattened());

        let tree = &model.collision_tree;
        all.ints("tree", &[tree.leaf_count, tree.node_count, tree.root]);
        let words = |bytes: &[u8]| bytes.iter().map(|&x| x.into()).collect::<Vec<u32>>();
        let leaf_size = size_of_val(&*tree.leafs.cast::<dp_geometry::bih::Leaf>()) as c_int;
        all.list(
            "leafs",
            tree.leafs.cast::<u8>(),
            tree.leaf_count * leaf_size,
            |&x| words(&[x]),
        );
        let node_size = size_of::<dp_geometry::bih::Node>() as c_int;
        all.list(
            "nodes",
            tree.nodes.cast::<u8>(),
            tree.node_count * node_size,
            |&x| words(&[x]),
        );

        // These are the same functions for both.
        let same = [
            model.draw.map_or(null(), |f| f as *const c_void),
            model.draw_depth.map_or(null(), |f| f as *const c_void),
            model.draw_debug.map_or(null(), |f| f as *const c_void),
            model.draw_prepass.map_or(null(), |f| f as *const c_void),
            model.shadow_functions[0],
            model.shadow_functions[1],
            model.draw_light,
        ];
        all.0
            .push(("functions", same.map(|f| f as usize as u32).to_vec()));
        all.ints(
            "functions of both",
            &[
                which(
                    model.trace_box.map(|f| f as *const c_void),
                    [
                        c_Mod_CollisionBIH_TraceBox as _,
                        Mod_CollisionBIH_TraceBox as _,
                    ],
                ),
                which(
                    model.trace_brush.map(|f| f as *const c_void),
                    [
                        c_Mod_CollisionBIH_TraceBrush as _,
                        Mod_CollisionBIH_TraceBrush as _,
                    ],
                ),
                which(
                    model.trace_line.map(|f| f as *const c_void),
                    [
                        c_Mod_CollisionBIH_TraceLine as _,
                        Mod_CollisionBIH_TraceLine as _,
                    ],
                ),
                which(
                    model.trace_point.map(|f| f as *const c_void),
                    [
                        c_Mod_CollisionBIH_TracePoint_Mesh as _,
                        Mod_CollisionBIH_TracePoint_Mesh as _,
                    ],
                ),
                which(
                    (!model.point_contents.is_null()).then_some(model.point_contents),
                    [
                        c_Mod_CollisionBIH_PointSuperContents_Mesh as _,
                        Mod_CollisionBIH_PointSuperContents_Mesh as _,
                    ],
                ),
                model.animate.is_some().into(),
            ],
        );
    }
    all
}

/// Loads a file with both versions, and compares everything.
fn load(
    format: Format,
    name: &CStr,
    file: &[u8],
    others: &[(&CStr, Option<&[u8]>)],
) -> [Loaded; 2] {
    let both = with_files(others, || {
        let functions = load_functions(format);
        [0, 1].map(|version| Loaded::new(version, functions[version], name, file))
    });
    let [c, rust] = &both;
    let what = format!("{format:?}, {name:?}");
    assert_eq!(c.error, rust.error, "{what}");
    let mut messages = [c, rust].map(|loaded| loaded.messages.clone());
    if c.error.is_some() {
        // The C version may already have loaded materials.
        let [c, rust] = &mut messages;
        c[0].retain(|message| rust[0].contains(message));
        c[1].clear();
    }
    if matches!(format, Format::Mdl | Format::Md2 | Format::Md3) {
        // Names of frames have up to 16 letters, so none is too long.
        messages[0][2].retain(|message| !message.contains(" is too long "));
    }
    assert_eq!(messages[0], messages[1], "{what}");
    if c.error.is_none() {
        // SAFETY: both are from loaders.
        let [c, rust] = [c, rust].map(|loaded| unsafe { describe(loaded.model()) });
        for ((name, c), (_, rust)) in c.0.iter().zip(&rust.0) {
            assert_eq!(c, rust, "{name} of {what}");
        }
    }
    both
}

/// The same setting for both, and what else the engine has.
fn change_engine(rng: &mut Rng, found: bool) {
    let mut few = |count| rng.below(count) as c_int;
    let (mipmaps, glow, by_area, extra) = (few(2), few(2), few(2), few(4) / 3);
    let unmixed = [c"", c"progs/some.mdl progs/a.mdl", c"progs/flame.mdl"][rng.below(3)];
    let replaced = [0, 1, 4][rng.below(3)];
    // SAFETY: only one test uses them at a time.
    unsafe {
        oracle_set_aliases(
            mipmaps,
            glow,
            by_area,
            unmixed.as_ptr(),
            extra,
            replaced,
            found,
        )
    };
    set!(c_r_skeletal_use_sse, r_skeletal_use_sse, rng.below(2));
    set!(
        c_mod_alias_supporttagscale,
        mod_alias_supporttagscale,
        rng.below(3).min(1)
    );
}

/// A mixture of frames. Not all shares have to be more than 0, but the first is.
fn some_frames(rng: &mut Rng, model: &Model) -> [FrameBlend; 8] {
    let count = 1 + rng.below(4);
    let with_gap = rng.below(4) == 0;
    std::array::from_fn(|i| FrameBlend {
        frame: if i < count {
            rng.below(model.pose_count.max(1) as usize) as c_int
        } else {
            0
        },
        share: match i {
            0 if count == 1 => 1.0,
            1 if with_gap => 0.0,
            _ if i < count => rng.signed().abs() as f32 + 0.001,
            _ => 0.0,
        },
    })
}

fn some_transforms(rng: &mut Rng, count: usize) -> Vec<Matrix> {
    let mut number = |scale: f64| (rng.signed() * scale) as f32;
    let mut row = || [number(1.0), number(1.0), number(1.0), number(30.0)];
    (0..count)
        .map(|_| Matrix::from_rows([row(), row(), row()]))
        .collect()
}

/// Where the vertices are, the normals, and the directions of the texture's axes. `wanted` has a bit
/// for each.
fn animate(model: &Model, frames: *const c_void, skeleton: *const c_void, wanted: u32) -> Vec<u32> {
    let count = model.mesh.vertex_count as usize;
    let mut lists = [(); 4].map(|()| vec![[3.0_f32; 3]; count + 1]);
    let mut pointers = lists.each_mut().map(|list| list.as_mut_ptr());
    for (i, pointer) in pointers.iter_mut().enumerate() {
        if wanted >> i & 1 == 0 {
            *pointer = null_mut();
        }
    }
    let [positions, normals, tangents, bitangents] = pointers;
    let function = model.animate.expect("all have one");
    // SAFETY: there is room for all vertices.
    unsafe {
        function(
            model, frames, skeleton, positions, normals, tangents, bitangents,
        )
    };
    lists.iter().flatten().flatten().map(bits).collect()
}

fn describe_trace(model: &Model, trace: &Trace) -> Vec<u64> {
    let texture = |texture: Option<std::ptr::NonNull<Texture>>| {
        texture.map_or(u64::MAX, |x| {
            (x.as_ptr() as usize - model.texture_list as usize) as u64
        })
    };
    let mut all = vec![
        trace.fraction.to_bits(),
        trace.all_solid.into(),
        trace.start_solid.into(),
        trace.start_contents as u64,
        trace.hit_contents as u64,
        trace.solid_contents as u64,
        trace.skipped_contents as u64,
        trace.skipped_materials as u64,
        texture(trace.hit_texture),
        texture(trace.start_texture),
        trace.start_depth.to_bits(),
    ];
    all.extend(trace.end.map(f64::to_bits));
    all.extend(trace.plane.normal.map(|x| u64::from(bits(&x))));
    all.push(bits(&trace.plane.dist).into());
    all
}

/// `Mod_Alias_GetTagMatrix`
type Whole = unsafe extern "C" fn(
    *const Model,
    *const FrameBlend,
    *const Skeleton,
    c_int,
    *mut Matrix,
) -> c_int;
/// `Mod_Alias_GetExtendedTagInfoForIndex`
type Part = unsafe extern "C" fn(
    *const Model,
    c_uint,
    *const FrameBlend,
    *const Skeleton,
    c_int,
    *mut c_int,
    *mut *const c_char,
    *mut Matrix,
) -> c_int;

/// Which outcomes there were, so that no test only looks at the easy ones.
type Outcomes = BTreeMap<String, usize>;

fn compare_poses(rng: &mut Rng, both: &[Loaded; 2], outcomes: &mut Outcomes) {
    let models = both.each_ref().map(Loaded::model);
    let model = models[1];
    let mut seen = |what: &str| *outcomes.entry(what.to_owned()).or_insert(0) += 1;
    for round in 0..3 {
        let mut frames = some_frames(rng, model);
        if round == 0 {
            frames = std::array::from_fn(|i| FrameBlend {
                frame: 0,
                share: if i == 0 { 1.0 } else { 0.0 },
            });
        }
        let bones = model.bone_count as usize;
        let transforms = some_transforms(rng, bones);
        let has_skeleton = bones > 0 && rng.below(3) == 0;
        let skeletons = models.map(|model| Skeleton {
            model,
            transforms: if has_skeleton {
                transforms.as_ptr()
            } else {
                null()
            },
        });
        let is_null = rng.below(2) == 0 && !has_skeleton;
        let skeletons = skeletons
            .each_ref()
            .map(|x| if is_null { null() } else { x });

        let wanted = [15, 1, 3, 2][rng.below(4)];
        let [c, rust] = [0, 1].map(|i| {
            animate(
                models[i],
                frames.as_ptr().cast(),
                skeletons[i].cast::<c_void>(),
                wanted,
            )
        });
        if c != rust {
            let place = c.iter().zip(&rust).position(|(a, b)| a != b).unwrap();
            let count = model.mesh.vertex_count as usize + 1;
            let values = [c[place], rust[place]].map(f32::from_bits);
            panic!(
                "list {}, vertex {}: {values:?}, {bones} bones, {frames:?}, own {has_skeleton}",
                place / 3 / count,
                place / 3 % count,
            );
        }

        let last = model.bone_count.max(model.tag_count) + 1;
        for index in -1..last {
            let [c, rust] = [0, 1].map(|i| {
                let mut matrix = Matrix([[7.0; 4]; 4]);
                let mut local = Matrix([[7.0; 4]; 4]);
                let (mut parent, mut name): (c_int, *const c_char) = (7, null());
                let whole = [c_Mod_Alias_GetTagMatrix as Whole, Mod_Alias_GetTagMatrix][i];
                let part = [
                    c_Mod_Alias_GetExtendedTagInfoForIndex as Part,
                    Mod_Alias_GetExtendedTagInfoForIndex,
                ][i];
                // SAFETY: the model is loaded, and the rest exists.
                unsafe {
                    let (model, frames) = (&raw const *models[i], frames.as_ptr());
                    let result = whole(model, frames, skeletons[i], index, &mut matrix);
                    let other = part(
                        model,
                        0,
                        frames,
                        skeletons[i],
                        index,
                        &mut parent,
                        &mut name,
                        &mut local,
                    );
                    let text = if name.is_null() {
                        CString::default()
                    } else {
                        CStr::from_ptr(name).to_owned()
                    };
                    let numbers = [matrix, local]
                        .map(|m| m.0.as_flattened().iter().map(bits).collect::<Vec<_>>());
                    (result, other, parent, text, numbers)
                }
            });
            assert_eq!(c, rust, "tag {index}");
            seen(&format!("tag {} {}", c.0, c.1));
        }

        if bones > 0 {
            let [c, rust] = [0, 1].map(|i| {
                let mut all = [(); 2].map(|()| vec![[[7.0_f32; 4]; 3]; bones + 1]);
                let [whole, relative] = all.each_mut().map(|list| list.as_mut_ptr());
                let whole = if round == 1 { null_mut() } else { whole };
                let function = [c_Mod_Skeletal_BuildTransforms, Mod_Skeletal_BuildTransforms][i];
                // SAFETY: there is room for all bones.
                unsafe { function(models[i], frames.as_ptr(), skeletons[i], whole, relative) };
                let all = all.iter().flatten().flatten().flatten();
                all.map(bits).collect::<Vec<_>>()
            });
            assert_eq!(c, rust, "bones");
        }
        compare_traces(rng, both, &frames, skeletons, &mut seen);
    }
    for name in [c"tag_weapon", c"TAG_HEAD", c"nothing", c"", c"Lower"] {
        // SAFETY: a model and a name.
        let [c, rust] = unsafe {
            [
                c_Mod_Alias_GetTagIndexForName(models[0], 0, name.as_ptr()),
                Mod_Alias_GetTagIndexForName(models[1], 0, name.as_ptr()),
            ]
        };
        assert_eq!(c, rust, "{name:?}");
        seen(if c > 0 { "known name" } else { "unknown name" });
    }
}

fn compare_traces(
    rng: &mut Rng,
    both: &[Loaded; 2],
    frames: &[FrameBlend; 8],
    skeletons: [*const Skeleton; 2],
    seen: &mut impl FnMut(&str),
) {
    let models = both.each_ref().map(Loaded::model);
    // Around the vertices of the pose.
    let count = models[1].mesh.vertex_count as usize;
    let mut positions = vec![[0.0_f32; 3]; count];
    // SAFETY: there is room for all.
    unsafe {
        models[1].animate.unwrap()(
            models[1],
            frames.as_ptr().cast(),
            skeletons[1].cast(),
            positions.as_mut_ptr(),
            null_mut(),
            null_mut(),
            null_mut(),
        );
    }
    for kind in 0..6 {
        let mut point = |scale: f64| -> Vec3 {
            let base = positions[rng.below(count)];
            base.map(|x| x + (rng.signed() * scale) as f32)
        };
        let (start, end) = (point(30.0), point(5.0));
        let size: Vec3 = std::array::from_fn(|_| rng.signed().abs() as f32 * 5.0);
        let offset: Vec3 = std::array::from_fn(|_| rng.signed() as f32 * 3.0);
        let (mins, maxs) = match kind {
            // A box without a size.
            4 => (offset, offset),
            _ => (size.map(|x| -x), size),
        };
        let solid = [1, 1, 0x1000, 0x1001, 2][rng.below(5)];
        let skipped = [0, 0, 0, 1][rng.below(4)];
        let materials = [0, 0, 0x40][rng.below(3)];
        let [c, rust] = [0, 1].map(|i| {
            let mut trace = Trace::new();
            let result: *mut c_void = (&raw mut trace).cast();
            let (model, frames) = (both[i].pointer(), frames.as_ptr().cast());
            let skeleton = skeletons[i].cast();
            let (start, end) = (&raw const start, &raw const end);
            // SAFETY: the model is loaded, and the rest exists.
            unsafe {
                if kind < 3 {
                    let trace = models[i].trace_line.unwrap();
                    trace(
                        model, frames, skeleton, result, start, end, solid, skipped, materials,
                    );
                } else {
                    let trace = models[i].trace_box.unwrap();
                    trace(
                        model, frames, skeleton, result, start, &mins, &maxs, end, solid, skipped,
                        materials,
                    );
                }
            }
            // It can say what is wrong with a box.
            (describe_trace(models[i], &trace), console())
        });
        assert_eq!(c, rust, "trace {kind}");
        let hits = c.0[0] != 1.0_f64.to_bits();
        let shape = if kind < 3 { "line" } else { "box" };
        seen(&format!("{shape} {}", if hits { "hits" } else { "misses" }));
    }
}

/// Files that give meshes other materials.
fn some_skins(rng: &mut Rng) -> Vec<Vec<u8>> {
    let line = |rng: &mut Rng| {
        let mesh = ["default", "upper", "lower", "tag_weapon", "bone"][rng.below(5)];
        let material = ["models/b.tga", "textures/common/nodraw", "c"][rng.below(3)];
        format!("{mesh},{material}\n")
    };
    let file = |rng: &mut Rng| {
        (0..rng.below(5))
            .map(|_| line(rng))
            .collect::<String>()
            .into_bytes()
    };
    let count = if rng.below(4) == 0 {
        1 + rng.below(3)
    } else {
        0
    };
    (0..count).map(|_| file(rng)).collect()
}

/// Loads and moves many random models of a format.
fn compare_format(format: Format, seed: u64, rounds: usize, counts: fn(&mut Rng) -> Counts) {
    let _guard = engine();
    let mut rng = Rng(seed);
    let mut outcomes = Outcomes::new();
    let mut memory = [(0, 0); 2];
    let mut loaded = 0;
    for round in 0..rounds {
        change_engine(&mut rng, round % 2 == 0);
        let counts = counts(&mut rng);
        let (file, animations) = format.file(&mut rng, counts);
        let name = [c"progs/a.mdl", c"models/player", c"models/player.psk"][rng.below(3)];
        let base = name.to_str().unwrap();
        let without = base.split('.').next().unwrap();
        let animations_name = CString::new(format!("{without}.psa")).unwrap();
        let skins = some_skins(&mut rng);
        let names: Vec<_> = (0..skins.len())
            .map(|i| CString::new(format!("{base}_{i}.skin")).unwrap())
            .collect();
        let mut others: Vec<(&CStr, Option<&[u8]>)> = names
            .iter()
            .zip(&skins)
            .map(|(name, skin)| (&**name, Some(&**skin)))
            .collect();
        if let Some(animations) = &animations {
            others.push((&animations_name, Some(animations)));
        }
        let forced = [c"", c"", c"", c"0", c"1"][rng.below(5)];
        force_animated(forced);
        let both = load(format, name, &file, &others);
        let outcome = match (&both[0].error, both[0].model().mesh.vertex_count) {
            (Some(error), _) => {
                let error: String = error.chars().filter(|x| !x.is_ascii_digit()).collect();
                format!("error {error}")
            }
            (None, 0) => format!("nothing {}", both[0].messages[0].last().map_or("", |x| x)),
            _ => {
                loaded += 1;
                for (sum, one) in memory.iter_mut().zip(both.each_ref().map(Loaded::size)) {
                    *sum = (sum.0 + one.0, sum.1 + one.1);
                }
                compare_poses(&mut rng, &both, &mut outcomes);
                "loaded".into()
            }
        };
        *outcomes.entry(outcome).or_insert(0) += 1;
    }
    println!("{format:?}: {loaded} of {rounds} loaded, blocks and bytes {memory:?}\n{outcomes:#?}");
    assert!(loaded * 2 > rounds, "{outcomes:#?}");
    for what in ["line hits", "line misses", "box hits", "box misses"] {
        let least = if rounds > 1000 { 50 } else { 1 };
        assert!(
            outcomes.get(what).is_some_and(|&count| count >= least),
            "{what}: {outcomes:#?}"
        );
    }
}

macro_rules! formats {
    ($($name:ident $format:ident $seed:literal,)*) => {$(
        #[test]
        fn $name() {
            compare_format(Format::$format, $seed, 1500, Counts::some);
        }
    )*};
}

formats! {
    mdl_matches Mdl 7001,
    md2_matches Md2 7002,
    md3_matches Md3 7003,
    zym_matches Zym 7004,
    dpm_matches Dpm 7005,
    psk_matches Psk 7006,
    iqm_matches Iqm 7007,
}

/// Large enough that traces need memory for the vertices, and some have more vertices than elements
/// with 16 bits can tell apart.
#[test]
fn large_models_match() {
    for (i, format) in Format::ALL.into_iter().enumerate() {
        compare_format(format, 7100 + i as u64, 24, |rng| {
            let many = rng.below(3) == 0;
            Counts {
                surfaces: 2,
                vertices: if many { 33_000 } else { 600 } + rng.below(900),
                triangles: if many { 12_000 } else { 700 } + rng.below(500),
                bones: 1 + rng.below(40),
                frames: 1 + rng.below(3),
            }
        });
    }
}

/// Elements with 16 bits can tell 65,536 vertices apart.
#[test]
fn largest_short_elements_match() {
    fn counts(vertices: usize) -> Counts {
        Counts {
            surfaces: 1,
            vertices,
            triangles: 12_000,
            bones: 3,
            frames: 2,
        }
    }
    compare_format(Format::Zym, 7200, 6, |_| counts(65_536));
    compare_format(Format::Zym, 7201, 6, |_| counts(65_537));
}

/// The memory for moving vertices is freed when the engine asks for it, and later there is new.
#[test]
fn buffers_are_freed() {
    let _guard = engine();
    // SAFETY: only this test uses them now.
    unsafe {
        let before = oracle_allocations();
        for _ in 0..2 {
            Mod_Skeletal_FreeBuffers();
            let without = oracle_allocations();
            assert!(without <= before);
            assert!(!Mod_Skeletal_AnimateVertices_AllocBuffers(1000).is_null());
            assert_eq!(oracle_allocations(), without + 1);
            assert!(!Mod_Skeletal_AnimateVertices_AllocBuffers(10).is_null());
            assert_eq!(oracle_allocations(), without + 1, "it is large enough");
            assert!(!Mod_Skeletal_AnimateVertices_AllocBuffers(5000).is_null());
            assert_eq!(oracle_allocations(), without + 1, "only one exists");
        }
        Mod_Skeletal_FreeBuffers();
    }
}

/// The same with the models of a game, if `DP_MODELS` is a directory with files that aren't in an
/// archive:
///
///     DP_MODELS=xonotic-data.pk3dir cargo test --release --test model_alias real -- --nocapture
#[test]
fn real_models_match() {
    let Some(directory) = std::env::var_os("DP_MODELS") else {
        return;
    };
    let _guard = engine();
    let mut rng = Rng(7200);
    let mut outcomes = Outcomes::new();
    let mut memory = [(0, 0); 2];
    let mut directories = vec![std::path::PathBuf::from(&directory)];
    while let Some(next) = directories.pop() {
        for entry in std::fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                directories.push(path);
                continue;
            }
            // As the engine does, by the contents.
            let read = std::fs::read(&path).unwrap_or_default();
            let format = match &read[..read.len().min(12)] {
                [b'I', b'D', b'P', b'O', ..] => Format::Mdl,
                [b'I', b'D', b'P', b'2', ..] => Format::Md2,
                [b'I', b'D', b'P', b'3', ..] => Format::Md3,
                b"ZYMOTICMODEL" => Format::Zym,
                b"DARKPLACESMO" => Format::Dpm,
                b"INTERQUAKEMO" => Format::Iqm,
                b"ACTRHEAD\0\0\0\0" => Format::Psk,
                _ => continue,
            };
            let name = path.strip_prefix(&directory).unwrap().to_str().unwrap();
            let others = [format!("{name}_0.skin"), name.replace(".psk", ".psa")];
            let others = others.map(|name| {
                let file = std::fs::read(std::path::Path::new(&directory).join(&name));
                (CString::new(name).unwrap(), file.ok())
            });
            let others = others
                .each_ref()
                .map(|(name, file)| (&**name, file.as_deref()));
            let both = load(format, &CString::new(name).unwrap(), &read, &others);
            if both[0].model().mesh.vertex_count > 0 {
                compare_poses(&mut rng, &both, &mut outcomes);
            }
            for (sum, one) in memory.iter_mut().zip(both.each_ref().map(Loaded::size)) {
                *sum = (sum.0 + one.0, sum.1 + one.1);
            }
            let error = both[0].error.as_deref().unwrap_or("");
            *outcomes.entry(format!("{format:?} {error}")).or_insert(0) += 1;
        }
    }
    println!("Blocks and bytes {memory:?}\n{outcomes:#?}");
}
