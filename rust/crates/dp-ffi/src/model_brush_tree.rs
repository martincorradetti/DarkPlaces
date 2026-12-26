//! Replaces the function of `model_brush.c` that makes the search trees of a model; declared in
//! `model_shared.h`. The rest of that file is still C.
//!
//! The nodes are only copied to the memory of the model when it is known how many there are.

use core::ffi::c_int;
use core::ptr;

use dp_geometry::bih::{Leaf, build};
use dp_geometry::portals::Bounds;
use dp_math::vector::Vec3;

use crate::collision::ColBrush;
use crate::model::{Bih, MapBrush, Model, Surface, Texture};
use crate::pool::{Pool, PoolArray};
use crate::raw::{length, slice};

/// `BIH_BRUSH`
const BRUSH: i32 = 4;
/// `BIH_COLLISIONTRIANGLE`
const COLLISION_TRIANGLE: i32 = 5;
/// `BIH_RENDERTRIANGLE`
const RENDER_TRIANGLE: i32 = 6;
/// `MATERIALFLAG_MESHCOLLISIONS`: things collide with what is visible of it.
const COLLIDES: c_int = 0x1;

unsafe extern "C" {
    /// The model that is loaded now.
    static loadmodel: *mut Model;
}

/// What things can collide with in a model, and what is visible of it.
struct Parts<'a> {
    /// Those that belong to this part of a map, and the number of the first one.
    surfaces: (&'a [Surface], usize),
    brushes: (&'a [MapBrush], usize),
    textures: *const Texture,
    /// Three corners for each visible triangle.
    triangles: &'a [[c_int; 3]],
    vertices: &'a [Vec3],
    /// The same for the simpler version of curves.
    curves: (*const [c_int; 3], *const Vec3),
}

/// The part of a list with these numbers.
fn part<T>(list: &[T], first: c_int, end: c_int) -> (&[T], usize) {
    let (first, end) = (length(first), length(end).min(list.len()));
    (list.get(first..end).unwrap_or_default(), first)
}

impl<'a> Parts<'a> {
    /// # Safety
    ///
    /// The model must have all of its surfaces, brushes and textures, and nothing may change them
    /// while the result is in use.
    unsafe fn new(model: *const Model) -> Self {
        // SAFETY: the caller guarantees this.
        unsafe {
            let (model, brush, mesh) = (&*model, &(*model).brush, &(*model).mesh);
            let surfaces = slice(model.surfaces, length(model.surface_count));
            let [first, end] = model.submodel_surfaces;
            let brushes = slice(brush.brushes, length(brush.brush_count));
            let last_brush = model.first_brush.saturating_add(model.brush_count);
            Self {
                surfaces: part(surfaces, first, end),
                brushes: part(brushes, model.first_brush, last_brush),
                textures: model.texture_list,
                triangles: slice(mesh.elements, length(mesh.triangle_count)),
                vertices: slice(mesh.vertices, length(mesh.vertex_count)),
                curves: (brush.collision_elements, brush.collision_vertices),
            }
        }
    }

    /// Surfaces and their numbers.
    fn surfaces(&self) -> impl Iterator<Item = (usize, &'a Surface)> {
        let (surfaces, first) = self.surfaces;
        (first..).zip(surfaces)
    }

    /// The number of a texture.
    fn texture(&self, texture: *const Texture) -> i32 {
        let distance = texture.addr().wrapping_sub(self.textures.addr()) as isize;
        (distance / size_of::<Texture>() as isize) as i32
    }

    /// The visible triangles.
    fn visible(&self, include: impl Fn(&Surface) -> bool) -> impl Iterator<Item = Leaf> {
        let surfaces = self.surfaces().filter(move |(_, surface)| include(surface));
        surfaces.flat_map(move |(number, surface)| {
            let first = length(surface.first_triangle);
            let triangles = self.triangles.get(first..).unwrap_or_default();
            let triangles = triangles.iter().take(length(surface.triangle_count));
            let texture = self.texture(surface.texture);
            (first..).zip(triangles).map(move |(i, corners)| {
                let corners = corners.map(|i| self.vertices.get(i as usize).unwrap_or(&[0.0; 3]));
                Leaf {
                    kind: RENDER_TRIANGLE,
                    texture,
                    surface: number as i32,
                    item: i as i32,
                    ..Leaf::around(corners)
                }
            })
        })
    }

    fn brushes(&self) -> impl Iterator<Item = Leaf> {
        let (brushes, first) = self.brushes;
        (first..).zip(brushes).filter_map(|(i, brush)| {
            // SAFETY: the brush of a map, or null.
            let shape = unsafe { brush.brush.cast::<ColBrush>().as_ref() }?;
            Some(Leaf {
                kind: BRUSH,
                mins: shape.mins,
                maxs: shape.maxs,
                texture: self.texture(brush.texture),
                surface: -1,
                item: i as i32,
            })
        })
    }

    fn curves(&self) -> impl Iterator<Item = Leaf> {
        let (elements, vertices) = self.curves;
        self.surfaces().flat_map(move |(number, surface)| {
            let [first, count, _] = surface.collision;
            let texture = self.texture(surface.texture);
            (first..first.saturating_add(count)).map(move |i| {
                // SAFETY: the engine makes these triangles itself while it loads the map, so they
                // exist, and so do their corners.
                let corners = unsafe {
                    (*elements.offset(i as isize)).map(|corner| &*vertices.offset(corner as isize))
                };
                Leaf {
                    kind: COLLISION_TRIANGLE,
                    texture,
                    surface: number as i32,
                    item: i,
                    ..Leaf::around(corners)
                }
            })
        })
    }

    /// Everything that things collide with.
    fn solid(&self) -> impl Iterator<Item = Leaf> {
        self.visible(|surface| {
            // SAFETY: a texture of the model, or null.
            let texture = unsafe { surface.texture.as_ref() };
            texture.is_some_and(|texture| texture.base_material & COLLIDES != 0)
        })
        .chain(self.brushes())
        .chain(self.curves())
    }
}

/// Makes a tree for the visible triangles of a model, or for what things collide with. Returns
/// `out`, or null if there are none. Then `out` doesn't change.
///
/// # Safety
///
/// `model` must be the model that is loaded now or a part of it, with everything that is in the
/// tree, and `out` one of its trees.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_MakeCollisionBIH(
    model: *mut Model,
    userendersurfaces: bool,
    out: *mut Bih,
) -> *mut Bih {
    // SAFETY: the caller guarantees this.
    let (pool, parts) = unsafe {
        let pool = Pool::new((*loadmodel).pool, c"model_brush_tree.rs");
        (pool, Parts::new(model))
    };
    let leafs: Vec<Leaf> = if userendersurfaces {
        parts.visible(|_| true).collect()
    } else {
        parts.solid().collect()
    };
    if leafs.is_empty() {
        return ptr::null_mut();
    }
    let tree = build(&leafs, leafs.len() + 1);
    let nodes = tree.nodes.len() as c_int;
    let bih = Bih {
        leaf_count: leafs.len() as c_int,
        leafs: PoolArray::copy_of(pool, &leafs).leak(),
        node_count: nodes,
        nodes: PoolArray::copy_of(pool, &tree.nodes).leak(),
        root: 0,
        bounds: Bounds {
            mins: tree.mins,
            maxs: tree.maxs,
        },
        max_nodes: nodes,
        error: c_int::from(!tree.complete),
        // The memory that these are for in C is already free again then.
        scratch: [ptr::null::<c_int>(); 2],
    };
    // SAFETY: the caller guarantees that it is writable.
    unsafe { out.write(bih) };
    out
}
