//! The surfaces of a map, some of which are curved.
//!
//! Curves become triangles, so first [`Faces::plan`] finds out how many vertices and triangles there
//! are, and then [`Faces::build`] writes them.

use dp_geometry::patch::{
    ControlGrid, Tessellation, grid_triangles, match_tessellation, tessellate, tessellated_size,
};
use dp_geometry::portals::Bounds;
use dp_math::vector::Vec3;

use super::{Counts, Lump, MapFile, size_problem};
use crate::alias::{Problem, fixed};
use crate::triangles::{Triangle, has_area, snap};

/// What a face is.
const FLAT: i32 = 1;
const PATCH: i32 = 2;
const MESH: i32 = 3;
const FLARE: i32 = 4;

/// The vertices of all faces in the file. All lists have the same length.
#[derive(Clone, Debug, Default)]
pub struct Vertices {
    /// Where they are.
    pub positions: Vec<Vec3>,
    /// Their normals.
    pub normals: Vec<Vec3>,
    /// Where they are in the texture.
    pub texcoords: Vec<[f32; 2]>,
    /// Where they are in the lightmap.
    pub light_texcoords: Vec<[f32; 2]>,
    /// Their colors.
    pub colors: Vec<[f32; 4]>,
    /// Whether any of them isn't white.
    pub is_lit: bool,
}

/// How exact curves are.
#[derive(Clone, Copy, Debug)]
pub struct Quality {
    /// How far away the triangles can be from the curve.
    pub tolerance: f32,
    /// The lowest and the highest number of parts.
    pub parts: [i32; 2],
}

impl Quality {
    fn choose(&self, grid: &ControlGrid) -> Tessellation {
        let limit = |parts: i32| {
            let [least, most] = self.parts;
            // Not `clamp`, because the settings can be the wrong way around.
            let parts = if parts >= least {
                parts.min(most)
            } else {
                least
            };
            parts.clamp(0, 1024)
        };
        Tessellation {
            x: limit(grid.tessellation_x(self.tolerance)),
            y: limit(grid.tessellation_y(self.tolerance)),
        }
    }
}

/// What faces can refer to, and settings for curves.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// How many effects there are.
    pub effects: usize,
    /// How many lightmaps there are. `None` on a server without a client.
    pub lightmaps: Option<usize>,
    /// For curves that things collide with.
    pub collision: Quality,
    /// For curves that are drawn.
    pub visual: Quality,
    /// Curves need fewer control points than this.
    pub max_points: i32,
}

/// Who sees a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Everybody.
    All,
    /// Those who look for mistakes.
    Developer,
    /// Those who want to know everything.
    Extra,
}

/// A message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// Who sees it.
    pub level: Level,
    /// The text.
    pub before: String,
    /// The texture whose name follows, and the text after that.
    pub texture: Option<(usize, String)>,
}

impl Note {
    fn new(level: Level, text: impl Into<String>) -> Self {
        Self {
            level,
            before: format!("Mod_Q3BSP_LoadFaces: {}", text.into()),
            texture: None,
        }
    }

    fn about(level: Level, face: usize, texture: usize, after: impl Into<String>) -> Self {
        Self {
            texture: Some((texture, format!("\"): {}\n", after.into()))),
            ..Self::new(level, format!("face #{face} (texture \""))
        }
    }
}

/// Gets messages.
type Tell<'a> = &'a mut dyn FnMut(Note);

/// A curved surface.
#[derive(Clone, Copy, Debug)]
pub struct Patch {
    /// How many control points it has along both axes.
    size: [usize; 2],
    /// The box for its group. All curves of a group must fit together.
    group: [f32; 6],
    /// How fine it is for collisions, and when it is drawn.
    levels: [Tessellation; 2],
}

impl Patch {
    /// How many points it has with this level.
    fn grid(&self, level: usize) -> [usize; 2] {
        let Tessellation { x, y } = self.levels[level];
        let [width, height] = self.size;
        [
            tessellated_size(width, x as usize),
            tessellated_size(height, y as usize),
        ]
    }

