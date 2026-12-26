//! The loader of maps for Quake 3, in `model_brush.c`, against its Rust replacement: the same models
//! and messages for random maps with all kinds of surfaces and light, and the same errors.

use std::collections::BTreeMap;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::mem::offset_of;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::collision::ColBrush;
use dp_ffi::model::{Bih, Brush, Effect, MapBrush, MapPart, MapSide, Model, Quake3};
use dp_ffi::model_brush_bsp as rust_bsp;
use dp_ffi::model_brush_quake3::*;
use dp_ffi::model_brush_trace as rust_trace;
use dp_geometry::portals::Bounds;
use dp_math::vector::Vec3;
use dp_oracle::model_alias::Load;
use dp_oracle::model_brush_bsp as c_bsp;
use dp_oracle::model_brush_quake3::*;
use dp_oracle::model_brush_trace as c_trace;
use dp_oracle::model_sprite::{oracle_allocations, oracle_error};
use dp_oracle::prvm_edict_loader::oracle_program_memory;
use dp_oracle::quake3::{Lump, Map, Options};
use dp_oracle::{Rng, console};

/// The most parts of a map here.
const PARTS: usize = 300;

/// The loaded model and the settings are the same for all threads.
fn engine() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let guard = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: nothing else uses them now.
    unsafe {
        dp_oracle::model_brush_bsp::oracle_fill_sine();
    }
    console();
    guard
}

/// The settings of the engine, in the order of `oracle_set_map_loader`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
struct Settings {
    makes_portals: f32,
    calculates_boxes: f32,
    no_lightmaps: f32,
    srgb_lightmaps: f32,
    merge_power: f32,
    grid_texture: f32,
    collision_least: f32,
    collision_most: f32,
    collision_points: f32,
    collision_tolerance: f32,
    least: f32,
    most: f32,
    points: f32,
    tolerance: f32,
    compress_light: f32,
    compress_directions: f32,
    srgb: f32,
    srgb_fallback: f32,
    extra: f32,
    loading: f32,
    by_area: f32,
    dedicated: f32,
    has_srgb: f32,
    texture_size: f32,
    picture_size: f32,
    black: f32,
    other_picture: f32,
    materials: f32,
}

impl Settings {
    /// Those that the engine starts with.
    const DEFAULT: Self = Self {
        makes_portals: 0.0,
        calculates_boxes: 1.0,
        no_lightmaps: 0.0,
        srgb_lightmaps: 0.0,
        merge_power: 4.0,
        grid_texture: 1.0,
        collision_least: 0.0,
        collision_most: 1024.0,
        collision_points: 4225.0,
        collision_tolerance: 15.0,
        least: 0.0,
        most: 1024.0,
        points: 65536.0,
        tolerance: 4.0,
        compress_light: 1.0,
        compress_directions: 0.0,
        srgb: 0.0,
        srgb_fallback: 0.0,
        extra: 0.0,
        loading: 0.0,
        by_area: 1.0,
        dedicated: 0.0,
        has_srgb: 0.0,
        texture_size: 4096.0,
        picture_size: 32.0,
        black: 0.0,
        other_picture: 0.0,
        materials: 1.0,
    };

    fn random(rng: &mut Rng) -> Self {
        let mut pick = |values: &[f32]| values[rng.below(values.len())];
        Self {
            makes_portals: pick(&[0.0, 1.0]),
            calculates_boxes: pick(&[0.0, 1.0]),
            no_lightmaps: pick(&[0.0, 0.0, 0.0, 1.0]),
            srgb_lightmaps: pick(&[0.0, 1.0]),
            merge_power: pick(&[4.0, 0.0, 1.0, 2.0, -1.0, 9.0]),
            grid_texture: pick(&[1.0, 1.0, 0.0]),
            collision_least: pick(&[0.0, 0.0, 2.0]),
            collision_most: pick(&[1024.0, 3.0, 0.0]),
            collision_points: pick(&[4225.0, 4225.0, 21.0]),
            collision_tolerance: pick(&[15.0, 4.0, 1.0]),
            least: pick(&[0.0, 0.0, 3.0]),
            most: pick(&[1024.0, 4.0, 1.0]),
            points: pick(&[65536.0, 65536.0, 15.0]),
            tolerance: pick(&[4.0, 1.0, 20.0]),
            compress_light: pick(&[0.0, 1.0]),
            compress_directions: pick(&[0.0, 1.0]),
            srgb: pick(&[0.0, 1.0]),
            srgb_fallback: pick(&[0.0, 1.0]),
            extra: pick(&[0.0, 1.0]),
            loading: pick(&[0.0, 1.0]),
            by_area: pick(&[0.0, 1.0]),
            dedicated: pick(&[0.0, 0.0, 0.0, 1.0]),
            has_srgb: pick(&[0.0, 1.0]),
            texture_size: pick(&[4096.0, 512.0, 256.0]),
            picture_size: pick(&[32.0, 64.0]),
            black: pick(&[0.0, 1.0]),
            other_picture: pick(&[0.0, 0.0, 1.0]),
            materials: pick(&[0.0, 1.0]),
        }
    }

    fn set(&self) {
        // SAFETY: it has as many numbers as the function reads, and only one test runs now.
        unsafe { oracle_set_map_loader((&raw const *self).cast()) };
    }
}

/// A map from one of the versions.
struct Loaded {
    model: Box<Model>,
    parts: Vec<Model>,
    version: usize,
    /// How many leafs the file has, which the model doesn't say.
    leaf_count: c_int,
    error: Option<String>,
    messages: String,
}

/// A model with nothing in it.
fn empty() -> Model {
    // SAFETY: all zeros are valid.
    unsafe { std::mem::zeroed() }
}

