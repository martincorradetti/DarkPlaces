//! Replaces the traces of `model_brush.c` through the collision tree of a model; declared in
//! `model_shared.h`. The rest of that file is still C.
//!
//! The tree finds the brushes and triangles, and `collision.rs` compares them with what
//! moves.

// The signatures are the C ones.
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_int, c_void};
use core::mem::MaybeUninit;
use core::ptr::NonNull;

use dp_collision::brush::boxes_touch;
use dp_collision::tree::{Around, Point, SPACE, Shape, Stack, Tree, Way};
use dp_geometry::bih::Leaf;
use dp_math::vector::Vec3;

use crate::collision::{
    ColBoxBrush, ColBrush, Collision_BrushForBox, Collision_TraceBrushBrushFloat,
    Collision_TraceBrushTriangleFloat, Collision_TraceLineBrushFloat,
    Collision_TraceLineTriangleFloat, Collision_TracePointBrushFloat, Trace,
    collision_bih_fullrecursion,
};
use crate::engine::{mod_q3bsp_curves_collisions, mod_q3bsp_optimizedtraceline};
use crate::model::{Bih, MapBrush, Model, Texture};
use crate::raw;

/// `BIH_BRUSH`
const BRUSH: i32 = 4;
/// `BIH_COLLISIONTRIANGLE`
const COLLISION_TRIANGLE: i32 = 5;
/// `BIH_RENDERTRIANGLE`
const RENDER_TRIANGLE: i32 = 6;

/// `SUPERCONTENTS_VISBLOCKERMASK`
const BLOCKS_VIEW: c_int = 0x1000;
/// `MATERIALFLAGMASK_TRANSLUCENT`: water with alpha, sky, what isn't drawn, alpha tests,
/// blending, water shaders and refraction.
const TRANSLUCENT: c_int = 0x10 | 0x80 | 0x200 | 0x800 | 0x1000 | 0x4_0000 | 0x8_0000;

/// Nodes that wait for their turn. Clearing the space would take longer than most traces.
struct Waiting<T> {
    count: usize,
    values: [MaybeUninit<T>; SPACE],
}

impl<T: Copy> Waiting<T> {
    #[inline(always)]
    const fn new() -> Self {
        Self {
            count: 0,
            values: [const { MaybeUninit::uninit() }; SPACE],
        }
    }
}

impl<T: Copy> Stack<T> for Waiting<T> {
    #[inline(always)]
    fn len(&self) -> usize {
        self.count
    }

    #[inline(always)]
    fn push(&mut self, value: T) {
        self.values[self.count] = MaybeUninit::new(value);
        self.count += 1;
    }

    #[inline(always)]
    fn pop(&mut self) -> Option<T> {
        self.count = self.count.checked_sub(1)?;
        // SAFETY: `push` has written everything up to the old count.
        Some(unsafe { self.values[self.count].assume_init() })
    }
}

/// What the trees of a model refer to.
struct Contents<'a> {
    brushes: &'a [MapBrush],
    textures: *const Texture,
    texture_count: usize,
    curves: (*const [c_int; 3], *const Vec3),
    triangles: &'a [[c_int; 3]],
    vertices: &'a [Vec3],
}

/// The corners of a triangle and its texture.
type Triangle = ([*const Vec3; 3], NonNull<Texture>);

impl<'a> Contents<'a> {
    /// # Safety
    ///
    /// The model must be completely loaded, and stay like this while the result is in use.
    #[inline(always)]
    unsafe fn new(model: *const Model) -> Self {
        // SAFETY: the caller guarantees this.
        unsafe {
            let brush = &(*model).brush;
            let mesh = &(*model).mesh;
            Self {
                brushes: raw::slice(brush.brushes, raw::length(brush.brush_count)),
                textures: (*model).texture_list,
                texture_count: raw::length((*model).texture_count),
                curves: (brush.collision_elements, brush.collision_vertices),
                triangles: raw::slice(mesh.elements, raw::length(mesh.triangle_count)),
                vertices: raw::slice(mesh.vertices, raw::length(mesh.vertex_count)),
            }
        }
    }

    /// The brush that a leaf is for.
    #[inline(always)]
    fn brush(&self, leaf: &Leaf) -> Option<*const ColBrush> {
        let brush = self.brushes.get(leaf.item as usize)?.brush;
        (!brush.is_null()).then_some(brush.cast())
    }

    #[inline(always)]
    fn texture(&self, leaf: &Leaf) -> Option<NonNull<Texture>> {
        let index = leaf.texture as usize;
        if index >= self.texture_count {
            return None;
        }
        NonNull::new(self.textures.wrapping_add(index).cast_mut())
    }