    /// How many vertices and triangles these are.
    fn counts(&self, level: usize) -> [usize; 2] {
        let [width, height] = self.grid(level);
        [
            width.saturating_mul(height),
            (width - 1).saturating_mul(height - 1).saturating_mul(2),
        ]
    }

    /// Calculates the points. `output` must have as many as there are.
    fn tessellate<const N: usize>(
        &self,
        level: usize,
        input: &[[f32; N]],
        output: &mut [[f32; N]],
    ) {
        let Tessellation { x, y } = self.levels[level];
        tessellate(
            self.size.into(),
            (x as usize, y as usize),
            |i| input[i],
            |i, point| output[i] = point,
        );
    }
}

/// A place in the map for curves.
const COLLISION: usize = 0;
const VISUAL: usize = 1;

/// What is known of a face before it is built.
#[derive(Clone, Copy, Debug, Default)]
pub struct Placed {
    /// The number of its texture, unless the face is damaged.
    pub texture: Option<usize>,
    /// The number of its effect.
    pub effect: Option<usize>,
    /// Whether the lightmap was read, and its number.
    pub lightmap: Option<Option<usize>>,
    kind: i32,
    /// The first vertex and the first element in the file.
    first: [usize; 2],
    vertex_count: usize,
    triangle_count: usize,
    patch: Option<Patch>,
}

/// A surface that was built.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Surface {
    /// The first vertex, and how many there are.
    pub vertices: [i32; 2],
    /// The first triangle, and how many there are.
    pub triangles: [i32; 2],
    /// The first triangle for collisions, how many there are, and how many vertices.
    pub collision: [i32; 3],
    /// The box around it.
    pub bounds: [Vec3; 2],
}

/// Where to write the vertices and triangles of all surfaces.
#[derive(Debug)]
#[expect(missing_docs, reason = "as in `Vertices`")]
pub struct MeshParts<'a> {
    pub positions: &'a mut [Vec3],
    pub normals: &'a mut [Vec3],
    pub texcoords: &'a mut [[f32; 2]],
    pub light_texcoords: &'a mut [[f32; 2]],
    pub colors: &'a mut [[f32; 4]],
    pub triangles: &'a mut [Triangle],
    /// The simpler version of curves.
    pub collision_positions: &'a mut [Vec3],
    pub collision_triangles: &'a mut [Triangle],
}

/// All faces of a map.
#[derive(Debug)]
pub struct Faces<'a> {
    vertices: &'a Vertices,
    elements: &'a [i32],
    /// What is known of each.
    pub faces: Vec<Placed>,
    /// How many vertices and triangles there are.
    pub visual: [usize; 2],
    /// How many there are for collisions.
    pub collision: [usize; 2],
}

/// The record of a face.
#[derive(Clone, Copy)]
struct Record {
    texture: i32,
    effect: i32,
    kind: i32,
    vertices: [i32; 2],
    elements: [i32; 2],
    lightmap: i32,
    group: [f32; 6],
    size: [i32; 2],
}

impl MapFile<'_> {
    fn faces(&self) -> Result<impl ExactSizeIterator<Item = Record>, Problem> {
        let table = self.table::<104>(Lump::Faces, size_problem!("Faces"))?;
        Ok(table.iter().map(|record| Record {
            texture: record.int(0),
            effect: record.int(4),
            kind: record.int(8),
            vertices: [record.int(12), record.int(16)],
            elements: [record.int(20), record.int(24)],
            lightmap: record.int(28),
            group: record.floats(60),
            size: [record.int(96), record.int(100)],
        }))
    }

    /// The numbers of the lightmaps of all faces.
    pub fn used_lightmaps(&self) -> impl Iterator<Item = i32> {
        let data = self.lump(Lump::Faces);
        let records = data.chunks_exact(104);
        records.map(|face| i32::from_le_bytes([face[28], face[29], face[30], face[31]]))
    }
}

