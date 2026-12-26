//! Replaces the functions of `model_brush.c` that trace lines and boxes through maps of Quake 1, and
//! that find the light on their floors. `model_t` has pointers to most of them, which the rest of
//! that file sets. It is still C.

// The signatures are the C ones.
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_int, c_void};
use core::ptr::{NonNull, null_mut};

use dp_collision::brush::{Face, boxes_touch};
use dp_collision::bsp;
use dp_collision::hull::{self, ClipNode, Kind, Material, Polygon, Rules, Surfaces};
use dp_geometry::polygon;
use dp_math::plane::Plane;
use dp_math::vector::Vec3;
use dp_render::lightmap::Lightmap;

use crate::collision::{
    ColBrush, Collision_TraceLineBrushFloat, Surface, Trace, collision_impactnudge,
};
use crate::engine::{
    mod_q1bsp_traceoutofsolid, mod_q1bsp_zero_hullsize_cutoff,
    sv_gameplayfix_q1bsptracelinereportstexture,
};
use crate::model::{self, BLOCKS_VIEW, Hull, Leaf, Model, Node, TRANSLUCENT, Texture};
use crate::model_brush_bsp::{Bridge_MemorySize, Loaded};
use crate::raw::{length, slice};

/// The picture that the loader makes for liquids without light, which is the same everywhere.
static WHITE: [u8; 256 * 256 * 3] = [128; 256 * 256 * 3];
/// `MATERIALFLAG_WALL`
const WALL: c_int = 0x40;

unsafe extern "C" {
    /// How bright each of the 256 lights that change is.
    fn Bridge_LightStyles() -> *const [f32; 256];

    // What traces hit in maps of Quake 1.
    static mod_q1bsp_texture_solid: Texture;
    static mod_q1bsp_texture_sky: Texture;
    static mod_q1bsp_texture_lava: Texture;
    static mod_q1bsp_texture_slime: Texture;
    static mod_q1bsp_texture_water: Texture;
}

impl Surfaces for Loaded<'_> {
    type Texture = Surface;

    #[inline]
    fn polygons(
        &self,
        node: *const Node,
        wanted: impl Fn(i32, i32) -> bool,
    ) -> impl Iterator<Item = Polygon<'_, Surface>> {
        let mesh = &self.model.mesh;
        // SAFETY: `node` was found in the tree, and the model is loaded, so these are complete arrays.
        let (surfaces, corners, normals) = unsafe {
            let count = length(mesh.vertex_count);
            (
                self.surfaces(&*node),
                slice(mesh.vertices, count),
                slice(mesh.normals, count),
            )
        };
        surfaces.iter().filter_map(move |surface| {
            // SAFETY: a texture of the model, or null.
            let texture = unsafe { surface.texture.as_ref() }?;
            if !wanted(texture.contents, texture.material) {
                return None;
            }
            // SAFETY: as above.
            let shown = unsafe { texture.current.as_ref() }?;
            let first = usize::try_from(surface.first_vertex).ok()?;
            let corners = corners.get(first..)?.get(..length(surface.vertex_count))?;
            Some(Polygon {
                corners,
                // They all face the same direction.
                normal: *normals.get(first)?,
                shown: material(shown),
                shown_contents: shown.contents,
            })
        })
    }

    #[inline]
    fn native_contents(leaf: &Leaf) -> i32 {
        leaf.native_contents
    }
}

impl<'a> Loaded<'a> {
    /// The surfaces at a node.
    ///
    /// # Safety
    ///
    /// The node must be one of the tree.
    unsafe fn surfaces(&self, node: &Node) -> &'a [model::Surface] {
        // SAFETY: the model is loaded, so this is a complete array.
        let all = unsafe { slice(self.model.surfaces, length(self.model.surface_count)) };
        let first = all.get(node.first_surface as usize..).unwrap_or_default();
        &first[..first.len().min(node.surface_count as usize)]
    }
}

