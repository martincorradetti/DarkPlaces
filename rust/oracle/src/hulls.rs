//! Random maps of Quake 1, which have trees for boxes of a few sizes, and surfaces with light at the
//! nodes. See [`places`](crate::places) for the rest of them.

use core::ffi::c_int;
use core::mem::zeroed;
use core::ptr::{null, null_mut};

use dp_collision::hull::ClipNode;
use dp_ffi::model::{Leaf, Lightmap, Model, Surface, Texture, TextureInfo};
use dp_math::vector::{Vec3, cross, dot, normalize_once};

use crate::Rng;
use crate::model_brush_bsp::{_Mem_Free, oracle_pool};
use crate::model_brush_hulls::_Mem_Alloc;
use crate::places::{Options, Places};

/// What is in leafs, about as often as in maps. The last one doesn't exist.
const CONTENTS: [c_int; 12] = [-1, -1, -1, -1, -1, -2, -2, -3, -4, -5, -6, -9];
/// The colors of all surfaces.
const COLORS: usize = 60_000;
/// Those that some of them have for themselves.
const OWN: usize = 3 * 20 * 20;

/// A map. The model refers to everything else, which has to stay where it is.
pub struct Hulls {
    map: Places,
    nodes: [Vec<ClipNode>; 2],
    surfaces: Vec<Surface>,
    /// The corners of the surfaces.
    pub vertices: Vec<Vec3>,
    normals: Vec<Vec3>,
    lightmaps: Vec<Lightmap>,
    axes: Vec<TextureInfo>,
    textures: Vec<Texture>,
    colors: [*mut u8; 2],
}

impl Drop for Hulls {
    fn drop(&mut self) {
        for memory in self.colors {
            // SAFETY: from this memory, and nothing uses it anymore.
            unsafe { _Mem_Free(memory.cast(), null(), 0) };
        }
    }
}

/// Colors in memory that knows its size.
fn colors(from: &[u8]) -> *mut u8 {
    let size = from.len();
    // SAFETY: there is room for all of them.
    unsafe {
        let memory = _Mem_Alloc(oracle_pool(), null_mut(), size, 16, null(), 0).cast::<u8>();
        memory.copy_from_nonoverlapping(from.as_ptr(), size);
        memory
    }
}

impl Hulls {
    /// Makes a map.
    pub fn new(rng: &mut Rng, options: &Options) -> Self {
        let mut map = Places::new(rng, options);
        for leaf in &mut map.leafs {
            leaf.native_contents = CONTENTS[rng.below(12)];
        }
        let first = map.nodes.as_ptr();
        // The second tree is for larger things, so other places are solid.
        let nodes = [false, true].map(|larger| {
            let nodes = map.nodes.iter().enumerate();
            let nodes = nodes.map(|(i, node)| ClipNode {
                plane: i as c_int,
                // SAFETY: these are all parts of the map.
                children: node.children.map(|child| unsafe {
                    if !(*child).place.plane.is_null() {
                        child.offset_from(first) as c_int
                    } else if larger {
                        CONTENTS[rng.below(12)]
                    } else {
                        (*child.cast::<Leaf>()).native_contents
                    }
                }),
            });
            nodes.collect()
        });
        let mut hulls = Self {
            map,
            nodes,
            surfaces: Vec::new(),
            vertices: Vec::new(),
            normals: Vec::new(),
            lightmaps: Vec::new(),
            axes: Vec::new(),
            textures: Vec::new(),
            // As the loader makes them.
            colors: [colors(&rng.bytes(COLORS)), colors(&[128; OWN])],
        };
        hulls.make_textures(rng);
        for node in 0..options.nodes {
            hulls.make_surfaces(rng, node, options);
        }
        hulls.connect(rng, options);
        hulls
    }

    fn make_textures(&mut self, rng: &mut Rng) {
        for _ in 0..8 {
            // SAFETY: only numbers and pointers.
            let mut texture: Texture = unsafe { zeroed() };
            texture.name[0] = b"*a"[rng.below(2)];
            texture.contents = [0x1, 0x1001, 0x2, 0x14, 0x88, 0x1090][rng.below(6)];
            texture.base_material = [0x40, 0x40, 0x40, 0x80][rng.below(4)];
            texture.material = [0x40, 0x40, 0x40, 0x42, 0x200][rng.below(5)];
            texture.surface_flags = rng.below(1000) as c_int;
            self.textures.push(texture);
        }
        let textures = self.textures.as_ptr();
        for texture in &mut self.textures {
            texture.current = textures.wrapping_add(rng.below(8));
        }
    }

    /// Makes flat surfaces with the plane of a node.
    fn make_surfaces(&mut self, rng: &mut Rng, node: usize, options: &Options) {
        let count = [0, 1, 1, 2, 4][rng.below(5)];
        self.map.nodes[node].first_surface = self.surfaces.len() as u32;
        self.map.nodes[node].surface_count = count;
        let plane = self.map.planes[node].plane;
        for _ in 0..count {
            // SAFETY: only numbers and pointers.
            let mut surface: Surface = unsafe { zeroed() };
            let sign = [1.0, -1.0][rng.below(2)];
            let normal = plane.normal.map(|x| x * sign);
            // Two directions along the plane.
            let any = [(); 3].map(|()| rng.signed() as f32);
            let right = normalize_once(cross(normal, any));
            let up = cross(normal, right);

            let place = [(); 3].map(|()| (rng.signed() * options.size) as f32);
            let away = dot(place, plane.normal) - plane.dist;
            let center: Vec3 = core::array::from_fn(|i| place[i] - away * plane.normal[i]);
            let reach = options.size as f32 * [0.1, 0.5, 3.0][rng.below(3)];
            let corners = [3, 4, 4, 4, 5, 8, 0][rng.below(32).min(6) % 7];
            surface.first_vertex = self.vertices.len() as c_int;
            surface.vertex_count = corners;
            // Seldom in the wrong order, so that nothing is inside.
            let turn = if rng.below(12) == 0 { 1.0 } else { -1.0 };
            for i in 0..corners.max(1) {
                let angle = turn * i as f32 / corners.max(1) as f32 * core::f32::consts::TAU;
                let (sin, cos) = angle.sin_cos();
                self.vertices.push(core::array::from_fn(|i| {
                    let x = center[i] + reach * (cos * right[i] + sin * up[i]);
                    if options.slanted == 0 { x.round() } else { x }
                }));
                self.normals.push(normal);
            }
            surface.texture = match rng.below(16) {
                0 => null(),
                _ => &raw const self.textures[rng.below(8)],
            };
            self.surfaces.push(surface);
            self.make_light(rng, [right, up], center, reach);
        }
    }

