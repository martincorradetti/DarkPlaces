//! `model_t` and what it consists of, for all modules that read it.
//!
//! The fields that no Rust code uses yet are only here for their size. The oracle
//! compares the layout with what the C compiler makes of the headers.

#![allow(missing_docs, reason = "see model_shared.h and model_brush.h")]

use core::ffi::{c_char, c_int, c_uint, c_void};

use dp_geometry::bih;
use dp_geometry::polygon::{Plane, Vec3};
use dp_geometry::portals::Bounds;
use dp_model::alias::{ByteVertex, Md3Vertex};
use dp_model::materials::{Coordinates, MAX_CHANGES, MAX_FRAMES, Reflection, Rule};

/// `SUPERCONTENTS_VISBLOCKERMASK`
pub const BLOCKS_VIEW: c_int = 0x1000;
/// `MATERIALFLAGMASK_TRANSLUCENT`: water with alpha, sky, what isn't drawn, alpha tests,
/// blending, water shaders and refraction.
pub const TRANSLUCENT: c_int = 0x10 | 0x80 | 0x200 | 0x800 | 0x1000 | 0x4_0000 | 0x8_0000;

/// `mplane_t`. The type is the axis that the normal points along, or 3 and more.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MapPlane {
    pub plane: Plane<f32>,
    pub axis: c_int,
    pub signs: c_int,
}

impl MapPlane {
    /// Finds out the axis and the signs.
    #[allow(dead_code, reason = "only for the functions that load maps")]
    pub fn new(plane: Plane<f32>) -> Self {
        let mut found = dp_math::plane::Plane {
            normal: plane.normal,
            dist: plane.dist,
            ..Default::default()
        };
        found.classify();
        Self {
            plane,
            axis: found.axis,
            signs: found.signs,
        }
    }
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
    pub texture: *const Texture,
    pub light_textures: [*const c_void; 2],
    pub bounds: Bounds,
    /// Only for some formats.
    pub lightmap: *const Lightmap,
    pub effect: *const c_void,
    /// Only for curves: the first triangle of the simpler version for collisions, how many there are,
    /// and how many vertices.
    pub collision: [c_int; 3],
    /// Whether it is in the order in which a dynamic mesh is drawn.
    pub included: bool,
}

/// `msurface_lightmapinfo_t`: the light on a surface of Quake 1 or 2.
#[repr(C)]
#[derive(Debug)]
pub struct Lightmap {
    pub texinfo: *const TextureInfo,
    /// The numbers of the lights that change, up to the first 255.
    pub styles: [u8; 4],
    /// The colors for each style, row by row.
    pub samples: *const [u8; 3],
    directions: *const u8,
    stains: *const u8,
    /// The lowest texture coordinates, and how far the others are from them.
    pub texture_mins: [c_int; 2],
    pub extents: [c_int; 2],
    origin: [c_int; 2],
}

/// The start of `mtexinfo_t`: how texture coordinates follow from a position.
#[repr(C)]
#[derive(Debug)]
pub struct TextureInfo {
    pub axes: [[f32; 4]; 2],
}

/// `surfmesh_t`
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
    pub texcoords: *const [f32; 2],
    pub light_texcoords: *const [f32; 2],
    pub colors: *const [f32; 4],
    /// Four bones for each vertex, and how much each counts.
    pub skeletal: [*const [u8; 4]; 2],
    pub lightmap_offsets: *const c_int,
    pub element_buffer: Buffer,
    /// The same with 16 bits.
    pub short_elements: *const [u16; 3],
    pub short_element_buffer: Buffer,
    /// For all of a vertex in this order, except for the second part of `skeletal`.
    pub buffers: [Buffer; 8],
    // Not a `Buffer`, because C puts the next number right behind it.
    pub last_buffer: *const c_void,
    pub last_offset: c_int,
    /// Only for models that have all vertices for each frame: the number of frames, and the vertices
    /// for each in one of two formats.
    pub morph_frames: c_int,
    pub md3_vertices: *const Md3Vertex,
    pub byte_vertices: *const ByteVertex,
    /// The directions of the texture's axes for them.
    pub morph_tangents: *const [[i8; 3]; 2],
    /// The scale of `byte_vertices`, and what is added to them. If it isn't null, for each frame.
    pub morph_scales: *const [Vec3<f32>; 2],
    pub morph_scale: [Vec3<f32>; 2],
    /// The combinations of bones that vertices follow (`blendweights_t`).
    pub blend_weights: *const c_void,
    pub blend_count: c_int,
    /// The combination for each vertex, counted from the number of bones. Lower
    /// numbers are bones.
    pub blends: *const u16,
    /// Whether the vertices move.
    pub animated: bool,
    /// Only for dynamic meshes: where vertices are, see [`dp_model::dynamic`], and how many
    /// vertices and triangles there is room for.
    pub table_size: c_int,
    pub table: *const c_int,
    pub max_vertices: c_int,
    pub max_triangles: c_int,
}

