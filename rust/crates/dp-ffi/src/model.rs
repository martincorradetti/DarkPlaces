//! `model_t` and what it consists of, for all modules that read it.
//!
//! The fields that no Rust code uses yet are only here for their size. The oracle
//! compares the layout with what the C compiler makes of the headers.

#![allow(missing_docs, reason = "see model_shared.h and model_brush.h")]

use core::ffi::{c_char, c_int, c_uint, c_void};

use dp_geometry::polygon::{Plane, Vec3};
use dp_geometry::portals::Bounds;

/// `mplane_t`. The type is the axis that the normal points along, or 3 and more.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MapPlane {
    pub plane: Plane<f32>,
    pub axis: c_int,
    pub signs: c_int,
}

/// The common start of `mnode_t` and `mleaf_t`. Leafs have no plane.
#[repr(C)]
#[derive(Debug)]
pub struct Place {
    pub plane: *const MapPlane,
    pub parent: *const Node,
    pub portals: *const Portal,
    pub bounds: Bounds,
}

/// `mnode_t`. A child without a plane is a [`Leaf`].
#[repr(C)]
#[derive(Debug)]
pub struct Node {
    pub place: Place,
    pub contents: c_int,
    pub children: [*const Node; 2],
    pub first_surface: c_uint,
    pub surface_count: c_uint,
}

/// `mleaf_t`
#[repr(C)]
#[derive(Debug)]
pub struct Leaf {
    pub place: Place,
    pub contents: c_int,
    /// Which bit of the visibility data belongs to it, or -1 if it isn't part of
    /// the map.
    pub cluster: c_int,
    pub area: c_int,
    pub has_collision_surfaces: c_int,
    pub surface_count: c_int,
    pub surfaces: *const c_int,
    pub brush_count: c_int,
    pub brushes: *const c_int,
    pub ambient_sounds: [u8; 4],
    pub native_contents: c_int,
    pub portal_mark: c_int,
}

/// `mportal_t`
#[repr(C)]
#[derive(Debug)]
pub struct Portal {
    pub next: *const Portal,
    pub from: *const Leaf,
    pub to: *const Leaf,
    pub point_count: c_int,
    pub points: *const Vec3<f32>,
    pub bounds: Bounds,
    pub plane: MapPlane,
    pub trace_time: f64,
}

/// `msurface_t`
#[repr(C)]
#[derive(Debug)]
pub struct Surface {
    pub triangle_count: c_int,
    pub first_triangle: c_int,
    pub vertex_count: c_int,
    pub first_vertex: c_int,
    pub textures: [*const c_void; 3],
    pub bounds: Bounds,
    pub lightmap: *const c_void,
    pub effect: *const c_void,
    pub collision: [c_int; 3],
    pub included: bool,
}

/// The start of `surfmesh_t`.
#[repr(C)]
#[derive(Debug)]
pub struct Mesh {
    pub triangle_count: c_int,
    pub elements: *const [c_int; 3],
    pub vertex_count: c_int,
    pub vertices: *const Vec3<f32>,
    /// The directions of the texture's axes.
    pub tangents: [*const Vec3<f32>; 2],
    pub normals: *const Vec3<f32>,
    attributes: [*const f32; 3],
    skeletal: [*const u8; 2],
    lightmap_offsets: *const c_int,
    element_buffer: Buffer,
    short_elements: *const u16,
    short_element_buffer: Buffer,
    buffers: [Buffer; 8],
    // Not a `Buffer`, because C puts the next number right behind it.
    last_buffer: *const c_void,
    last_offset: c_int,
    morph_frames: c_int,
    morphs: [*const c_void; 4],
    morph_scale: [Vec3<f32>; 2],
    /// The combinations of bones that vertices follow (`blendweights_t`).
    pub blend_weights: *const c_void,
    pub blend_count: c_int,
    /// The combination for each vertex, counted from the number of bones. Lower
    /// numbers are bones.
    pub blends: *const u16,
    animated: bool,
    hash_size: c_int,
    hash: *const c_int,
    max_vertices: c_int,
    max_triangles: c_int,
}

#[repr(C)]
#[derive(Debug)]
struct Buffer {
    buffer: *const c_void,
    offset: c_int,
}

/// The start of `model_brush_t`.
#[repr(C)]
#[derive(Debug)]
pub struct Brush {
    formats: [bool; 6],
    entities: *const c_char,
    parent: *const Model,
    submodel: c_int,
    submodel_count: c_int,
    submodels: *const *const Model,
    plane_count: c_int,
    planes: *const MapPlane,
    pub node_count: c_int,
    pub nodes: *const Node,
    pub visible_leaf_count: c_int,
    pub leaf_count: c_int,
    pub leafs: *const Leaf,
}