impl Loaded {
    fn new(version: usize, name: &CStr, file: &[u8], leafs: usize) -> Self {
        // The engine puts a zero behind each file. Files start at places for any numbers.
        let mut buffer = vec![0_u64; file.len() / 8 + 1];
        let mut model = Box::new(empty());
        let mut parts: Vec<_> = (0..PARTS).map(|_| empty()).collect();
        let load: Load = [c_Mod_Q3BSP_Load as Load, Mod_Q3BSP_Load][version];
        // SAFETY: there is room for the file, and the file ends where it says.
        unsafe {
            let buffer: *mut u8 = buffer.as_mut_ptr().cast();
            buffer.copy_from_nonoverlapping(file.as_ptr(), file.len());
            let end = buffer.add(file.len()).cast();
            let before = oracle_allocations();
            let failed = oracle_load_map(
                load,
                &mut *model,
                version as c_int,
                name.as_ptr(),
                buffer.cast(),
                end,
                parts.as_mut_ptr(),
            );
            let error = failed.then(|| {
                let error = CStr::from_ptr(oracle_error());
                error.to_string_lossy().into_owned()
            });
            if version == 1 {
                let kept = oracle_program_memory(1, &mut 0, false);
                let blocks = oracle_allocations() - before;
                assert_eq!(blocks as usize, kept, "temporary memory is freed");
            }
            let messages = String::from_utf8_lossy(&console()).into_owned();
            Self {
                model,
                parts,
                version,
                leaf_count: leafs as c_int,
                error,
                messages,
            }
        }
    }

    /// The number of blocks and bytes.
    fn size(&self) -> [usize; 2] {
        let mut bytes = 0;
        // SAFETY: only counts them.
        let blocks = unsafe { oracle_program_memory(self.version as c_int, &mut bytes, false) };
        [blocks, bytes]
    }
}

impl Drop for Loaded {
    fn drop(&mut self) {
        // SAFETY: nothing uses the model any more.
        unsafe { oracle_program_memory(self.version as c_int, &mut 0, true) };
    }
}

/// Numbers that describe a part of a model.
trait Bits {
    fn bits(&self, all: &mut Vec<u32>);
}

impl Bits for f32 {
    fn bits(&self, all: &mut Vec<u32>) {
        // Which NaN an operation returns isn't defined.
        all.push(if self.is_nan() {
            0x7fc0_0000
        } else {
            self.to_bits()
        });
    }
}

macro_rules! plain {
    ($($kind:ty)*) => {
        $(impl Bits for $kind {
            fn bits(&self, all: &mut Vec<u32>) {
                all.push(*self as u32);
            }
        })*
    };
}

plain!(i32 u32 u16 u8 i8 bool);

impl<T: Bits, const N: usize> Bits for [T; N] {
    fn bits(&self, all: &mut Vec<u32>) {
        self.iter().for_each(|x| x.bits(all));
    }
}

impl Bits for Bounds {
    fn bits(&self, all: &mut Vec<u32>) {
        [self.mins, self.maxs].bits(all);
    }
}

/// Everything in a model, with a name for each part.
struct Description(Vec<(String, Vec<u32>)>);

impl Description {
    fn add(&mut self, name: &str, value: impl Bits) {
        let mut all = Vec::new();
        value.bits(&mut all);
        self.0.push((name.to_owned(), all));
    }

    /// A list, or that there is none.
    ///
    /// # Safety
    ///
    /// It must be null or have this many.
    unsafe fn list<T, U: Bits>(
        &mut self,
        name: &str,
        list: *const T,
        count: c_int,
        values: impl Fn(&T) -> U,
    ) {
        // Where an empty list is doesn't matter.
        let mut all = vec![u32::from(!list.is_null() && count > 0)];
        if !list.is_null() && count > 0 {
            // SAFETY: the caller guarantees this.
            let list = unsafe { std::slice::from_raw_parts(list, count as usize) };
            list.iter().for_each(|x| values(x).bits(&mut all));
        }
        self.0.push((name.to_owned(), all));
    }

    /// # Safety
    ///
    /// The tree must be complete, or cleared.
    unsafe fn tree(&mut self, name: &str, tree: &Bih) {
        self.add(name, [tree.leaf_count, tree.node_count, tree.root]);
        self.add(name, [tree.max_nodes, tree.error]);
        self.add(name, tree.bounds);
        // SAFETY: the caller guarantees this.
        unsafe {
            self.list(name, tree.leafs, tree.leaf_count, |leaf| {
                let numbers = [leaf.kind, leaf.texture, leaf.surface, leaf.item];
                let mut all = [0; 10];
                all[..4].copy_from_slice(&numbers);
                let bounds = [leaf.mins, leaf.maxs];
                for (all, x) in all[4..].iter_mut().zip(bounds.as_flattened()) {
                    *all = x.to_bits() as i32;
                }
                all
            });
            let size = size_of::<dp_geometry::bih::Node>() / 4;
            let count = tree.node_count * size as c_int;
            self.list(name, tree.nodes.cast::<u32>(), count, |&x| x);
        }
    }
}

/// Which one of a list this is, or -1 if it is null.
fn index<T>(place: *const T, list: *const T) -> c_int {
    if place.is_null() {
        return -1;
    }
    let distance = (place as usize).wrapping_sub(list as usize);
    assert_eq!(distance % size_of::<T>(), 0, "between two of a list");
    (distance / size_of::<T>()) as c_int
}

/// What the functions of a model are: 0 for none, 1 for the one that is expected.
fn which(function: *const c_void, versions: [*const c_void; 2]) -> c_int {
    match function {
        function if function.is_null() => 0,
        function if versions.contains(&function) => 1,
        _ => 2,
    }
}