/// What a trace says about a texture it hits.
fn material(texture: &Texture) -> Material<Surface> {
    Material {
        texture: Some(NonNull::from(texture)),
        surface_flags: texture.surface_flags,
    }
}

/// What stands for the contents of leafs, which have no textures.
fn leaf_material(kind: Kind) -> Material<Surface> {
    // SAFETY: the engine sets them when it starts, and never again.
    material(unsafe {
        match kind {
            Kind::Solid => &mod_q1bsp_texture_solid,
            Kind::Sky => &mod_q1bsp_texture_sky,
            Kind::Lava => &mod_q1bsp_texture_lava,
            Kind::Slime => &mod_q1bsp_texture_slime,
            Kind::Water => &mod_q1bsp_texture_water,
        }
    })
}

/// The tree for one size of a map.
///
/// # Safety
///
/// The model must be completely loaded, and nothing may change it while the result is in use.
unsafe fn tree<'a>(model: &'a Model, hull: &Hull) -> hull::Hull<'a> {
    let nodes = match hull.last_node.checked_add(1) {
        Some(count) => length(count),
        None => 0,
    };
    // SAFETY: the caller guarantees this. All trees use the planes of the model.
    unsafe {
        hull::Hull {
            nodes: slice(hull.nodes.cast::<ClipNode>(), nodes),
            planes: slice(hull.planes.cast::<Plane>(), length(model.brush.plane_count)),
            first: hull.first_node,
        }
    }
}

/// Which tree is used for boxes of this size, where one with this width is for a player.
fn choose(model: &Model, size: [f64; 3], widest: impl Fn(f64) -> bool) -> &Hull {
    // SAFETY: a setting, which only the main thread changes.
    let cutoff = unsafe { mod_q1bsp_zero_hullsize_cutoff.value };
    &model.quake1.hulls[hull::choose(size, cutoff, widest, model.brush.formats[0])]
}

/// A trace that hasn't started, with the contents and materials it looks for.
fn new_trace(solid: c_int, skipped: c_int, skipped_materials: c_int) -> Trace {
    Trace {
        solid_contents: solid,
        skipped_contents: skipped,
        skipped_materials,
        ..Trace::new()
    }
}

/// Follows a line through a tree.
///
/// # Safety
///
/// As for [`tree`].
unsafe fn follow(model: &Model, hull: &Hull, ends: [[f64; 3]; 2], trace: &mut Trace) {
    trace.all_solid = true;
    // SAFETY: the caller guarantees this. The settings only change between traces.
    unsafe {
        let rules = Rules {
            nudge: collision_impactnudge.value(),
            leaves_solid: mod_q1bsp_traceoutofsolid.integer != 0,
        };
        tree(model, hull).trace_line(ends, leaf_material, rules, trace);
    }
}

/// Finds out what is at a point. This doesn't look for any contents, so the point is never in
/// something solid.
///
/// # Safety
///
/// As for [`tree`].
unsafe fn look(model: &Model, point: Vec3, trace: &mut Trace) {
    *trace = Trace::new();
    // SAFETY: the caller guarantees this.
    unsafe { tree(model, &model.quake1.hulls[0]) }.trace_point(point, trace);
}

/// Follows a line to the first surface.
///
/// # Safety
///
/// As for [`tree`].
unsafe fn find_surface(model: &Model, ends: [&Vec3; 2], trace: &mut Trace) {
    trace.all_solid = true;
    // SAFETY: the caller guarantees this.
    let map = unsafe { Loaded::new(model) };
    let ends = ends.map(|end| end.map(f64::from));
    hull::trace_surfaces(&map, map.root(), ends, collision_impactnudge.value(), trace);
}