    /// The triangle of a curved surface that a leaf is for.
    #[inline(always)]
    fn curve(&self, leaf: &Leaf) -> Option<Triangle> {
        let texture = self.texture(leaf)?;
        let (elements, vertices) = self.curves;
        // SAFETY: the engine makes these triangles itself while it loads the map, and the
        // leafs for them at the same time.
        unsafe {
            let corners = *elements.offset(leaf.item as isize);
            Some((corners.map(|i| vertices.offset(i as isize)), texture))
        }
    }

    /// The visible triangle that a leaf is for.
    #[inline(always)]
    fn triangle(&self, leaf: &Leaf) -> Option<Triangle> {
        let texture = self.texture(leaf)?;
        let [a, b, c] = *self.triangles.get(leaf.item as usize)?;
        let corner = |i: c_int| self.vertices.get(i as usize).map(core::ptr::from_ref);
        Some(([corner(a)?, corner(b)?, corner(c)?], texture))
    }
}

/// The tree, unless there is none.
///
/// # Safety
///
/// It must be of a model that is completely loaded, and stay like this while the result is
/// in use.
#[inline(always)]
unsafe fn tree<'a>(bih: *const Bih) -> Option<Tree<'a>> {
    // SAFETY: the caller guarantees this.
    unsafe {
        let bih = &*bih;
        (!bih.nodes.is_null()).then(|| Tree {
            nodes: raw::slice(bih.nodes, raw::length(bih.node_count)),
            leafs: raw::slice(bih.leafs, raw::length(bih.leaf_count)),
            root: bih.root,
        })
    }
}

/// A trace that hasn't hit anything yet.
#[inline(always)]
fn new_trace(solid: c_int, skipped: c_int, skipped_materials: c_int) -> Trace {
    Trace {
        solid_contents: solid,
        skipped_contents: skipped,
        skipped_materials,
        ..Trace::new()
    }
}

/// Finds out what is at a point.
///
/// # Safety
///
/// `trace` must be writable, `model` completely loaded, and `start` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_CollisionBIH_TracePoint(
    model: *mut Model,
    _frameblend: *const c_void,
    _skeleton: *const c_void,
    trace: *mut Trace,
    start: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
) {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        trace.write(new_trace(
            hitsupercontentsmask,
            skipsupercontentsmask,
            skipmaterialflagsmask,
        ));
        let Some(tree) = tree(&raw const (*model).collision_tree) else {
            return;
        };
        let contents = Contents::new(model);
        // Triangles have no volume, so a point can't be in one.
        tree.at_point(*start, &mut Waiting::new(), |leaf| {
            if leaf.kind == BRUSH {
                if let Some(brush) = contents.brush(leaf) {
                    Collision_TracePointBrushFloat(trace, start, brush);
                }
            }
        });
    }
}

/// Traces a line through one of the trees of a model.
///
/// # Safety
///
/// As for [`Mod_CollisionBIH_TracePoint`]. `bih` must be a tree of the model.
unsafe fn trace_line(
    model: *mut Model,
    trace: *mut Trace,
    start: *const Vec3,
    end: *const Vec3,
    masks: [c_int; 3],
    bih: *const Bih,
) {
    let [solid, skipped, skipped_materials] = masks;
    // SAFETY: the caller guarantees all of this.
    unsafe {
        // As in C, a model without a tree has nothing to look at.
        let Some(tree) = tree(bih) else {
            return;
        };
        let way = Way {
            start: *start,
            end: *end,
        };
        if way.start == way.end {
            // Always in the tree for collisions.
            return Mod_CollisionBIH_TracePoint(
                model,
                core::ptr::null(),
                core::ptr::null(),
                trace,
                start,
                solid,
                skipped,
                skipped_materials,
            );
        }
        trace.write(new_trace(solid, skipped, skipped_materials));
        let contents = Contents::new(model);
        let curves = mod_q3bsp_curves_collisions.integer != 0;
        let everything = collision_bih_fullrecursion.integer() != 0;
        tree.near(way, &Point, everything, &mut Waiting::new(), |leaf| {
            let triangle = match leaf.kind {
                BRUSH => {
                    if let Some(brush) = contents.brush(leaf) {
                        Collision_TraceLineBrushFloat(trace, start, end, brush, brush);
                    }
                    None
                }
                COLLISION_TRIANGLE if curves => contents.curve(leaf),
                RENDER_TRIANGLE => contents.triangle(leaf),
                _ => None,
            };
            if let Some(([a, b, c], texture)) = triangle {
                let (contents, flags) = surface(texture);
                Collision_TraceLineTriangleFloat(
                    trace,
                    start,
                    end,
                    a,
                    b,
                    c,
                    contents,
                    flags,
                    Some(texture),
                );
            }
        });
    }
}