/// # Safety
///
/// It must be a model from the loader, or cleared.
unsafe fn describe(loaded: &Loaded, model: &Model, all: &mut Description) {
    let (mesh, brush, quake3) = (&model.mesh, &model.brush, &model.quake3);
    let main = &*loaded.model;
    // SAFETY: the caller guarantees this. The lists have as many elements as the model says.
    unsafe {
        let format = CStr::from_ptr(model.data_type).to_bytes();
        all.list("format", format.as_ptr(), format.len() as c_int, |&x| x);
        all.list("name", model.name.as_ptr(), 128, |&x| x);
        all.add("kind", [model.kind, model.sync, model.effects as c_int]);
        all.add("frames", [model.frame_count, model.skin_count]);
        all.add("textures", [model.texture_count, model.textures_per_skin]);
        all.add("submodel", model.submodel_surfaces);
        all.add("own brushes", [model.first_brush, model.brush_count]);
        all.add("bounds", model.bounds);
        all.add("radius", [model.radius, model.radius_squared]);
        all.add(
            "pools",
            [model.pool.is_null(), model.texture_pool.is_null()],
        );
        all.add("lit", [model.lit, model.no_blending]);
        all.add("light", model.lightmap_scale);
        all.add("sounds", model.centered_sounds);
        all.add("formats", brush.formats);
        all.add("water", brush.water_alpha);
        all.add("sums", brush.checksums);
        all.add("parent", index(brush.parent, main));
        all.add("number", brush.submodel);
        let backgrounds = model.draw_background;
        all.add("sky and water", backgrounds.map(|draw| draw.is_some()));

        let same = [
            model.draw.map_or(0, |f| f as usize),
            model.draw_depth.map_or(0, |f| f as usize),
            model.draw_debug.map_or(0, |f| f as usize),
            model.draw_prepass.map_or(0, |f| f as usize),
            model.shadow_functions[0] as usize,
            model.shadow_functions[1] as usize,
            model.draw_light as usize,
            model.light_info_function as usize,
            brush.ambient_function as usize,
            brush.round_up_box.map_or(0, |f| f as usize),
        ];
        all.add("functions", same.map(|f| f as u32));
        let expected = [
            [
                c_trace::c_Mod_CollisionBIH_TraceBox as *const c_void,
                rust_trace::Mod_CollisionBIH_TraceBox as _,
            ],
            [
                c_trace::c_Mod_CollisionBIH_TraceBrush as _,
                rust_trace::Mod_CollisionBIH_TraceBrush as _,
            ],
            [
                c_trace::c_Mod_CollisionBIH_TraceLine as _,
                rust_trace::Mod_CollisionBIH_TraceLine as _,
            ],
            [
                c_trace::c_Mod_CollisionBIH_TraceLine as _,
                rust_trace::Mod_CollisionBIH_TraceLine as _,
            ],
            [
                c_trace::c_Mod_CollisionBIH_TracePoint as _,
                rust_trace::Mod_CollisionBIH_TracePoint as _,
            ],
            [
                c_trace::c_Mod_CollisionBIH_PointSuperContents as _,
                rust_trace::Mod_CollisionBIH_PointSuperContents as _,
            ],
            [
                c_Mod_Q3BSP_SuperContentsFromNativeContents as _,
                Mod_Q3BSP_SuperContentsFromNativeContents as _,
            ],
            [
                c_Mod_Q3BSP_NativeContentsFromSuperContents as _,
                Mod_Q3BSP_NativeContentsFromSuperContents as _,
            ],
            [c_bsp::c_Mod_BSP_GetPVS as _, rust_bsp::Mod_BSP_GetPVS as _],
            [c_bsp::c_Mod_BSP_FatPVS as _, rust_bsp::Mod_BSP_FatPVS as _],
            [
                c_bsp::c_Mod_BSP_BoxTouchingPVS as _,
                rust_bsp::Mod_BSP_BoxTouchingPVS as _,
            ],
            [
                c_bsp::c_Mod_BSP_BoxTouchingLeafPVS as _,
                rust_bsp::Mod_BSP_BoxTouchingLeafPVS as _,
            ],
            [
                c_bsp::c_Mod_BSP_BoxTouchingVisibleLeafs as _,
                rust_bsp::Mod_BSP_BoxTouchingVisibleLeafs as _,
            ],
            [
                c_bsp::c_Mod_BSP_FindBoxClusters as _,
                rust_bsp::Mod_BSP_FindBoxClusters as _,
            ],
            [
                c_bsp::c_Mod_Q3BSP_LightPoint as _,
                rust_bsp::Mod_Q3BSP_LightPoint as _,
            ],
            [
                c_bsp::c_Mod_BSP_FindNonSolidLocation as _,
                rust_bsp::Mod_BSP_FindNonSolidLocation as _,
            ],
            [
                c_bsp::c_Mod_BSP_PointInLeaf as _,
                rust_bsp::Mod_BSP_PointInLeaf as _,
            ],
            [
                c_bsp::c_Mod_Q3BSP_TraceLineOfSight as _,
                rust_bsp::Mod_Q3BSP_TraceLineOfSight as _,
            ],
        ];
        let functions = [
            model.trace_box.map_or(0 as _, |f| f as *const c_void),
            model.trace_brush.map_or(0 as _, |f| f as _),
            model.trace_line.map_or(0 as _, |f| f as _),
            model.trace_visible.map_or(0 as _, |f| f as _),
            model.trace_point.map_or(0 as _, |f| f as _),
            model.point_contents,
            brush.contents_functions[0],
            brush.contents_functions[1],
            brush.visibility_functions[0],
            brush.visibility_functions[1],
            brush.visibility_functions[2],
            brush.visibility_functions[3],
            brush.visibility_functions[4],
            brush.visibility_functions[5],
            brush.light_function,
            brush.find_free_place.map_or(0 as _, |f| f as _),
            brush.find_leaf,
            brush.sight_function,
        ];
        let functions = functions.iter().zip(expected);
        let functions: Vec<_> = functions.map(|(&f, both)| which(f, both)).collect();
        let count = functions.len() as c_int;
        all.list("other functions", functions.as_ptr(), count, |&x| x);
        all.tree("collision tree", &model.collision_tree);
        all.tree("visible tree", &model.render_tree);
        if !std::ptr::eq(model, main) {
            // The rest is the same as in the main model.
            let same = [
                model.surfaces == main.surfaces,
                model.texture_list == main.texture_list,
                model.sorted_surfaces == main.sorted_surfaces,
                mesh.vertices == main.mesh.vertices,
                mesh.buffers[0].buffer == main.mesh.buffers[0].buffer,
                brush.submodels == main.brush.submodels,
                brush.nodes == main.brush.nodes,
                brush.clusters == main.brush.clusters,
                brush.portals == main.brush.portals,
                quake3.light_samples == main.quake3.light_samples,
            ];
            all.add("the same lists", same);
            return;
        }

        // The materials.
        let textures = model.texture_list;
        all.list("textures", textures, model.texture_count, |texture| {
            let mut all = [0; 69];
            for (all, &x) in all.iter_mut().zip(&texture.name) {
                *all = x.into();
            }
            all[64] = texture.base_material;
            all[65] = texture.surface_flags;
            all[66] = texture.contents;
            all[67] = texture.material;
            all[68] = c_int::from(texture.skin.is_null());
            all
        });

        // The map.
        let entities = match brush.entities.is_null() {
            true => c"",
            false => CStr::from_ptr(brush.entities),
        };
        let count = entities.count_bytes() as c_int;
        all.list("entities", entities.as_ptr(), count, |&x: &c_char| x as u8);
        let planes = brush.planes;
        all.list("planes", planes, brush.plane_count, |plane| {
            let mut all = [0; 6];
            let normal = plane.plane.normal.map(|x| x.to_bits() as c_int);
            all[..3].copy_from_slice(&normal);
            all[3] = plane.plane.dist.to_bits() as c_int;
            all[4] = plane.axis;
            all[5] = plane.signs;
            all
        });
        all.list("sides", brush.sides, brush.side_count, |side: &MapSide| {
            [index(side.plane, planes), index(side.texture, textures)]
        });
        let brushes = brush.brushes;
        all.list("brushes", brushes, brush.brush_count, |one: &MapBrush| {
            let side = index(one.sides, brush.sides);
            let texture = index(one.texture, textures);
            [side, one.side_count, texture, one.brush.is_null().into()]
        });
        for i in 0..brush.brush_count {
            let shape: *const ColBrush = (*brushes.add(i as usize)).brush.cast();
            let Some(shape) = shape.as_ref() else {
                continue;
            };
            let name = &format!("shape {i}");
            all.add(name, [shape.mins, shape.maxs]);
            all.add(name, [shape.supercontents, shape.q3surfaceflags]);
            all.add(name, [shape.isaabb, shape.hasaabbplanes, shape.markframe]);
            let texture = |texture: dp_ffi::collision::Surface| {
                index(
                    texture.map_or(0 as _, |x| x.as_ptr().cast_const()),
                    textures,
                )
            };
            all.add(name, texture(shape.texture));
            all.list(name, shape.points, shape.numpoints, |&x| x);
            all.list(name, shape.edgedirs, shape.numedgedirs, |&x| x);
            all.list(name, shape.elements, shape.numtriangles * 3, |&x| x);
            all.list(name, shape.planes, shape.numplanes, |face| {
                let [x, y, z] = face.plane.normal;
                [x, y, z, face.plane.dist]
            });
            all.list(name, shape.planes, shape.numplanes, |face| {
                [texture(face.texture), face.surface_flags]
            });
        }
        all.list(
            "leaf brushes",
            brush.leaf_brushes,
            brush.leaf_brush_count,
            |&x| x,
        );
        let count = brush.leaf_surface_count;
        all.list("leaf surfaces", brush.leaf_surfaces, count, |&x| x);
        all.add("rooms", [brush.leaf_count, brush.node_count]);
        all.add("visible rooms", brush.visible_leaf_count);
        let leafs = brush.leafs;
        let (leaf_count, node_count) = (loaded.leaf_count, brush.node_count);
        let nodes = brush.nodes;
        let any_node = |node: *const dp_ffi::model::Node| {
            let as_leaf: *const dp_ffi::model::Leaf = node.cast();
            let end = leafs.wrapping_add(leaf_count as usize);
            match node.is_null() {
                true => 0,
                false if (leafs..end).contains(&as_leaf) => -1 - index(as_leaf, leafs),
                false => 1 + index(node, nodes),
            }
        };
        all.list("leafs", leafs, leaf_count, |leaf| {
            assert!(leaf.place.plane.is_null());
            [
                any_node(leaf.place.parent),
                index(leaf.place.portals, brush.portals),
                leaf.contents,
                leaf.cluster,
                leaf.area,
                leaf.has_collision_surfaces,
                leaf.surface_count,
                index(leaf.surfaces, brush.leaf_surfaces),
                leaf.brush_count,
                index(leaf.brushes, brush.leaf_brushes),
                leaf.native_contents,
                leaf.portal_mark,
                leaf.ambient_sounds.map(c_int::from).iter().sum(),
            ]
        });
        all.list("leaf bounds", leafs, leaf_count, |leaf| {
            [leaf.place.bounds.mins, leaf.place.bounds.maxs]
        });
        all.list("nodes", nodes, node_count, |node| {
            // Only the Rust version clears these.
            assert!(loaded.version == 0 || node.place.portals.is_null());
            [
                any_node(node.place.parent),
                index(node.place.plane, planes),
                node.contents,
                any_node(node.children[0]),
                any_node(node.children[1]),
                node.first_surface as c_int,
                node.surface_count as c_int,
            ]
        });
        all.list("node bounds", nodes, node_count, |node| {
            [node.place.bounds.mins, node.place.bounds.maxs]
        });
        let portals = brush.portals;
        all.list("portals", portals, brush.portal_count, |portal| {
            [
                index(portal.next, portals),
                index(portal.from, leafs),
                index(portal.to, leafs),
                portal.point_count,
                index(portal.points, brush.portal_points),
                portal.plane.axis,
                portal.plane.signs,
            ]
        });
        all.list("portal places", portals, brush.portal_count, |portal| {
            let [x, y, z] = portal.plane.plane.normal;
            let Bounds { mins, maxs } = portal.bounds;
            [mins, maxs, [x, y, z], [portal.plane.plane.dist, 0.0, 0.0]]
        });
        let points = brush.portal_points;
        all.list("portal points", points, brush.portal_point_count, |&x| x);
        all.add("clusters", [brush.cluster_count, brush.cluster_size]);
        let count = brush.cluster_count * brush.cluster_size;
        all.list("visibility", brush.clusters, count, |&x| x);

        // What only maps for Quake 3 have.
        all.list(
            "parts",
            quake3.models,
            quake3.model_count,
            |part: &MapPart| {
                let [a, b] = part.surfaces;
                let [c, d] = part.brushes;
                [a, b, c, d]
            },
        );
        all.list("part bounds", quake3.models, quake3.model_count, |part| {
            [part.bounds.mins, part.bounds.maxs]
        });
        let effects = quake3.effects;
        all.list(
            "effects",
            effects,
            quake3.effect_count,
            |effect: &Effect| [effect.brush, effect.unknown],
        );
        all.list("effect names", effects, quake3.effect_count, |effect| {
            effect.name.map(|x| x as i32)
        });
        all.add("lightmaps", [quake3.lightmap_count, quake3.lightmap_size]);
        all.add("lightmap powers", quake3.lightmap_powers);
        all.add("directions", quake3.direction_maps);
        let count = quake3.light_texture_count;
        all.add("light textures", count);
        for list in quake3.lightmaps {
            all.list("light texture list", list, count, |&x| {
                oracle_map_texture(x)
            });
        }
        all.add("light cell", quake3.light_cell);
        all.add("light bounds", quake3.light_bounds);
        all.add("light size", quake3.light_size);
        all.add("light place", quake3.light_place);
        let samples = quake3.light_samples.cast::<[u8; 8]>();
        all.list("light samples", samples, quake3.light_count, |&x| x);
        all.add("light texture size", quake3.light_texture_size);
        all.add("light texture place", quake3.light_texture_place);
        all.add("light texture", oracle_map_texture(quake3.light_texture));

        // The surfaces.
        let surfaces = model.surfaces;
        all.list("surfaces", surfaces, model.surface_count, |surface| {
            let [a, b, c] = surface.collision;
            let [light, directions] = surface.light_textures;
            [
                surface.first_vertex,
                surface.vertex_count,
                surface.first_triangle,
                surface.triangle_count,
                index(surface.texture, textures),
                index(surface.effect.cast(), effects),
                oracle_map_texture(light),
                oracle_map_texture(directions),
                surface.lightmap.is_null().into(),
                a,
                b,
                c,
                surface.included.into(),
            ]
        });
        all.list("surface bounds", surfaces, model.surface_count, |surface| {
            [surface.bounds.mins, surface.bounds.maxs]
        });
        let count = model.surface_count;
        all.list("sorted", model.sorted_surfaces, count, |&x| x);
        let (vertices, triangles) = (mesh.vertex_count, mesh.triangle_count);
        all.add("mesh", [vertices, triangles]);
        all.list("elements", mesh.elements, triangles, |&x| x);
        all.list("short elements", mesh.short_elements, triangles, |&x| x);
        all.list("vertices", mesh.vertices, vertices, |&x| x);
        all.list("tangents", mesh.tangents[0], vertices, |&x| x);
        all.list("bitangents", mesh.tangents[1], vertices, |&x| x);
        all.list("normals", mesh.normals, vertices, |&x| x);
        all.list("texcoords", mesh.texcoords, vertices, |&x| x);
        all.list("light texcoords", mesh.light_texcoords, vertices, |&x| x);
        all.list("colors", mesh.colors, vertices, |&x| x);
        // The largest part of the collision mesh that a surface uses.
        let count = (0..model.surface_count).map(|i| {
            let [first, count, _] = (*surfaces.add(i as usize)).collision;
            if count > 0 { first + count } else { 0 }
        });
        let count = count.max().unwrap_or(0);
        let elements = brush.collision_elements;
        all.list("collision elements", elements, count, |&x| x);
        let corners = |&corners: &[c_int; 3]| -> [Vec3; 3] {
            corners.map(|i| *brush.collision_vertices.add(i as usize))
        };
        all.list("collision triangles", elements, count, corners);
    }
}