/// Follows a line in the way that the settings say.
///
/// # Safety
///
/// As for [`tree`].
unsafe fn trace_line(model: &Model, ends: [&Vec3; 2], trace: &mut Trace) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if ends[0] == ends[1] {
            look(model, *ends[0], trace);
        } else if sv_gameplayfix_q1bsptracelinereportstexture.integer != 0 {
            find_surface(model, ends, trace);
        } else {
            let ends = ends.map(|end| end.map(f64::from));
            follow(model, &model.quake1.hulls[0], ends, trace);
        }
    }
}

/// Converts what is in a leaf to the numbers that all formats share.
#[unsafe(no_mangle)]
pub extern "C" fn Mod_Q1BSP_SuperContentsFromNativeContents(nativecontents: c_int) -> c_int {
    hull::from_native(nativecontents)
}

/// Converts contents to the numbers of Quake 1.
#[unsafe(no_mangle)]
pub extern "C" fn Mod_Q1BSP_NativeContentsFromSuperContents(supercontents: c_int) -> c_int {
    hull::to_native(supercontents)
}

/// Finds out what is at a point.
///
/// # Safety
///
/// `model` must be completely loaded, `trace` writable, and `start` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Q1BSP_TracePoint(
    model: *mut Model,
    _frameblend: *const c_void,
    _skeleton: *const c_void,
    trace: *mut Trace,
    start: *const Vec3,
    _hitsupercontentsmask: c_int,
    _skipsupercontentsmask: c_int,
    _skipmaterialflagsmask: c_int,
) {
    // SAFETY: the caller guarantees this.
    unsafe { look(&*model, *start, &mut *trace) };
}

/// Follows a line to the first thing in its way.
///
/// # Safety
///
/// `model` must be completely loaded, `trace` writable, and the points readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Q1BSP_TraceLine(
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
    let new = new_trace(
        hitsupercontentsmask,
        skipsupercontentsmask,
        skipmaterialflagsmask,
    );
    // SAFETY: the caller guarantees this.
    unsafe {
        trace.write(new);
        trace_line(&*model, [&*start, &*end], &mut *trace);
    }
}

/// Moves a box to the first thing in its way. The map only knows a few sizes, so the next one is used.
///
/// # Safety
///
/// `model` must be completely loaded, `trace` writable, and the points readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Q1BSP_TraceBox(
    model: *mut Model,
    _frameblend: *const c_void,
    _skeleton: *const c_void,
    trace: *mut Trace,
    start: *const Vec3,
    boxmins: *const Vec3,
    boxmaxs: *const Vec3,
    end: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
) {
    let new = new_trace(
        hitsupercontentsmask,
        skipsupercontentsmask,
        skipmaterialflagsmask,
    );
    // SAFETY: the caller guarantees this.
    unsafe {
        let (model, mins, maxs) = (&*model, *boxmins, *boxmaxs);
        let ends = [&*start, &*end];
        trace.write(new);
        let trace = &mut *trace;
        if mins == maxs {
            return trace_line(model, ends, trace);
        }
        let size = [0, 1, 2].map(|i| f64::from(maxs[i] - mins[i]));
        // A bit more than 32, because boxes that were turned aren't exact.
        let hull = choose(model, size, |width| width < 32.1);
        // The tree is for the origin of its own box.
        let ends = ends.map(|end| [0, 1, 2].map(|i| f64::from(end[i] + mins[i] - hull.size[0][i])));
        follow(model, hull, ends, trace);
    }
}

/// What is at a point.
///
/// # Safety
///
/// `model` must be completely loaded, and `point` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Q1BSP_PointSuperContents(
    model: *mut Model,
    _frame: c_int,
    point: *const Vec3,
) -> c_int {
    // SAFETY: the caller guarantees this.
    let number = unsafe {
        let model = &*model;
        tree(model, &model.quake1.hulls[0]).contents(*point)
    };
    hull::from_native(number)
}