/// The contents and the properties of a surface with this texture.
///
/// # Safety
///
/// The texture must be one of a model that is loaded.
#[inline(always)]
unsafe fn surface(texture: NonNull<Texture>) -> (c_int, c_int) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let texture = texture.as_ptr();
        ((*texture).contents, (*texture).surface_flags)
    }
}

/// Traces a line.
///
/// # Safety
///
/// `trace` must be writable, `model` completely loaded, and the points readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_CollisionBIH_TraceLine(
    model: *mut Model,
    frameblend: *const c_void,
    skeleton: *const c_void,
    trace: *mut Trace,
    start: *const Vec3,
    end: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
) {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        if *start == *end {
            return Mod_CollisionBIH_TracePoint(
                model,
                frameblend,
                skeleton,
                trace,
                start,
                hitsupercontentsmask,
                skipsupercontentsmask,
                skipmaterialflagsmask,
            );
        }
        let masks = [
            hitsupercontentsmask,
            skipsupercontentsmask,
            skipmaterialflagsmask,
        ];
        let bih = &raw const (*model).collision_tree;
        trace_line(model, trace, start, end, masks, bih);
    }
}

/// Traces a line against what is visible.
///
/// # Safety
///
/// As for [`Mod_CollisionBIH_TraceLine`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_CollisionBIH_TraceLineAgainstSurfaces(
    model: *mut Model,
    _frameblend: *const c_void,
    _skeleton: *const c_void,
    trace: *mut Trace,
    start: *const Vec3,
    end: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
) {
    let masks = [
        hitsupercontentsmask,
        skipsupercontentsmask,
        skipmaterialflagsmask,
    ];
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let bih = &raw const (*model).render_tree;
        trace_line(model, trace, start, end, masks, bih);
    }
}

/// Traces a brush. It can turn on the way, but its box is taken as if it moves from the
/// middle of the box at the start to the middle of the one at the end.
///
/// # Safety
///
/// `trace` must be writable and `model` completely loaded. The brushes must be complete,
/// and the one at the end have as many corners, edges and faces as the one at the start.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_CollisionBIH_TraceBrush(
    model: *mut Model,
    frameblend: *const c_void,
    skeleton: *const c_void,
    trace: *mut Trace,
    thisbrush_start: *mut ColBrush,
    thisbrush_end: *mut ColBrush,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
) {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let [at_start, at_end] =
            [thisbrush_start, thisbrush_end].map(|brush| [(*brush).mins, (*brush).maxs]);
        if mod_q3bsp_optimizedtraceline.integer != 0
            && at_start[0] == at_start[1]
            && at_end[0] == at_end[1]
        {
            // This also takes care of one that doesn't move.
            return Mod_CollisionBIH_TraceLine(
                model,
                frameblend,
                skeleton,
                trace,
                &raw const (*thisbrush_start).mins,
                &raw const (*thisbrush_end).mins,
                hitsupercontentsmask,
                skipsupercontentsmask,
                skipmaterialflagsmask,
            );
        }
        // As in C, a model without a tree has nothing to look at.
        let Some(tree) = tree(&raw const (*model).collision_tree) else {
            return;
        };
        trace.write(new_trace(
            hitsupercontentsmask,
            skipsupercontentsmask,
            skipmaterialflagsmask,
        ));

        let (way, around) = path(at_start, at_end);
        let contents = Contents::new(model);
        let curves = mod_q3bsp_curves_collisions.integer != 0;
        tree.near(way, &around, false, &mut Waiting::new(), |leaf| {
            let triangle = match leaf.kind {
                BRUSH => {
                    if let Some(brush) = contents.brush(leaf) {
                        Collision_TraceBrushBrushFloat(
                            trace,
                            thisbrush_start,
                            thisbrush_end,
                            brush,
                            brush,
                        );
                    }
                    None
                }
                COLLISION_TRIANGLE if curves => contents.curve(leaf),
                RENDER_TRIANGLE => contents.triangle(leaf),
                _ => None,
            };
            if let Some(([a, b, c], texture)) = triangle {
                let (contents, flags) = surface(texture);
                Collision_TraceBrushTriangleFloat(
                    trace,
                    thisbrush_start,
                    thisbrush_end,
                    a,
                    b,
                    c,
                    contents,
                    flags,
                    Some(texture),
                );
            }
        });
    }
}