/// Loads a file with both versions, and compares everything.
fn load(what: &str, name: &CStr, map: &Map) -> [Loaded; 2] {
    let leafs = map.lumps[Lump::Leafs as usize].len() / 48;
    let file = map.file();
    let both = [0, 1].map(|version| Loaded::new(version, name, &file, leafs));
    let [c, rust] = &both;
    assert_eq!(rust.error, c.error, "{what}");
    if c.error.is_none() {
        for (c, rust) in c.messages.lines().zip(rust.messages.lines()) {
            assert_eq!(rust, c, "{what}");
        }
        assert_eq!(rust.messages, c.messages, "{what}");
        let [c, rust] = [c, rust].map(|loaded| {
            let mut all = Description(Vec::new());
            // SAFETY: they are from the loader.
            unsafe {
                describe(loaded, &loaded.model, &mut all);
                let count = loaded.model.brush.submodel_count as usize;
                for part in loaded.parts.iter().take(count.saturating_sub(1)) {
                    describe(loaded, part, &mut all);
                }
            }
            all.0
        });
        for ((name, c), (_, rust)) in c.iter().zip(&rust) {
            if c != rust {
                let place = c.iter().zip(rust).position(|(a, b)| a != b);
                let near = place.map(|i| {
                    let end = (i + 6).min(c.len()).min(rust.len());
                    (i, c[i..end].to_vec(), rust[i..end].to_vec())
                });
                panic!("{name} of {what}: {} and {}, {near:?}", c.len(), rust.len());
            }
        }
        assert_eq!(c.len(), rust.len());
    }
    both
}