/// Follows a line to the first surface that has a texture.
///
/// # Safety
///
/// As for [`Mod_Q1BSP_TraceLine`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Q1BSP_TraceLineAgainstSurfaces(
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
    let new = new_trace(
        hitsupercontentsmask,
        skipsupercontentsmask,
        skipmaterialflagsmask,
    );
    // SAFETY: the caller guarantees this.
    unsafe {
        trace.write(new);
        find_surface(&*model, [&*start, &*end], &mut *trace);
    }
}

/// Whether a line gets to its end or into a box.
///
/// # Safety
///
/// `model` must be completely loaded, and the points readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Q1BSP_TraceLineOfSight(
    model: *mut Model,
    start: *const Vec3,
    end: *const Vec3,
    acceptmins: *const Vec3,
    acceptmaxs: *const Vec3,
) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mut trace = new_trace(BLOCKS_VIEW, 0, TRANSLUCENT);
        trace_line(&*model, [&*start, &*end], &mut trace);
        let (mins, maxs) = (*acceptmins, *acceptmaxs);
        // Only traces to surfaces set the end. It is 0 for the others.
        trace.fraction == 1.0
            || (0..3)
                .all(|i| trace.end[i] <= f64::from(maxs[i]) && trace.end[i] >= f64::from(mins[i]))
    }
}

/// The light of the floor below a point. `ambientcolor` is added to what is there, and
/// `diffusecolor` only set in maps without light.
///
/// # Safety
///
/// `model` must be completely loaded, `p` readable, and the rest readable and writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BSP_LightPoint(
    model: *mut Model,
    p: *const Vec3,
    ambientcolor: *mut Vec3,
    diffusecolor: *mut Vec3,
    diffusenormal: *mut Vec3,
) {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let map = Loaded::new(model);
        let [x, y, z] = *p;
        // Nobody knows where the light comes from.
        diffusenormal.write([0.0, 0.0, 1.0]);
        if map.model.quake1.light_data.is_null() {
            ambientcolor.write([1.0; 3]);
            diffusecolor.write([0.0; 3]);
            return;
        }
        let Some(root) = map.root() else { return };
        let mut color = *ambientcolor;
        let heights = (z + 0.125, z - 65536.0);
        bsp::fall(&map, root, [x, y], heights, &mut |node, height| {
            let mut surfaces = map.surfaces(&*node).iter();
            surfaces.any(|surface| add_light(map.model, surface, [x, y, height], &mut color))
        });
        ambientcolor.write(color);
    }
}

/// Adds the light that a surface has at a point. Returns whether it has any there.
///
/// # Safety
///
/// `surface` must be one of `model`, which must be completely loaded.
unsafe fn add_light(
    model: &Model,
    surface: &model::Surface,
    point: Vec3,
    color: &mut Vec3,
) -> bool {
    // SAFETY: the caller guarantees all of this. The colors are in the memory for all surfaces, or
    // the loader made as many as the picture has.
    unsafe {
        let (Some(texture), Some(light)) = (surface.texture.as_ref(), surface.lightmap.as_ref())
        else {
            return false;
        };
        let samples = light.samples.cast::<u8>();
        if texture.base_material & WALL == 0 || samples.is_null() {
            return false;
        }
        let Some(info) = light.texinfo.as_ref() else {
            return false;
        };
        let brightness = &*Bridge_LightStyles();
        let used = light.styles.iter().take_while(|&&style| style != 255);
        let mut styles = [0.0; 4];
        let mut count = 0;
        for (style, &number) in styles.iter_mut().zip(used) {
            *style = brightness[usize::from(number)];
            count += 1;
        }

        let all = model.quake1.light_data;
        let mut colors = slice(all, Bridge_MemorySize(all.cast_mut().cast()));
        let mut first = samples.addr().wrapping_sub(all.addr());
        if first >= colors.len() {
            // Only liquids can have a picture of their own.
            if texture.name[0] != b'*' {
                return false;
            }
            let [width, height] = light.extents.map(|extent| length((extent >> 4) + 1));
            first = 0;
            colors = &WHITE[..width.min(256) * height.min(256) * 3];
        }
        let lightmap = Lightmap {
            axes: &info.axes,
            mins: light.texture_mins,
            extents: light.extents,
            styles: &styles[..count],
            colors,
            first,
        };
        lightmap.add(point, color)
    }
}