/// Reads a face. If only a part of it is right, the rest is as if there was nothing.
fn place(
    record: Record,
    i: usize,
    (counts, limits): (&Counts, &Limits),
    (vertices, elements): (&Vertices, &[i32]),
    tell: Tell,
) -> Placed {
    let mut face = Placed::default();
    if ![FLAT, PATCH, MESH, FLARE].contains(&record.kind) {
        let text = format!("face #{i}: unknown face type {}\n", record.kind);
        tell(Note::new(Level::Developer, text));
        return face;
    }
    let texture = usize::try_from(record.texture).ok();
    let Some(texture) = texture.filter(|&i| i < counts.textures) else {
        let (number, count) = (record.texture, counts.textures);
        let text = format!("face #{i}: invalid textureindex {number} ({count} textures)\n");
        tell(Note::new(Level::Developer, text));
        return face;
    };
    let about = |level, text: String| Note::about(level, i, texture, text);
    face.texture = Some(texture);
    face.effect = usize::try_from(record.effect).ok();
    if record.effect < -1 || face.effect.is_some_and(|i| i >= limits.effects) {
        let text = format!(
            "invalid effectindex {} ({} effects)",
            record.effect, limits.effects
        );
        tell(about(Level::Extra, text));
        face.effect = None;
    }
    if let Some(count) = limits.lightmaps {
        let lightmap = usize::try_from(record.lightmap).ok();
        if count != 0 && lightmap.is_some_and(|i| i >= count) {
            let text = format!(
                "invalid lightmapindex {} ({count} lightmaps)",
                record.lightmap
            );
            tell(about(Level::All, text));
        }
        face.lightmap = Some(lightmap.filter(|&i| i < count));
    }

    // Finds a part of a list. The number of values in the message is for the whole list.
    let part = |[first, count]: [i32; 2], len: usize| {
        let first = usize::try_from(first).ok()?;
        let count = usize::try_from(count).ok()?;
        (first + count <= len).then_some((first, count))
    };
    let end = |[first, count]: [i32; 2]| i64::from(first) + i64::from(count);
    if record.elements[1] % 3 != 0 {
        let text = format!("numelements {} is not a multiple of 3", record.elements[1]);
        tell(about(Level::All, text));
        return face;
    }
    let count = vertices.positions.len();
    let Some((first_vertex, vertex_count)) = part(record.vertices, count) else {
        let (first, end) = (record.vertices[0], end(record.vertices));
        let text = format!("invalid vertex range {first} : {end} ({count} vertices)");
        tell(about(Level::All, text));
        return face;
    };
    let Some((first_element, element_count)) = part(record.elements, elements.len()) else {
        let (first, end, count) = (record.elements[0], end(record.elements), elements.len());
        let text = format!("invalid element range {first} : {end} ({count} elements)");
        tell(about(Level::All, text));
        return face;
    };
    if record.kind == FLARE {
        tell(about(
            Level::Extra,
            "Q3FACETYPE_FLARE not supported (yet)".into(),
        ));
        return face;
    }
    if record.kind == PATCH {
        let [width, height] = record.size;
        let points = &vertices.positions[first_vertex..first_vertex + vertex_count];
        let size = [width, height].map(|x| usize::try_from(x).ok().filter(|&x| x >= 3));
        let grid = size[0].zip(size[1]).filter(|&(width, height)| {
            width.checked_mul(height) == Some(points.len())
                && (points.len() as i64) < i64::from(limits.max_points)
        });
        let grid = grid.and_then(|(width, height)| {
            // Only for odd sizes.
            let grid = ControlGrid::new(points.as_flattened(), width, height, 3)?;
            Some(([width, height], grid))
        });
        let Some((size, grid)) = grid else {
            tell(about(
                Level::All,
                format!("invalid patchsize {width}x{height}"),
            ));
            return face;
        };
        face.patch = Some(Patch {
            size,
            group: record.group,
            levels: [limits.collision.choose(&grid), limits.visual.choose(&grid)],
        });
    }
    face.kind = record.kind;
    face.first = [first_vertex, first_element];
    face.vertex_count = vertex_count;
    // Triangles need vertices.
    face.triangle_count = if vertex_count < 3 {
        0
    } else {
        element_count / 3
    };
    face
}