/// What the world says about itself.
fn some_entities(rng: &mut Rng) -> (Vec<u8>, [f32; 3]) {
    let usual = [64.0, 64.0, 128.0];
    let (grid, cell) = [
        ("", usual),
        ("\"gridsize\" \"32 48 64\"", [32.0, 48.0, 64.0]),
        ("\"GridSize \" \"96 80\"", [96.0, 80.0, 128.0]),
        ("\"_gridsize\" \"16 0 16\"", usual),
        ("\"gridsize\" \"none\"", usual),
        ("\"gridsize\" \" 5e1 0x40 +90.5z\"", [50.0, 64.0, 90.5]),
        ("\"gridsize\" \"32 -48 64\"", [32.0, -48.0, 64.0]),
    ][rng.below(7)];
    let deluxe = [
        "",
        "",
        "",
        "\"deluxeMaps\" \"1\"",
        "\"_deluxeMaps\" \"2\"",
        "\"deluxeMaps\" \"3\"",
    ][rng.below(6)];
    let text = match rng.below(8) {
        0 => return (Vec::new(), usual),
        1 => return (b"no { \"gridsize\" \"9 9 9\" }".to_vec(), usual),
        2 => format!("{{ // the world\n{grid}\n{deluxe}"),
        _ => format!("{{\n\"classname\" \"worldspawn\"\n{deluxe}\n{grid}\n}}\n{{\"a\" \"b\"}}"),
    };
    (text.into_bytes(), cell)
}