/// How the middle of a box moves, and a box around it that has enough space for both.
fn path(start: [Vec3; 2], end: [Vec3; 2]) -> (Way, impl Shape) {
    let middle = |[mins, maxs]: [Vec3; 2]| core::array::from_fn(|i| 0.5 * (mins[i] + maxs[i]));
    let way = Way {
        start: middle(start),
        end: middle(end),
    };
    let around = |corner: usize| -> [Vec3; 2] {
        [(start, way.start), (end, way.end)]
            .map(|(bounds, middle)| core::array::from_fn(|i| bounds[corner][i] - middle[i]))
    };
    let ([a, b], [c, d]) = (around(0), around(1));
    let around = Around {
        mins: core::array::from_fn(|i| if a[i] < b[i] { a[i] } else { b[i] }),
        maxs: core::array::from_fn(|i| if c[i] > d[i] { c[i] } else { d[i] }),
    };
    (way, around)
}

/// Traces a box.
///
/// # Safety
///
/// `trace` must be writable, `model` completely loaded, and the rest readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_CollisionBIH_TraceBox(
    model: *mut Model,
    frameblend: *const c_void,
    skeleton: *const c_void,
    trace: *mut Trace,
    start: *const Vec3,
    boxmins: *const Vec3,
    boxmaxs: *const Vec3,
    end: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
) {
    // SAFETY: the caller guarantees this. The brushes don't move after they are made, and
    // that writes all of them.
    unsafe {
        let (mins, maxs) = (*boxmins, *boxmaxs);
        let mut brushes = [const { MaybeUninit::<ColBoxBrush>::uninit() }; 2];
        for (brush, position) in brushes.iter_mut().zip([*start, *end]) {
            let corner = |size: Vec3| -> Vec3 { core::array::from_fn(|i| position[i] + size[i]) };
            Collision_BrushForBox(brush.as_mut_ptr(), &corner(mins), &corner(maxs), 0, 0, None);
        }
        let [at_start, at_end] = brushes
            .each_mut()
            .map(|brush| &raw mut (*brush.as_mut_ptr()).brush);
        Mod_CollisionBIH_TraceBrush(
            model,
            frameblend,
            skeleton,
            trace,
            at_start,
            at_end,
            hitsupercontentsmask,
            skipsupercontentsmask,
            skipmaterialflagsmask,
        );
    }
}

/// The contents at a point.
///
/// # Safety
///
/// `model` must be completely loaded, and `point` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_CollisionBIH_PointSuperContents(
    model: *mut Model,
    _frame: c_int,
    point: *const Vec3,
) -> c_int {
    let mut trace = Trace::new();
    let none = core::ptr::null();
    // SAFETY: the caller guarantees this.
    unsafe { Mod_CollisionBIH_TracePoint(model, none, none, &mut trace, point, 0, 0, 0) };
    trace.start_contents
}

/// Whether nothing is between two points. It should also be true if the first thing is in a
/// box, but the traces don't tell where they end, so that only works at the origin.
///
/// # Safety
///
/// `model` must be completely loaded, and the rest readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_CollisionBIH_TraceLineOfSight(
    model: *mut Model,
    start: *const Vec3,
    end: *const Vec3,
    acceptmins: *const Vec3,
    acceptmaxs: *const Vec3,
) -> bool {
    let mut trace = Trace::new();
    let none = core::ptr::null();
    // SAFETY: the caller guarantees this.
    unsafe {
        Mod_CollisionBIH_TraceLine(
            model,
            none,
            none,
            &mut trace,
            start,
            end,
            BLOCKS_VIEW,
            0,
            TRANSLUCENT,
        );
        let end = trace.end.map(|x| x as f32);
        trace.fraction == 1.0 || boxes_touch((end, end), (*acceptmins, *acceptmaxs))
    }
}

/// For models that are only triangles. A point can't be in one of these, so this never finds
/// anything.
///
/// # Safety
///
/// `trace` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_CollisionBIH_TracePoint_Mesh(
    _model: *mut Model,
    _frameblend: *const c_void,
    _skeleton: *const c_void,
    trace: *mut Trace,
    _start: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        trace.write(new_trace(
            hitsupercontentsmask,
            skipsupercontentsmask,
            skipmaterialflagsmask,
        ));
    }
}

/// The same for the contents.
#[unsafe(no_mangle)]
pub extern "C" fn Mod_CollisionBIH_PointSuperContents_Mesh(
    _model: *mut Model,
    _frame: c_int,
    _point: *const Vec3,
) -> c_int {
    0
}