#[repr(C)]
#[derive(Debug)]
pub struct Buffer {
    /// `r_meshbuffer_t`
    pub buffer: *const c_void,
    pub offset: c_int,
}

/// How long an array is, and where.
#[repr(C)]
#[derive(Debug)]
struct List {
    count: c_int,
    first: *const c_void,
}

/// `model_brush_t`
#[repr(C)]
#[derive(Debug)]
pub struct Brush {
    /// Half-Life, two formats for larger maps of Quake, Quake 2 and Quake 3. The last one is whether
    /// the sky can hide what is behind it.
    pub formats: [bool; 6],
    pub entities: *const c_char,
    pub parent: *const Model,
    /// The number of the part of a map that this is, 0 for the whole map.
    pub submodel: c_int,
    pub submodel_count: c_int,
    pub submodels: *const *const Model,
    pub plane_count: c_int,
    pub planes: *const MapPlane,
    pub node_count: c_int,
    pub nodes: *const Node,
    pub visible_leaf_count: c_int,
    pub leaf_count: c_int,
    pub leafs: *const Leaf,
    /// The numbers of the brushes in all leafs.
    pub leaf_brush_count: c_int,
    pub leaf_brushes: *const c_int,
    /// The numbers of the surfaces in all leafs.
    pub leaf_surface_count: c_int,
    pub leaf_surfaces: *const c_int,
    pub portal_count: c_int,
    pub portals: *const Portal,
    pub portal_point_count: c_int,
    pub portal_points: *const Vec3<f32>,
    pub brush_count: c_int,
    pub brushes: *const MapBrush,
    pub side_count: c_int,
    pub sides: *const MapSide,
    /// For each cluster of leafs, which others may be visible from there, one bit for each.
    pub cluster_count: c_int,
    /// How many bytes that is for one cluster.
    pub cluster_size: c_int,
    pub clusters: *const u8,
    // Always 0.
    collision_counts: [c_int; 2],
    /// A simpler version of curved surfaces, for collisions.
    pub collision_vertices: *const Vec3<f32>,
    pub collision_elements: *const [c_int; 3],
    shadow_mesh: *const c_void,
    /// For the physics engine (`shadowmesh_t`).
    pub collision_mesh: *const c_void,
    // All functions can be null.
    /// Convert contents from the numbers of the format, and to them.
    pub contents_functions: [*const c_void; 2],
    pub visibility_functions: [*const c_void; 6],
    pub light_function: *const c_void,
    /// Moves a point away from walls.
    pub find_free_place: Option<FindFreePlace>,
    pub find_leaf: *const c_void,
    pub ambient_function: *const c_void,
    /// Only for maps that know a few sizes of boxes.
    pub round_up_box: Option<RoundUpBox>,
    pub sight_function: *const c_void,
    pub sky: [u8; 128],
    sky_skins: [*const SkinFrame; 2],
    /// Whether water can be transparent.
    pub water_alpha: bool,
    pub checksums: [c_uint; 2],
}

/// `hull_t`: a tree for boxes of one size.
#[repr(C)]
#[derive(Debug)]
pub struct Hull {
    /// `mclipnode_t`
    pub nodes: *const c_void,
    pub planes: *const MapPlane,
    /// The node at the top. For the first hull, this is one of the nodes that are drawn.
    pub first_node: c_int,
    pub last_node: c_int,
    /// The box, as its lowest and highest corner and its size.
    pub size: [Vec3<f32>; 3],
}