    /// Makes the light for the last surface.
    fn make_light(&mut self, rng: &mut Rng, axes: [Vec3; 2], center: Vec3, reach: f32) {
        // Sometimes the light only covers a part of the surface.
        let cells = [0, 1, 2, 5, 19];
        let extents = [(); 2].map(|()| 16 * cells[rng.below(5)]);
        let mins = [(); 2].map(|()| 16 * (rng.below(9) as c_int - 4));
        let mut info = TextureInfo {
            axes: [[0.0; 4]; 2],
        };
        for i in 0..2 {
            let scale = (extents[i].max(8) as f32 / (2.0 * reach)) * [1.0, 0.5][rng.below(2)];
            let axis = axes[i].map(|x| x * scale);
            let middle = mins[i] as f32 + extents[i] as f32 / 2.0;
            let [x, y, z] = axis;
            info.axes[i] = [x, y, z, middle - dot(axis, center)];
        }
        self.axes.push(info);
        // SAFETY: only numbers and pointers.
        let mut light: Lightmap = unsafe { zeroed() };
        light.texture_mins = mins;
        light.extents = extents;
        let texture = self.surfaces[self.surfaces.len() - 1].texture;
        // SAFETY: one of the materials, or null.
        let is_liquid = unsafe { texture.as_ref() }.is_some_and(|x| x.name[0] == b'*');
        let used = rng.below(5);
        light.styles = core::array::from_fn(|i| {
            if i < used && rng.below(12) != 0 {
                rng.below(255) as u8
            } else {
                255
            }
        });
        let size = 3
            * 4
            * extents
                .map(|x| x as usize / 16 + 1)
                .iter()
                .product::<usize>();
        light.samples = match rng.below(12) {
            0 => null(),
            // Only liquids have this, with one style. The end of the memory is the end of the picture.
            1 | 2 if is_liquid && extents.iter().all(|&x| x > 0) => {
                light.styles = [light.styles[0], 255, 255, 255];
                self.colors[1].wrapping_add(OWN - size / 4).cast()
            }
            // Not at the edges.
            _ => {
                let first = 200 + rng.below(COLORS - size - 400);
                self.colors[0].wrapping_add(first).cast()
            }
        };
        self.lightmaps.push(light);
    }

    /// Makes the model refer to everything.
    fn connect(&mut self, rng: &mut Rng, options: &Options) {
        for (i, surface) in self.surfaces.iter_mut().enumerate() {
            self.lightmaps[i].texinfo = &raw const self.axes[i];
            if rng.below(16) != 0 {
                surface.lightmap = &raw const self.lightmaps[i];
            }
        }
        // SAFETY: the model is complete, and nothing else uses it now.
        let model = unsafe { &mut *self.map.model() };
        model.surface_count = self.surfaces.len() as c_int;
        model.surfaces = self.surfaces.as_ptr();
        model.mesh.vertex_count = self.vertices.len() as c_int;
        model.mesh.vertices = self.vertices.as_ptr();
        model.mesh.normals = self.normals.as_ptr();
        model.brush.formats[0] = rng.below(2) == 0;
        model.quake1.light_data = match rng.below(12) {
            0 => null(),
            _ => self.colors[0],
        };
        // A part of a map starts at another place, or has the same everywhere.
        let whole = rng.below(3) != 0;
        let mut start = || {
            if whole {
                0
            } else {
                rng.below(options.nodes) as c_int
            }
        };
        let starts = [(); 4].map(|()| start());
        for (i, hull) in model.quake1.hulls.iter_mut().take(4).enumerate() {
            hull.nodes = self.nodes[usize::from(i > 0)].as_ptr().cast();
            hull.planes = self.map.planes.as_ptr();
            hull.first_node = starts[i];
            hull.last_node = options.nodes as c_int - 1;
            if i > 0 && !whole && rng.below(4) == 0 {
                hull.first_node = CONTENTS[rng.below(12)];
            }
            let (mins, maxs) = [
                ([0.0; 3], [0.0; 3]),
                ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]),
                ([-32.0, -32.0, -24.0], [32.0, 32.0, 64.0]),
                ([-16.0, -16.0, -18.0], [16.0, 16.0, 18.0]),
            ][i];
            hull.size = [mins, maxs, core::array::from_fn(|i| maxs[i] - mins[i])];
        }
    }

    /// The model.
    pub fn model(&mut self) -> *mut Model {
        self.map.model()
    }

    /// How far each plane is from the origin.
    pub fn distances(&self) -> impl ExactSizeIterator<Item = f32> {
        self.map.planes.iter().map(|plane| plane.plane.dist)
    }
}