/// Makes curves that touch equally fine, so that there are no gaps.
fn close_gaps(faces: &mut [Placed], vertices: &Vertices) {
    let mut patches: Vec<(&mut Patch, ControlGrid)> = Vec::new();
    for face in faces {
        if let Some(patch) = &mut face.patch {
            let points = &vertices.positions[face.first[0]..][..face.vertex_count];
            let [width, height] = patch.size;
            if let Some(grid) = ControlGrid::new(points.as_flattened(), width, height, 3) {
                patches.push((patch, grid));
            }
        }
    }
    loop {
        let mut changed = false;
        for i in 0..patches.len() {
            let (before, after) = patches.split_at_mut(i + 1);
            let (first, first_grid) = &mut before[i];
            for (second, second_grid) in after {
                if first.group == second.group {
                    changed |= match_tessellation(
                        first_grid,
                        &mut first.levels,
                        second_grid,
                        &mut second.levels,
                    );
                }
            }
        }
        if !changed {
            return;
        }
    }
}

impl<'a> Faces<'a> {
    /// Reads all faces, and finds out how much space they need.
    pub fn plan(
        file: &MapFile,
        counts: &Counts,
        limits: &Limits,
        (vertices, elements): (&'a Vertices, &'a [i32]),
        tell: Tell,
    ) -> Result<Self, Problem> {
        let faces = file.faces()?.enumerate().map(|(i, record)| {
            let (of, data) = ((counts, limits), (vertices, elements));
            place(record, i, of, data, tell)
        });
        let mut faces: Vec<_> = faces.collect();
        close_gaps(&mut faces, vertices);
        let mut visual = [0_usize; 2];
        let mut collision = [0_usize; 2];
        let add = |sum: &mut [usize; 2], counts: [usize; 2]| {
            for (sum, count) in sum.iter_mut().zip(counts) {
                *sum = sum.saturating_add(count);
            }
        };
        for face in &mut faces {
            if let Some(patch) = &face.patch {
                // The engine has always made space for the points of the curve, too, which stays
                // empty.
                add(&mut visual, [face.vertex_count, face.triangle_count]);
                [face.vertex_count, face.triangle_count] = patch.counts(VISUAL);
                add(&mut collision, patch.counts(COLLISION));
            }
            add(&mut visual, [face.vertex_count, face.triangle_count]);
        }
        // The size of each block in bytes is counted with 32 bits. In the mesh, a vertex has 80 bytes
        // and a triangle 18. For collisions, both have 12.
        let is_too_large = |[vertices, triangles]: [usize; 2], sizes: [usize; 2]| {
            let bytes = vertices
                .saturating_mul(sizes[0])
                .saturating_add(triangles.saturating_mul(sizes[1]));
            bytes > i32::MAX as usize
        };
        if is_too_large(visual, [80, 18]) || is_too_large(collision, [12, 12]) {
            return Err(Problem::damaged());
        }
        Ok(Self {
            vertices,
            elements,
            faces,
            visual,
            collision,
        })
    }

    /// Writes all vertices and triangles, for which there must be the space that [`plan`](Self::plan)
    /// found out. `scale` tells where a lightmap is in its texture, and `flags` are those of the
    /// textures.
    pub fn build(
        &self,
        mesh: &mut MeshParts<'_>,
        scale: impl Fn(usize) -> Option<super::Scale>,
        flags: &[i32],
        tell: Tell,
    ) -> Vec<Surface> {
        let mut next = Next::default();
        let mut surfaces = Vec::with_capacity(self.faces.len());
        for (i, face) in self.faces.iter().enumerate() {
            // Curves without collisions can't be, so this is complete.
            let mut surface = Surface {
                vertices: [0, face.vertex_count as i32],
                triangles: [0, face.triangle_count as i32],
                ..Surface::default()
            };
            if face.vertex_count >= 3 && face.triangle_count >= 1 {
                surface = self.build_face(i, face, mesh, &mut next, tell);
                self.check(i, face, &surface, mesh, flags, tell);
                let first = surface.vertices[0] as usize;
                let vertices = first..first + face.vertex_count;
                if let Some(scale) = face.lightmap.flatten().and_then(&scale) {
                    for texcoord in &mut mesh.light_texcoords[vertices.clone()] {
                        *texcoord = scale.apply(*texcoord);
                    }
                }
                surface.bounds = around(&mesh.positions[vertices]);
            }
            surfaces.push(surface);
        }
        for (i, (face, surface)) in self.faces.iter().zip(&surfaces).enumerate() {
            tell_empty(i, face, surface, mesh.positions, tell);
        }
        surfaces
    }