/// `model_brushq1_t`. The other formats use the first hull, too.
#[repr(C)]
#[derive(Debug)]
pub struct Quake1 {
    submodels: *const c_void,
    /// What is only needed to load it.
    parts: [List; 5],
    pub hulls: [Hull; 16],
    compressed_clusters: List,
    // Always 0.
    light_data_size: c_int,
    /// The colors of all lightmaps.
    pub light_data: *const u8,
    light_directions: *const u8,
    light_styles: List,
    light_updates: *const u8,
    first_render: bool,
}

/// `model_brushq3_t`
#[repr(C)]
#[derive(Debug)]
pub struct Quake3 {
    pub model_count: c_int,
    pub models: *const MapPart,
    // Only used by the C version while it loads a map.
    vertex_count: c_int,
    vertices: [*const f32; 5],
    triangles: List,
    pub effect_count: c_int,
    pub effects: *const Effect,
    /// How many there are in the file, and how many textures they became.
    pub lightmap_count: c_int,
    pub light_texture_count: c_int,
    /// The binary logarithms of the numbers of columns and rows in a texture, and by how much the
    /// number of a lightmap is shifted for the number of its texture.
    pub lightmap_powers: [c_int; 3],
    lightmap_merge: c_int,
    /// The textures with colors, and those with directions of the light (`rtexture_t`).
    pub lightmaps: [*const *const c_void; 2],
    /// The light at any place (`q3dlightgrid_t`).
    pub light_count: c_int,
    pub light_samples: *const c_void,
    /// The distance between samples, and how many there are for a unit.
    pub light_cell: [Vec3<f32>; 2],
    /// The lowest and the highest places in the grid.
    pub light_bounds: [[c_int; 3]; 2],
    /// How many samples there are along each axis.
    pub light_size: [c_int; 3],
    /// From a position to the place in this grid.
    pub light_place: [[f32; 4]; 4],
    // The same samples as a texture.
    pub light_texture_size: [c_int; 3],
    pub light_texture_place: [[f32; 4]; 4],
    pub light_texture: *const c_void,
    /// Whether every second lightmap has directions, and whether they are relative to the model.
    pub direction_maps: [bool; 2],
    pub lightmap_size: c_int,
}

/// `q3dmodel_t`: the world, or a part of a map that can move.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MapPart {
    pub bounds: Bounds,
    /// The first surface, and how many there are.
    pub surfaces: [c_int; 2],
    /// The same for brushes.
    pub brushes: [c_int; 2],
}

/// `q3deffect_t`
#[repr(C)]
#[derive(Debug)]
pub struct Effect {
    pub name: [c_char; 64],
    pub brush: c_int,
    pub unknown: c_int,
}

/// `q3mbrushside_t`
#[repr(C)]
#[derive(Debug)]
pub struct MapSide {
    pub plane: *const MapPlane,
    pub texture: *const Texture,
}

/// `q3mbrush_t`
#[repr(C)]
#[derive(Debug)]
pub struct MapBrush {
    /// `colbrushf_t`
    pub brush: *const c_void,
    pub side_count: c_int,
    pub sides: *const MapSide,
    pub texture: *const Texture,
}

/// `bih_t`
#[repr(C)]
#[derive(Debug)]
pub struct Bih {
    pub leaf_count: c_int,
    pub leafs: *const bih::Leaf,
    pub node_count: c_int,
    pub nodes: *const bih::Node,
    pub root: c_int,
    pub bounds: Bounds,
    /// Only for `BIH_Build`.
    pub max_nodes: c_int,
    /// `biherror_t`
    pub error: c_int,
    pub scratch: [*const c_int; 2],
}

/// `aliasbone_t`
#[repr(C)]
#[derive(Debug)]
pub struct Bone {
    pub name: [c_char; 64],
    pub flags: c_int,
    /// Negative if there is none.
    pub parent: c_int,
}

/// `aliastag_t`: a place where something can be attached.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Tag {
    pub name: [c_char; 64],
    /// The directions of its axes, and the origin.
    pub transform: [Vec3<f32>; 4],
}

/// Has the model, the mixture of frames, the skeleton, and where to write positions, normals and the
/// directions of the texture's axes. What isn't needed is null.
pub type Animate = unsafe extern "C" fn(
    *const Model,
    *const c_void,
    *const c_void,
    *mut Vec3<f32>,
    *mut Vec3<f32>,
    *mut Vec3<f32>,
    *mut Vec3<f32>,
);

// For all of these except the first: the model, the mixture of frames, the skeleton, the trace, where
// it goes, and the contents that are solid, contents to skip, and materials to skip.