/// `bih_t`
#[repr(C)]
#[derive(Debug)]
struct Bih {
    leaf_count: c_int,
    leafs: *const c_void,
    node_count: c_int,
    nodes: *const c_void,
    root: c_int,
    bounds: Bounds,
    max_nodes: c_int,
    error: c_int,
    scratch: [*const c_int; 2],
}

/// `aliasbone_t`
#[repr(C)]
#[derive(Debug)]
pub struct Bone {
    name: [c_char; 64],
    flags: c_int,
    /// Negative if there is none.
    pub parent: c_int,
}

// For all of these: the model, the mixture of frames, the skeleton, the trace, where
// it goes, and the contents that are solid, contents to skip, and materials to skip.

/// Has the start, the box as its lowest and highest corner, and the end.
pub type TraceBox = unsafe extern "C" fn(
    *mut Model,
    *const c_void,
    *const c_void,
    *mut c_void,
    *const Vec3<f32>,
    *const Vec3<f32>,
    *const Vec3<f32>,
    *const Vec3<f32>,
    c_int,
    c_int,
    c_int,
);
/// Has the brush (`colbrushf_t`) at the start and at the end.
pub type TraceBrush = unsafe extern "C" fn(
    *mut Model,
    *const c_void,
    *const c_void,
    *mut c_void,
    *mut c_void,
    *mut c_void,
    c_int,
    c_int,
    c_int,
);
/// Has the start and the end.
pub type TraceLine = unsafe extern "C" fn(
    *mut Model,
    *const c_void,
    *const c_void,
    *mut c_void,
    *const Vec3<f32>,
    *const Vec3<f32>,
    c_int,
    c_int,
    c_int,
);
/// Has the point.
pub type TracePoint = unsafe extern "C" fn(
    *mut Model,
    *const c_void,
    *const c_void,
    *mut c_void,
    *const Vec3<f32>,
    c_int,
    c_int,
    c_int,
);

/// The start of `texture_t`.
#[repr(C)]
#[derive(Debug)]
pub struct Texture {
    name: [c_char; 64],
    size: [c_uint; 2],
    base_material: c_int,
    /// `MATERIALFLAG_` bits, which can change each time a model is drawn.
    pub material: c_int,
}

/// `animscene_t`, an animation.
#[repr(C)]
#[derive(Debug)]
pub struct Scene {
    name: [c_char; 32],
    first_frame: c_int,
    pub frame_count: c_int,
    loops: c_int,
    /// Frames per second.
    pub frame_rate: f32,
}

/// The start of `model_t`.
#[repr(C)]
#[derive(Debug)]
pub struct Model {
    name: [c_char; 128],
    loaded: bool,
    used: bool,
    crc: c_uint,
    kind: c_int,
    pool: *const c_void,
    textures: *const c_void,
    effects: c_uint,
    pub frame_count: c_int,
    skin_count: c_int,
    sync: c_int,
    bounds: [Bounds; 3],
    radius: f32,
    radius_squared: f32,
    skin_scenes: *const c_void,
    pub scenes: *const Scene,
    submodel_surfaces: [c_int; 2],
    sorted_surfaces: *const c_int,
    first_brush: c_int,
    brush_count: c_int,
    collision_tree: Bih,
    render_tree: Bih,
    tag_count: c_int,
    tag_frames: c_int,
    tags: *const c_void,
    pub bone_count: c_int,
    pub bones: *const Bone,
    pub pose_scale: f32,
    pose_scale_inverse: f32,
    pub pose_count: c_int,
    pub poses: *const [i16; 7],
    pub base_pose_inverse: *const [[f32; 4]; 3],
    texture_count: c_int,
    max_textures: c_int,
    textures_per_skin: c_int,
    texture_list: *const c_void,
    wants_normals: bool,
    wants_tangents: bool,
    pub surface_count: c_int,
    max_surfaces: c_int,
    pub surfaces: *const Surface,
    lightmap_info: *const c_void,
    pub mesh: Mesh,
    data_type: *const c_char,
    /// All functions can be null.
    draw_functions: [*const c_void; 11],
    /// Traces with a box.
    pub trace_box: Option<TraceBox>,
    /// Traces with a brush, for models that are rotated.
    pub trace_brush: Option<TraceBrush>,
    /// Traces without a volume.
    pub trace_line: Option<TraceLine>,
    /// Finds out what is at a point.
    pub trace_point: Option<TracePoint>,
    point_contents: *const c_void,
    /// The same as `trace_line`, but against what is visible.
    pub trace_visible: Option<TraceLine>,
    sprite_type: c_int,
    sprite_frames: *const c_void,
    pub brush: Brush,
}