    /// Writes the vertices and triangles of one face, which has some.
    fn build_face(
        &self,
        i: usize,
        face: &Placed,
        mesh: &mut MeshParts<'_>,
        next: &mut Next,
        tell: Tell,
    ) -> Surface {
        let Next {
            vertex,
            triangle,
            collision_vertex,
            collision_triangle,
        } = *next;
        let to = vertex..vertex + face.vertex_count;
        let triangles = triangle..triangle + face.triangle_count;
        let mut surface = Surface {
            vertices: [vertex as i32, face.vertex_count as i32],
            triangles: [triangle as i32, face.triangle_count as i32],
            collision: [collision_triangle as i32, 0, 0],
            ..Surface::default()
        };
        let input = self.vertices;
        if let Some(patch) = &face.patch {
            let [width, height] = patch.size;
            let from = face.first[0]..face.first[0] + width * height;
            let (positions, normals) =
                (&input.positions[from.clone()], &input.normals[from.clone()]);
            let texcoords = &input.texcoords[from.clone()];
            let light_texcoords = &input.light_texcoords[from.clone()];
            patch.tessellate(VISUAL, positions, &mut mesh.positions[to.clone()]);
            patch.tessellate(VISUAL, normals, &mut mesh.normals[to.clone()]);
            patch.tessellate(VISUAL, texcoords, &mut mesh.texcoords[to.clone()]);
            patch.tessellate(
                VISUAL,
                light_texcoords,
                &mut mesh.light_texcoords[to.clone()],
            );
            patch.tessellate(VISUAL, &input.colors[from], &mut mesh.colors[to]);
            let list = &mut mesh.triangles[triangles];
            let kept = fill_grid(list, patch.grid(VISUAL), vertex, mesh.positions);
            surface.triangles[1] = kept as i32;
            let (points, all) = (face.vertex_count, face.triangle_count);
            let mut text =
                format!("{width}x{height} curve subdivided to {points} vertices / {all} triangles");
            if kept < all {
                let removed = all - kept;
                text += &format!(", {removed} degenerate triangles removed (leaving {kept})");
            }
            tell(Note::new(Level::Extra, text + "\n"));

            // The file has nothing for collisions with curves.
            let [points2, all2] = patch.counts(COLLISION);
            let to = collision_vertex..collision_vertex + points2;
            let output = &mut mesh.collision_positions[to];
            patch.tessellate(COLLISION, positions, output);
            snap(output.as_flattened_mut(), 1.0);
            let triangles = collision_triangle..collision_triangle + all2;
            let kept2 = fill_grid(
                &mut mesh.collision_triangles[triangles],
                patch.grid(COLLISION),
                collision_vertex,
                mesh.collision_positions,
            );
            surface.collision[1..].copy_from_slice(&[kept2 as i32, points2 as i32]);
            tell(Note::new(
                Level::Extra,
                format!(
                    "{width}x{height} curve became {points}:{points2} vertices / {all}:{all2} \
                     triangles ({}:{} degenerate)\n",
                    all - kept,
                    all2 - kept2
                ),
            ));
            next.collision_vertex += points2;
            next.collision_triangle += kept2;
        } else {
            let from = face.first[0]..face.first[0] + face.vertex_count;
            mesh.positions[to.clone()].copy_from_slice(&input.positions[from.clone()]);
            mesh.normals[to.clone()].copy_from_slice(&input.normals[from.clone()]);
            mesh.texcoords[to.clone()].copy_from_slice(&input.texcoords[from.clone()]);
            mesh.light_texcoords[to.clone()].copy_from_slice(&input.light_texcoords[from.clone()]);
            mesh.colors[to].copy_from_slice(&input.colors[from]);
            let elements = &self.elements[face.first[1]..];
            let output = mesh.triangles[triangles].as_flattened_mut();
            for (out, element) in output.iter_mut().zip(elements) {
                *out = element.wrapping_add(vertex as i32);
            }
        }
        debug_assert!(i < self.faces.len());
        next.vertex += face.vertex_count;
        next.triangle += surface.triangles[1] as usize;
        surface
    }