fn some_options(rng: &mut Rng, settings: &Settings) -> Options {
    let (entities, cell) = some_entities(rng);
    let has_directions = String::from_utf8_lossy(&entities).contains("deluxeMaps\" \"3") as usize;
    let says_so = String::from_utf8_lossy(&entities).contains("deluxeMaps") && has_directions == 0;
    let mut directions = rng.below(3) == 0;
    let mut lightmaps = [0, 1, 2, 5, 8][rng.below(5)];
    if settings.black != 0.0 && lightmaps == 0 {
        directions = true;
    }
    if says_so || directions {
        // There is always one with directions for each.
        directions = true;
        lightmaps = lightmaps / 2 * 2;
    }
    Options {
        version: [46, 46, 47, 48][rng.below(4)],
        depth: rng.below(6),
        brushes: 1 + rng.below(20),
        faces: rng.below(20),
        curves: rng.below(5),
        lightmaps,
        directions,
        odd: rng.below(2) == 0,
        entities,
        cell,
        // Only for sizes that make sense.
        samples: [None, Some(0), Some(0), Some(0), Some(5), Some(-1)][rng.below(6)]
            .filter(|_| cell.iter().all(|&x| x > 0.0)),
        visibility: rng.below(4) > 0,
    }
}

#[test]
fn random_maps_match() {
    let _guard = engine();
    let mut rng = Rng(1);
    let mut seen = BTreeMap::<&str, usize>::new();
    let mut memory = [[0; 2]; 2];
    let rounds = 1500;
    for round in 0..rounds {
        let settings = match round % 3 {
            0 => Settings::DEFAULT,
            _ => Settings::random(&mut rng),
        };
        settings.set();
        let options = some_options(&mut rng, &settings);
        // Images for light in other files. If they have directions, there is one for each.
        let pictures = match settings.black != 0.0 || options.directions {
            true => 2 + rng.below(3) * 2,
            false => 1 + rng.below(6),
        };
        let has_pictures = rng.below(2) == 0;
        let names: String = (0..pictures)
            .map(|i| format!("\nmaps/some/lm_{i:04}"))
            .collect();
        let names = if has_pictures {
            names + "\n"
        } else {
            String::new()
        };
        let names = std::ffi::CString::new(names).unwrap();
        // SAFETY: a C string.
        unsafe { dp_oracle::r_sky::oracle_set_images(names.as_ptr(), rng.bits() as u32) };
        let map = Map::new(&mut rng, &options);
        let what = format!("round {round}: {settings:?}, {options:?}");
        let both = load(&what, c"maps/some.bsp", &map);
        for (sum, one) in memory.iter_mut().zip(&both) {
            let size = one.size();
            *sum = [sum[0] + size[0], sum[1] + size[1]];
        }
        let model = &both[1].model;
        let mut note = |what, is_so: bool| *seen.entry(what).or_default() += usize::from(is_so);
        note("loaded", both[1].error.is_none());
        if let Some(error) = &both[1].error {
            println!("{error}");
        }
        let light = &model.quake3;
        note(
            "own lightmaps",
            light.lightmap_count > 0 && options.lightmaps > 0,
        );
        note(
            "pictures",
            light.lightmap_count > 0 && options.lightmaps == 0,
        );
        note(
            "directions",
            light.direction_maps[0] && light.lightmap_count > 0,
        );
        note("several textures", light.light_texture_count > 1);
        note("light grid", light.light_count > 0);
        note("portals", model.brush.portal_count > 0);
        note("visibility", !model.brush.clusters.is_null());
        note("parts", model.brush.submodel_count > 1);
        note("many vertices", model.mesh.vertex_count > 65536);
        note("curves", !model.brush.collision_elements.is_null());
        note("wrong", both[1].messages.contains("invalid elements"));
    }
    println!("{seen:#?}, memory {memory:?}");
    for (what, count) in seen {
        assert!(
            what == "many vertices" || count > rounds / 40,
            "{what}: {count}"
        );
    }
}