/// Has the entity (`entity_render_t`).
pub type Draw = unsafe extern "C" fn(*mut c_void);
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

/// Has the point, where to write the new one, and how far that has to be from walls.
pub type FindFreePlace = unsafe extern "C" fn(*mut Model, *const Vec3<f32>, *mut Vec3<f32>, f32);
/// Has the lowest and highest corner of a box, and where to write those of the next size.
pub type RoundUpBox = unsafe extern "C" fn(
    *mut Model,
    *const Vec3<f32>,
    *const Vec3<f32>,
    *mut Vec3<f32>,
    *mut Vec3<f32>,
);

/// `texture_t`, a material and what is drawn with it now.
#[repr(C)]
#[derive(Debug)]
pub struct Texture {
    /// Ends with a zero.
    pub name: [u8; 64],
    size: [c_uint; 2],
    /// `MATERIALFLAG_` bits.
    pub base_material: c_int,
    /// The same, which can change each time a model is drawn.
    pub material: c_int,
    pub base_alpha: f32,
    pub polygon_offsets: [f32; 2],
    pub skin: *const SkinFrame,
    /// Of the layer behind.
    pub background_skin: *const SkinFrame,
    animation_counts: [c_int; 2],
    animation_frames: [[*const Texture; 10]; 2],
    animated: c_int,
    last_frame: c_int,
    last_entity: *const c_void,
    alpha: f32,
    blend: [c_int; 2],
    /// The one that is shown now, if it is animated.
    pub current: *const Texture,
    matrices: [[f32; 16]; 2],
    /// How vertices move.
    pub deforms: [Rule<3>; 4],
    /// All layers, the one that is for the material, and the one behind it.
    pub passes: [*mut Pass; 8],
    pub pass: *const Pass,
    pub background_pass: *const Pass,
    /// The first layer before the others, the end of those, and the same for the layers after them.
    pub pass_ranges: [u8; 4],
    color_mapped: bool,
    textures: [*const c_void; 8],
    pub reflection_cube: *const c_void,
    background_textures: [*const c_void; 4],
    specular_power: f32,
    glow_color: [f32; 3],
    /// Light from everywhere, light from a direction, that direction in two ways, and what
    /// is reflected of it.
    pub ambient_light: [f32; 3],
    pub diffuse_light: [f32; 3],
    light_directions: [[f32; 3]; 2],
    pub specular_light: [f32; 3],
    colors: [[f32; 3]; 7],
    /// How it is blended, if the material says so.
    pub custom_blend: [c_int; 2],
    pub surface_flags: c_int,
    pub contents: c_int,
    quake2: [c_int; 2],
    pub quake2_contents: c_int,
    sky: *const Texture,
    pub reflection: Reflection,
    pub refractive_index: f32,
    camera: c_int,
    /// `dpoffsetmapping_technique_t`
    pub offset_mapping: c_int,
    pub offset_scale: f32,
    pub offset_bias: f32,
    /// `dptransparentsortcategory_t`
    pub transparent_sort: c_int,
    pub specular_scale: f32,
    pub specular_power_scale: f32,
    pub ambient: f32,
    /// How a dynamic mesh asked for it: `DRAWFLAG_`, `TEXF_` and `MATERIALFLAG_` bits.
    pub hints: [c_int; 3],
}

/// `texture_shaderpass_t`, a layer of a material with its textures.
#[repr(C)]
#[derive(Debug)]
pub struct Pass {
    pub alpha_test: bool,
    pub frame_rate: f32,
    pub frame_count: c_int,
    /// The textures.
    pub skins: [*const SkinFrame; MAX_FRAMES],
    pub blend: [c_int; 2],
    pub color: Rule<3>,
    pub opacity: Rule<1>,
    pub coordinates: Coordinates,
    pub changes: [Rule<6>; MAX_CHANGES],
}

/// The start of `skinframe_t`, the images for a material.
#[repr(C)]
#[derive(Debug)]
pub struct SkinFrame {
    parts: [*const c_void; 2],
    /// The picture without clothes and glow.
    pub base: *const c_void,
    more_parts: [*const c_void; 7],
    next: *const SkinFrame,
    name: [c_char; 128],
    flags: c_int,
    compared: [c_int; 3],
    sequence: c_uint,
    /// Whether parts of it are transparent.
    pub has_alpha: bool,
}

