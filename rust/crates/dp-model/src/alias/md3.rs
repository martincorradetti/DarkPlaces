//! Models of Quake 3 (MD3), which have all vertices for each frame.

use super::read::{File, Record, Table};
use super::{Problem, Scene, Subject, Surface, fits, is_possible};
use crate::triangles::Triangle;

type Little<'a, const SIZE: usize> = Table<'a, SIZE, false>;

/// `md3vertex_t`: a position in 64ths, and the angles of the normal, of which 256 are a full turn.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Md3Vertex {
    /// The position.
    pub position: [i16; 3],
    /// The angle from the vertical axis.
    pub pitch: u8,
    /// The angle around it.
    pub yaw: u8,
}

/// A place where something can be attached.
#[derive(Clone, Copy, Debug)]
pub struct Tag<'a> {
    /// Its name.
    pub name: &'a [u8],
    /// The directions of its axes, and the origin.
    pub transform: [f32; 12],
}

/// The lists of a surface.
#[derive(Clone, Copy, Debug)]
pub struct Md3Mesh<'a> {
    elements: Little<'a, 12>,
    texcoords: Little<'a, 8>,
    /// The vertices of all frames.
    vertices: Little<'a, 8>,
}

/// A model of this format.
#[derive(Clone, Debug)]
pub struct Md3<'a> {
    /// `MF_` bits.
    pub flags: i32,
    /// All frames, as animations.
    pub scenes: Vec<Scene<'a>>,
    /// The number of tags.
    pub tag_count: i32,
    tags: Little<'a, 112>,
    /// All parts.
    pub surfaces: Vec<Surface<'a>>,
    /// Their lists.
    pub meshes: Vec<Md3Mesh<'a>>,
    /// The number of vertices.
    pub vertex_count: usize,
    /// The number of triangles.
    pub triangle_count: usize,
}

impl<'a> Md3<'a> {
    /// Checks a file.
    pub fn open(bytes: &'a [u8]) -> Result<Self, Problem> {
        let file = File::<false>(bytes);
        let header = file.record::<108>(0).ok_or_else(Problem::damaged)?;
        if header.bytes(0) != *b"IDP3" {
            return Err(Problem::model(" is not a MD3 (IDP3) file"));
        }
        let version = header.int(4);
        if version != 15 {
            let text = format!(" has wrong version number ({version} should be 15)");
            return Err(Problem::model(text));
        }
        let [frame_count, tag_count, mesh_count] = [76, 80, 84].map(|at| i64::from(header.int(at)));
        let [frames_at, tags_at, mut mesh_at] = [92, 96, 100].map(|at| i64::from(header.int(at)));
        let frames = file
            .table::<56>(frames_at, frame_count)
            .ok_or_else(Problem::damaged)?;
        let tag_total = tag_count
            .checked_mul(frame_count)
            .filter(|_| tag_count >= 0);
        let tags = tag_total.and_then(|count| file.table(tags_at, count));
        let tags = tags.ok_or_else(Problem::damaged)?;
        // Each needs a header of its own.
        let possible = 0..=(bytes.len() / 108) as i64;
        if !possible.contains(&mesh_count) {
            return Err(Problem::damaged());
        }

        let mut surfaces = Vec::new();
        let mut meshes = Vec::new();
        let scene_count = frames.len();
        let (mut vertices, mut triangles) = (0, 0);
        for _ in 0..mesh_count {
            let mesh = file.from(mesh_at);
            let header = mesh.record::<108>(0).ok_or_else(Problem::damaged)?;
            let wrong = |text| Problem::new(Subject::Nothing, format!("Mod_IDP3_Load: {text}"));
            if header.bytes(0) != *b"IDP3" {
                return Err(wrong("invalid mesh identifier (not IDP3)"));
            }
            if i64::from(header.int(72)) != frame_count {
                return Err(wrong("mesh numframes differs from header"));
            }
            let (lists, material) =
                read_mesh(mesh, header, frame_count).ok_or_else(Problem::damaged)?;
            surfaces.push(Surface {
                name: header.text(4, 64),
                material,
                vertices: [vertices, lists.texcoords.len()].map(|x| x as i32),
                triangles: [triangles, lists.elements.len()].map(|x| x as i32),
            });
            vertices += lists.texcoords.len();
            triangles += lists.elements.len();
            let frames = scene_count.max(4);
            if !fits(vertices, triangles) || !is_possible(vertices, frames, 8) {
                return Err(Problem::damaged());
            }
            // Triangles without vertices use the first one of the next surface.
            meshes.push(lists);
            mesh_at = mesh_at.saturating_add(header.int(104).into());
        }
        let missing = |surface: &Surface| {
            surface.triangles[1] > 0 && surface.vertices[0] as usize >= vertices
        };
        if surfaces.iter().any(missing) {
            return Err(Problem::damaged());
        }
        let scenes = frames.iter().enumerate();
        Ok(Self {
            flags: header.int(72),
            scenes: scenes
                .map(|(i, frame)| Scene::frame(frame.text(40, 16), i))
                .collect(),
            tag_count: tag_count as i32,
            tags,
            surfaces,
            meshes,
            vertex_count: vertices,
            triangle_count: triangles,
        })
    }