#[test]
fn contents_match() {
    let mut rng = Rng(2);
    let bits = (0..32).map(|i| 1 << i);
    let more = (0..10_000).map(|_| (rng.bits() & rng.bits()) as c_int);
    for contents in bits.chain(more).chain([0, -1]) {
        // SAFETY: these only calculate.
        let c = unsafe {
            [
                c_Mod_Q3BSP_SuperContentsFromNativeContents(contents),
                c_Mod_Q3BSP_NativeContentsFromSuperContents(contents),
            ]
        };
        let rust = [
            Mod_Q3BSP_SuperContentsFromNativeContents(contents),
            Mod_Q3BSP_NativeContentsFromSuperContents(contents),
        ];
        assert_eq!(rust, c, "{contents:x}");
    }
}

#[test]
fn layouts_match() {
    macro_rules! brush {
        ($($field:ident $([$index:literal of $kind:ty])?)*) => {
            [$(offset_of!(Model, brush) + offset_of!(Brush, $field) $(+ $index * size_of::<$kind>())?,)*]
        };
    }
    macro_rules! quake3 {
        ($($field:ident $([$index:literal of $kind:ty])?)*) => {
            [$(offset_of!(Model, quake3) + offset_of!(Quake3, $field) $(+ $index * size_of::<$kind>())?,)*]
        };
    }
    type Function = *const c_void;
    let structures = [
        size_of::<Effect>(),
        offset_of!(Effect, brush),
        size_of::<MapPart>(),
        offset_of!(MapPart, surfaces),
        offset_of!(MapPart, brushes),
        size_of::<MapSide>(),
        offset_of!(MapSide, texture),
        offset_of!(MapBrush, side_count),
        offset_of!(MapBrush, sides),
    ];
    let brush = brush!(
        formats [4 of bool]
        formats [5 of bool]
        entities
        parent
        submodel_count
        submodels
        leaf_brush_count
        leaf_brushes
        portal_count
        portals
        portal_point_count
        portal_points
        side_count
        sides
        contents_functions
        contents_functions [1 of Function]
        visibility_functions
        visibility_functions [1 of Function]
        visibility_functions [2 of Function]
        visibility_functions [3 of Function]
        visibility_functions [4 of Function]
        visibility_functions [5 of Function]
        light_function
        find_free_place
        find_leaf
        ambient_function
        round_up_box
        sight_function
        water_alpha
        checksums
        checksums [1 of u32]
    );
    let quake3 = quake3!(
        model_count
        models
        effect_count
        effects
        lightmap_count
        light_texture_count
        lightmap_powers
        lightmap_powers [1 of c_int]
        lightmap_powers [2 of c_int]
        lightmaps
        lightmaps [1 of Function]
        light_count
        light_samples
        light_cell
        light_cell [1 of Vec3]
        light_bounds
        light_bounds [1 of Vec3]
        light_size
        light_place
        light_texture_size
        light_texture_place
        light_texture
        direction_maps
        direction_maps [1 of bool]
        lightmap_size
    );
    let model = [
        offset_of!(Model, texture_pool),
        offset_of!(Model, light_info_function),
        offset_of!(Model, trace_visible),
        offset_of!(Model, centered_sounds),
        offset_of!(Model, lit),
        offset_of!(Model, lightmap_scale),
    ];
    let rust = [&structures[..], &brush, &quake3, &model].concat();
    let mut c = [0; 100];
    // SAFETY: there is room for them.
    let count = unsafe { oracle_map_layout(c.as_mut_ptr()) };
    assert_eq!(c[..count], rust);
}

/// Maps with as many vertices, rooms and brushes as real ones.
#[test]
fn large_maps_match() {
    let _guard = engine();
    let mut rng = Rng(3);
    let mut portals = 0;
    for (round, version) in [46, 47, 48].into_iter().enumerate() {
        let mut settings = Settings::DEFAULT;
        settings.makes_portals = 1.0;
        settings.set();
        let options = Options {
            version,
            depth: 9,
            brushes: 2000,
            faces: [12_000, 500, 100][round],
            curves: [40, 100, 1500][round],
            lightmaps: [20, 64, 1][round],
            directions: round == 0,
            odd: false,
            entities: Vec::new(),
            cell: [64.0, 64.0, 128.0],
            samples: Some(0),
            visibility: true,
        };
        let map = Map::new(&mut rng, &options);
        let [c, rust] = load(&format!("round {round}"), c"maps/large.bsp", &map);
        let model = &rust.model;
        let count = model.mesh.vertex_count;
        assert_eq!(model.mesh.short_elements.is_null(), count > 65536);
        assert_eq!(count > 65536, round != 1, "{round}: {count}");
        portals += model.brush.portal_count;
        assert_eq!(c.size()[1], rust.size()[1]);
    }
    assert!(portals > 1000, "{portals}");
}