    /// Reports triangles with vertices that don't belong to the face, and changes them.
    fn check(
        &self,
        i: usize,
        face: &Placed,
        surface: &Surface,
        mesh: &mut MeshParts<'_>,
        flags: &[i32],
        tell: Tell,
    ) {
        let [first, count] = surface.vertices;
        let triangles = surface.triangles.map(|x| x as usize);
        let elements = mesh.triangles[triangles[0]..][..triangles[1]].as_flattened_mut();
        let is_wrong = |element: i32| element < first || element >= first + count;
        let wrong = elements
            .iter()
            .filter(|&&element| is_wrong(element))
            .count();
        let Some(texture) = face.texture.filter(|_| wrong > 0) else {
            return;
        };
        let kind = if face.kind == PATCH { MESH } else { face.kind };
        let text = format!(
            "\", texture->surfaceflags = {}, firstvertex = {}, numvertices = {count}, \
             firstelement = {}, numelements = {}, elements list:\n",
            flags.get(texture).unwrap_or(&0),
            face.first[0],
            face.first[1],
            elements.len()
        );
        let before = format!(
            "^3Mod_Q3BSP_LoadFaces: Warning: face #{i} has {wrong} invalid elements, type = {kind}, \
             texture->name = \""
        );
        let plain = |before, texture| Note {
            level: Level::All,
            before,
            texture,
        };
        tell(plain(before, Some((texture, text))));
        for element in elements {
            tell(plain(format!(" {}", element.wrapping_sub(first)), None));
            if is_wrong(*element) {
                *element = first;
            }
        }
        tell(plain("\n".into(), None));
    }
}

/// Where the next surface goes.
#[derive(Clone, Copy, Default)]
struct Next {
    vertex: usize,
    triangle: usize,
    collision_vertex: usize,
    collision_triangle: usize,
}

/// Writes the triangles of a grid, and moves those that have an area to the start. Returns how many
/// these are.
fn fill_grid(
    triangles: &mut [Triangle],
    [width, height]: [usize; 2],
    first: usize,
    positions: &[Vec3],
) -> usize {
    grid_triangles(triangles.as_flattened_mut(), width, height, first as i32);
    let mut kept = 0;
    for i in 0..triangles.len() {
        let triangle = triangles[i];
        if has_area(triangle, positions) {
            triangles[kept] = triangle;
            kept += 1;
        }
    }
    kept
}

/// The box around some points, and a bit more.
fn around(points: &[Vec3]) -> [Vec3; 2] {
    let Some(&first) = points.first() else {
        return [[0.0; 3]; 2];
    };
    let point = |point: &Vec3| Bounds {
        mins: *point,
        maxs: *point,
    };
    let bounds = points
        .iter()
        .fold(point(&first), |all, next| all.union(&point(next)));
    [bounds.mins.map(|x| x - 1.0), bounds.maxs.map(|x| x + 1.0)]
}

/// Reports a surface without vertices or without triangles.
fn tell_empty(i: usize, face: &Placed, surface: &Surface, positions: &[Vec3], tell: Tell) {
    let [vertices, triangles] = [surface.vertices[1], surface.triangles[1]];
    let mut about = |near: String, what: &str| {
        let (start, end) = (
            format!("surface {i} (texture "),
            format!("{near}) has no {what}, "),
        );
        let end = end + "ignoring\n";
        tell(match face.texture {
            Some(texture) => Note {
                texture: Some((texture, end)),
                ..Note::new(Level::All, start)
            },
            None => Note::new(Level::All, start + "(none)" + &end),
        });
    };
    if vertices == 0 {
        about(String::new(), "vertices");
        if triangles == 0 {
            about(String::new(), "triangles");
        }
    } else if triangles == 0 {
        // The first number of three vertices, instead of all of the first vertex.
        let first = surface.vertices[0] as usize;
        let [x, y, z] = [0, 1, 2].map(|i| fixed(positions.get(first + i).map_or(0.0, |p| p[0])));
        about(format!(", near {x} {y} {z}"), "triangles");
    }
}