    /// The tags for all frames.
    pub fn tags(&self) -> impl ExactSizeIterator<Item = Tag<'a>> {
        self.tags.iter().map(|tag| {
            let origin: [f32; 3] = tag.floats(64);
            let axes: [f32; 9] = tag.floats(76);
            Tag {
                name: tag.text(0, 64),
                transform: std::array::from_fn(|i| if i < 9 { axes[i] } else { origin[i - 9] }),
            }
        })
    }

    /// Reads the vertices of all frames. There must be space for these.
    pub fn read_vertices(&self, out: &mut [Md3Vertex]) {
        let mut rest = out;
        for frame in 0..self.scenes.len() {
            for mesh in &self.meshes {
                let count = mesh.texcoords.len();
                let (out, after) = rest.split_at_mut_checked(count).unwrap_or_default();
                rest = after;
                for (out, vertex) in out
                    .iter_mut()
                    .zip(mesh.vertices.part(frame * count, count).iter())
                {
                    *out = Md3Vertex {
                        position: [0, 2, 4].map(|at| vertex.short(at) as i16),
                        pitch: vertex.bytes::<1>(6)[0],
                        yaw: vertex.bytes::<1>(7)[0],
                    };
                }
            }
        }
    }

    /// The triangles of all surfaces.
    pub fn elements(&self) -> impl Iterator<Item = Triangle> {
        self.surfaces
            .iter()
            .zip(&self.meshes)
            .flat_map(|(surface, mesh)| {
                let first = surface.vertices[0];
                let read =
                    move |t: Record<12, false>| [0, 4, 8].map(|at| first.wrapping_add(t.int(at)));
                mesh.elements.iter().map(read)
            })
    }

    /// Where vertices are on the texture.
    pub fn texcoords(&self) -> impl Iterator<Item = [f32; 2]> {
        let all = self.meshes.iter().flat_map(|mesh| mesh.texcoords.iter());
        all.map(|texcoord| texcoord.floats(0))
    }
}

/// Finds the lists of a surface, and the name of its material.
fn read_mesh<'a>(
    file: File<'a, false>,
    header: Record<108, false>,
    frame_count: i64,
) -> Option<(Md3Mesh<'a>, &'a [u8])> {
    let [material_count, vertex_count, triangle_count] =
        [76, 80, 84].map(|at| i64::from(header.int(at)));
    let [elements_at, materials_at, texcoords_at, vertices_at] =
        [88, 92, 96, 100].map(|at| i64::from(header.int(at)));
    let material = if material_count >= 1 {
        file.record::<68>(materials_at)?.text(0, 64)
    } else {
        b""
    };
    let lists = Md3Mesh {
        elements: file.table(elements_at, triangle_count)?,
        texcoords: file.table(texcoords_at, vertex_count)?,
        vertices: file.table(vertices_at, vertex_count.checked_mul(frame_count)?)?,
    };
    Some((lists, material))
}