/// `animscene_t`, an animation.
#[repr(C)]
#[derive(Debug)]
pub struct Scene {
    pub name: [c_char; 32],
    pub first_frame: c_int,
    pub frame_count: c_int,
    pub loops: c_int,
    /// Frames per second.
    pub frame_rate: f32,
}

/// `mspriteframe_t`: how far a picture goes from the place of its sprite.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SpriteFrame {
    pub up: f32,
    /// Usually negative, and so is `left`.
    pub down: f32,
    pub left: f32,
    pub right: f32,
}

/// `model_t`
#[repr(C)]
#[derive(Debug)]
pub struct Model {
    pub name: [c_char; 128],
    loaded: bool,
    used: bool,
    crc: c_uint,
    /// `modtype_t`
    pub kind: c_int,
    /// The memory pool for everything that belongs to it.
    pub pool: *mut c_void,
    /// The pool for its textures.
    pub texture_pool: *mut c_void,
    /// `EF_` bits: how it looks.
    pub effects: c_uint,
    pub frame_count: c_int,
    pub skin_count: c_int,
    /// `synctype_t`
    pub sync: c_int,
    /// Without a rotation, with one around the vertical axis, and with any.
    pub bounds: [Bounds; 3],
    pub radius: f32,
    pub radius_squared: f32,
    pub skin_scenes: *const Scene,
    pub scenes: *const Scene,
    /// Which of the sorted surfaces belong to it.
    pub submodel_surfaces: [c_int; 2],
    pub sorted_surfaces: *const c_int,
    /// Which of the brushes belong to it.
    pub first_brush: c_int,
    pub brush_count: c_int,
    pub collision_tree: Bih,
    pub render_tree: Bih,
    /// Places where something can be attached, for each frame.
    pub tag_count: c_int,
    pub tag_frames: c_int,
    pub tags: *const Tag,
    pub bone_count: c_int,
    pub bones: *const Bone,
    pub pose_scale: f32,
    pub pose_scale_inverse: f32,
    pub pose_count: c_int,
    pub poses: *const [i16; 7],
    pub base_pose_inverse: *const [[f32; 4]; 3],
    pub texture_count: c_int,
    pub max_textures: c_int,
    pub textures_per_skin: c_int,
    pub texture_list: *const Texture,
    wants_normals: bool,
    wants_tangents: bool,
    pub surface_count: c_int,
    pub max_surfaces: c_int,
    pub surfaces: *const Surface,
    lightmap_info: *const c_void,
    pub mesh: Mesh,
    pub data_type: *const c_char,
    // All functions can be null.
    /// Moves the vertices.
    pub animate: Option<Animate>,
    /// Draws the sky, and what water reflects.
    pub draw_background: [Option<Draw>; 2],
    /// Draws the model.
    pub draw: Option<Draw>,
    /// Draws only how far away it is.
    pub draw_depth: Option<Draw>,
    /// Draws lines for tests.
    pub draw_debug: Option<Draw>,
    /// Draws what later steps need to calculate light.
    pub draw_prepass: Option<Draw>,
    /// Prepare and draw what throws a shadow.
    pub shadow_functions: [*const c_void; 2],
    pub light_info_function: *const c_void,
    /// Draws the light of a lamp on the model.
    pub draw_light: *const c_void,
    /// Traces with a box.
    pub trace_box: Option<TraceBox>,
    /// Traces with a brush, for models that are rotated.
    pub trace_brush: Option<TraceBrush>,
    /// Traces without a volume.
    pub trace_line: Option<TraceLine>,
    /// Finds out what is at a point.
    pub trace_point: Option<TracePoint>,
    pub point_contents: *const c_void,
    /// The same as `trace_line`, but against what is visible.
    pub trace_visible: Option<TraceLine>,
    /// `SPR_` in `spritegn.h`: how a sprite is turned to the viewer.
    pub sprite_type: c_int,
    pub sprite_frames: *const SpriteFrame,
    pub brush: Brush,
    pub quake1: Quake1,
    pub quake3: Quake3,
    /// Whether sounds come from its center.
    pub centered_sounds: c_int,
    /// Whether it has light of its own.
    pub lit: bool,
    pub lightmap_scale: f32,
    /// Whether to jump from one frame to the next.
    pub no_blending: bool,
}