/// Things that the other maps don't have: long names, places far away, curves that touch but don't
/// belong together, and a grid of light that ends exactly at a sample.
#[test]
fn rare_maps_match() {
    let _guard = engine();
    let mut rng = Rng(6);
    for round in 0..150 {
        Settings::DEFAULT.set();
        let cell = [[10.0, 48.0, 96.0], [7.0, 11.0, 100.0]][round % 2];
        let [x, y, z] = cell;
        let options = Options {
            version: 46,
            depth: 4,
            brushes: 5,
            faces: 5,
            curves: 5,
            lightmaps: 0,
            directions: false,
            odd: false,
            entities: format!("{{ \"gridsize\" \"{x} {y} {z}\" }}").into_bytes(),
            cell,
            samples: None,
            visibility: true,
        };
        let mut map = Map::new(&mut rng, &options);
        for lump in [Lump::Textures, Lump::Effects] {
            for (i, record) in map.lump(lump).chunks_exact_mut(72).enumerate() {
                record[..63].fill(b'a' + i as u8);
            }
        }
        for (lump, size, first) in [(Lump::Nodes, 36, 12), (Lump::Leafs, 48, 8)] {
            for record in 0..map.lump(lump).len() / size {
                for i in 0..6 {
                    // Not every number of this size is a float.
                    let far = (1 << 24) + rng.below(1 << 26) as i32;
                    let far = if i < 3 { -far } else { far };
                    map.set(lump, record * size + first + i * 4, far);
                }
            }
        }
        for face in 0..map.lump(Lump::Faces).len() / 104 {
            let last = (rng.below(2) as f32).to_bits() as i32;
            map.set(Lump::Faces, face * 104 + 80, last);
        }
        let mut count = 1;
        for (i, cell) in cell.into_iter().enumerate() {
            let [first, last] = [-1 - rng.below(9) as i32, 1 + rng.below(9) as i32];
            count *= last - first + 1;
            for (place, x) in [(i, first), (i + 3, last)] {
                map.set(Lump::Models, place * 4, (x as f32 * cell).to_bits() as i32);
            }
        }
        // Enough, even if rounding adds a sample at each end.
        let samples = (0..(count + 2000) * 8).map(|_| rng.bits() as u8);
        map.lump(Lump::LightGrid).extend(samples);
        let [_, rust] = load(&format!("round {round}"), c"maps/rare.bsp", &map);
        assert!(rust.error.is_none() && rust.model.quake3.light_count > 0);
    }
    // Visibility data has at least one byte after the two numbers.
    let options = Options {
        version: 46,
        depth: 2,
        brushes: 1,
        faces: 1,
        curves: 0,
        lightmaps: 0,
        directions: false,
        odd: false,
        entities: Vec::new(),
        cell: [64.0, 64.0, 128.0],
        samples: None,
        visibility: true,
    };
    let mut map = Map::new(&mut rng, &options);
    *map.lump(Lump::Visibility) = vec![0; 8];
    let [_, rust] = load("short visibility", c"maps/rare.bsp", &map);
    assert!(rust.error.is_some());
}

/// Maps with a mistake that the engine notices.
#[test]
fn errors_match() {
    let _guard = engine();
    let mut rng = Rng(4);
    // Where a number is, the size of the structures it is in, and what it can't be.
    let numbers = [
        (Lump::Nodes, 36, 0, -1),
        (Lump::Nodes, 36, 0, 1_000_000),
        (Lump::Nodes, 36, 4, 1_000_000),
        (Lump::Nodes, 36, 8, -1_000_000),
        (Lump::Leafs, 48, 32, -1),
        (Lump::Leafs, 48, 36, 100_000),
        (Lump::Leafs, 48, 40, 100_000),
        (Lump::Leafs, 48, 44, 100_000),
        (Lump::LeafFaces, 4, 0, -1),
        (Lump::LeafFaces, 4, 0, 1000),
        (Lump::LeafBrushes, 4, 0, -1),
        (Lump::LeafBrushes, 4, 0, 1000),
        (Lump::Models, 40, 24, -1),
        (Lump::Models, 40, 28, 1000),
        (Lump::Models, 40, 32, 1000),
        (Lump::Models, 40, 36, 1000),
        (Lump::Brushes, 12, 0, -1),
        (Lump::Brushes, 12, 4, 10_000),
        (Lump::Brushes, 12, 8, 6),
        (Lump::Brushes, 12, 8, -1),
        (Lump::Sides, 8, 0, -1),
        (Lump::Sides, 8, 0, 100_000),
        (Lump::Sides, 8, 4, 6),
        (Lump::Visibility, 100_000, 4, 0),
        (Lump::Visibility, 100_000, 0, 1000),
    ];
    let mut errors = BTreeMap::<String, usize>::new();
    for round in 0..400 {
        Settings::DEFAULT.set();
        let options = Options {
            version: [46, 47, 48][rng.below(3)],
            depth: 5,
            brushes: 10,
            faces: 10,
            curves: 2,
            lightmaps: rng.below(2),
            directions: false,
            odd: false,
            entities: Vec::new(),
            cell: [64.0, 64.0, 128.0],
            samples: Some(0),
            visibility: true,
        };
        let mut map = Map::new(&mut rng, &options);
        let what = match round % 50 {
            kind if kind < numbers.len() => {
                let (lump, mut size, offset, value) = numbers[kind];
                if (lump, options.version) == (Lump::Sides, 48) {
                    size = 12;
                }
                let count = map.lump(lump).len().div_ceil(size);
                map.set(lump, rng.below(count) * size + offset, value);
                format!("{:?}", numbers[kind])
            }
            kind if kind < numbers.len() + 17 => {
                let i = kind - numbers.len();
                if i > 0 {
                    map.lumps[i].push(0);
                }
                format!("size of part {i}")
            }
            _ => {
                map.version = [0, 45, 49][rng.below(3)];
                "version".into()
            }
        };
        let both = load(&what, c"maps/wrong.bsp", &map);
        let error = both[1].error.clone();
        let error = error.unwrap_or_else(|| format!("none with {what}"));
        let error = error.chars().filter(|x| !x.is_ascii_digit()).collect();
        *errors.entry(error).or_default() += 1;
    }
    println!("{errors:#?}");
    let count = errors.keys().filter(|error| !error.starts_with("none"));
    assert!(count.count() >= 25, "{errors:#?}");
}

/// All maps in the folder that `DP_MAPS` names, if it does. They aren't part of these tests.
#[test]
fn given_maps_match() {
    let Some(folder) = std::env::var_os("DP_MAPS") else {
        return;
    };
    let _guard = engine();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let file = std::fs::read(&path).unwrap();
        let Some(map) = Map::from_file(&file) else {
            continue;
        };
        for makes_portals in [0.0, 1.0] {
            let mut settings = Settings::DEFAULT;
            settings.makes_portals = makes_portals;
            settings.extra = makes_portals;
            settings.set();
            let name = path.display().to_string();
            let [c, rust] = load(&name, c"maps/given.bsp", &map);
            println!(
                "{name}: {} vertices, {} portals, C {:?}, Rust {:?}, {:?}",
                rust.model.mesh.vertex_count,
                rust.model.brush.portal_count,
                c.size(),
                rust.size(),
                rust.error,
            );
        }
    }
}