/// Makes a box as large as the next size that the map knows.
///
/// # Safety
///
/// `cmodel` must be completely loaded, and the other pointers readable and writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Q1BSP_RoundUpToHullSize(
    cmodel: *mut Model,
    inmins: *const Vec3,
    inmaxs: *const Vec3,
    outmins: *mut Vec3,
    outmaxs: *mut Vec3,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let (mins, maxs) = (*inmins, *inmaxs);
        let size = [0, 1, 2].map(|i| f64::from(maxs[i] - mins[i]));
        let hull = choose(&*cmodel, size, |width| width <= 32.0);
        outmins.write(mins);
        outmaxs.write([0, 1, 2].map(|i| mins[i] + hull.size[2][i]));
    }
}

/// Moves a box against another one.
///
/// # Safety
///
/// `trace` must be writable, the points readable, and `boxtexture` null or a texture.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_ClipTrace_Box(
    trace: *mut Trace,
    cmins: *const Vec3,
    cmaxs: *const Vec3,
    start: *const Vec3,
    mins: *const Vec3,
    maxs: *const Vec3,
    end: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
    boxsupercontents: c_int,
    boxq3surfaceflags: c_int,
    boxtexture: Surface,
) {
    // SAFETY: the caller guarantees this, and the brush refers to `faces`.
    unsafe {
        let (cmins, cmaxs, mins, maxs) = (*cmins, *cmaxs, *mins, *maxs);
        // The box that doesn't move gets larger by the size of the other, which becomes a point.
        let mut faces: [Face<Surface>; 6] = core::array::from_fn(|i| {
            let axis = i / 2;
            let mut normal = [0.0; 3];
            let dist = if i % 2 == 0 {
                normal[axis] = 1.0;
                cmaxs[axis] - mins[axis]
            } else {
                normal[axis] = -1.0;
                maxs[axis] - cmins[axis]
            };
            Face {
                texture: boxtexture,
                surface_flags: boxq3surfaceflags,
                plane: polygon::Plane { normal, dist },
            }
        });
        let brush = ColBrush {
            mins: [0.0; 3],
            maxs: [0.0; 3],
            markframe: 0,
            supercontents: boxsupercontents,
            numplanes: 6,
            planes: faces.as_mut_ptr(),
            numedgedirs: 0,
            edgedirs: null_mut(),
            numpoints: 0,
            points: null_mut(),
            numtriangles: 0,
            elements: null_mut(),
            texture: None,
            q3surfaceflags: 0,
            isaabb: 1,
            hasaabbplanes: 1,
        };
        trace.write(new_trace(
            hitsupercontentsmask,
            skipsupercontentsmask,
            skipmaterialflagsmask,
        ));
        Collision_TraceLineBrushFloat(trace, start, end, &brush, &brush);
    }
}

/// Finds out whether a point is in a box.
///
/// # Safety
///
/// `trace` must be writable, and the points readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_ClipTrace_Point(
    trace: *mut Trace,
    cmins: *const Vec3,
    cmaxs: *const Vec3,
    start: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
    boxsupercontents: c_int,
    _boxq3surfaceflags: c_int,
    _boxtexture: Surface,
) {
    let mut new = new_trace(
        hitsupercontentsmask,
        skipsupercontentsmask,
        skipmaterialflagsmask,
    );
    // SAFETY: the caller guarantees this.
    unsafe {
        if boxes_touch((*start, *start), (*cmins, *cmaxs)) {
            new.start_contents = boxsupercontents;
            let is_solid = new.stops_at(boxsupercontents, || 0);
            (new.start_solid, new.all_solid) = (is_solid, is_solid);
        }
        trace.write(new);
    }
}
