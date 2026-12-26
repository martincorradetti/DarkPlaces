//! Models of DarkPlaces (DPM).

use dp_math::vector::{Transform, Vec3};

use super::read::{File, Record, Table};
use super::{
    Bone, Combinations, Parts, Problem, Scene, Sizes, Skeletal, SkeletalFile, Strongest, Surface,
    TransformPoses, check_bones, check_surfaces, fits, invert_first_pose, is_possible,
};
use crate::skeletal::Weights;

type Big<'a, const SIZE: usize> = Table<'a, SIZE, true>;

/// The lists of a surface.
#[derive(Clone, Debug)]
struct Mesh<'a> {
    elements: Big<'a, 12>,
    texcoords: Big<'a, 8>,
    /// For each vertex the bones that it follows, and where it is in relation to them.
    vertices: Vec<Big<'a, 32>>,
}

/// A model of this format.
#[derive(Clone, Debug)]
pub struct Dpm<'a> {
    contents: Skeletal<'a>,
    meshes: Vec<Mesh<'a>>,
    frames: Vec<Big<'a, 48>>,
}

impl<'a> Dpm<'a> {
    /// Checks a file.
    pub fn open(bytes: &'a [u8]) -> Result<Self, Problem> {
        let file = File::<true>(bytes);
        let header = file.record::<80>(0).ok_or_else(Problem::damaged)?;
        if header.bytes(0) != *b"DARKPLACESMODEL\0" {
            return Err(Problem {
                before: "Mod_DARKPLACESMODEL_Load: ",
                ..Problem::model(" is not a darkplaces model")
            });
        }
        if header.int(16) != 2 {
            return Err(Problem {
                before: "Mod_DARKPLACESMODEL_Load: only type 2 (hierarchical skeletal pose) models are currently supported (name = ",
                ..Problem::model(")")
            });
        }
        let [bone_count, mesh_count, frame_count] =
            [56, 60, 64].map(|at| i64::from(header.uint(at)));
        let [bones_at, meshes_at, frames_at] = [68, 72, 76].map(|at| i64::from(header.uint(at)));
        if bone_count < 1 || mesh_count < 1 {
            return Err(Problem::harmless(" has no geometry\n"));
        }
        if frame_count < 1 {
            return Err(Problem::harmless(" has no frames\n"));
        }
        let find = || {
            let bones = file.table::<40>(bones_at, bone_count)?;
            let meshes = file.table::<56>(meshes_at, mesh_count)?;
            let frames = file.table::<68>(frames_at, frame_count)?;
            Some((bones, meshes, frames))
        };
        let (bones, headers, frames) = find().ok_or_else(Problem::damaged)?;

        let bones: Vec<_> = bones
            .iter()
            .map(|bone| Bone {
                name: bone.text(0, 32),
                flags: bone.int(36),
                parent: bone.int(32),
            })
            .collect();
        check_bones(&bones)?;

        let scenes = frames.iter().enumerate();
        let scenes: Vec<_> = scenes
            .map(|(i, frame)| Scene::frame(frame.text(0, 31), i))
            .collect();
        let poses: Option<_> = frames
            .iter()
            .map(|frame| file.table::<48>(frame.int(64).into(), bone_count))
            .collect();
        let poses: Vec<_> = poses.ok_or_else(Problem::damaged)?;

        let mut surfaces = Vec::with_capacity(headers.len());
        let mut meshes = Vec::with_capacity(headers.len());
        let (mut vertices, mut triangles) = (0, 0);
        for header in headers.iter() {
            let mesh = Mesh::open(file, header, bones.len()).ok_or_else(Problem::damaged)?;
            let name = header.text(0, 32);
            surfaces.push(Surface {
                // Parts have no names of their own.
                name,
                material: name,
                vertices: [vertices, mesh.vertices.len()].map(|x| x as i32),
                triangles: [triangles, mesh.elements.len()].map(|x| x as i32),
            });
            vertices += mesh.vertices.len();
            triangles += mesh.elements.len();
            if !fits(vertices, triangles) || !is_possible(vertices, 1, 32) {
                return Err(Problem::damaged());
            }
            meshes.push(mesh);
        }
        let sizes = Sizes {
            vertices,
            triangles,
            bones: bones.len(),
            poses: poses.len(),
            colors: false,
            weights: true,
        };
        if !is_possible(bones.len(), poses.len(), 14) || !check_surfaces(&surfaces, &sizes) {
            return Err(Problem::damaged());
        }
        let pose_scale = TransformPoses::new(poses.clone()).map_or(0.0, |poses| poses.pose_scale);
        Ok(Self {
            contents: Skeletal {
                sizes,
                bones,
                scenes,
                surfaces,
                pose_scale,
                normals: true,
                tangents: false,
                bounds: None,
            },
            meshes,
            frames: poses,
        })
    }
}

impl<'a> Mesh<'a> {
    /// Nothing if something isn't in the file, or a bone doesn't exist.
    fn open(file: File<'a, true>, header: Record<56, true>, bones: usize) -> Option<Self> {
        let [
            vertex_count,
            triangle_count,
            vertices_at,
            texcoords_at,
            elements_at,
        ] = [32, 36, 40, 44, 48].map(|at| i64::from(header.uint(at)));
        // Before anything is allocated for all vertices.
        let texcoords = file.table(texcoords_at, vertex_count)?;
        let elements = file.table(elements_at, triangle_count)?;
        let mut rest = file.from(vertices_at);
        let mut vertices = Vec::with_capacity(texcoords.len());
        for _ in 0..vertex_count {
            let count = rest.next::<4>()?.int(0).max(0);
            let list: Big<32> = rest.take(count.into())?;
            if list
                .iter()
                .any(|follows| follows.uint(28) as usize >= bones)
            {
                return None;
            }
            vertices.push(list);
        }
        Some(Self {
            elements,
            texcoords,
            vertices,
        })
    }
}

/// Adds what a bone does with a direction, or with a position that follows it to some extent. The
/// position is already multiplied by that.
fn add_transformed(out: &mut Vec3, transform: &Transform, v: Vec3, influence: Option<f32>) {
    for (out, row) in out.iter_mut().zip(transform) {
        let turned = v[0] * row[0] + v[1] * row[1] + v[2] * row[2];
        *out += match influence {
            Some(influence) => turned + influence * row[3],
            None => turned,
        };
    }
}

impl SkeletalFile for Dpm<'_> {
    fn contents(&self) -> &Skeletal<'_> {
        &self.contents
    }

    fn read(&self, parts: &mut Parts) -> Vec<Weights> {
        let bones = &self.contents.bones;
        let mut combinations = Combinations::new(bones.len());
        let Some(poses) = TransformPoses::new(self.frames.clone()) else {
            return Vec::new();
        };
        poses.read(bones, parts.poses);
        invert_first_pose(bones, self.contents.pose_scale, parts.poses, parts.inverses);
        let base = poses.first(bones);

        let elements =
            self.contents
                .surfaces
                .iter()
                .zip(&self.meshes)
                .flat_map(|(surface, mesh)| {
                    // Quake has the corners the other way around.
                    let first = surface.vertices[0];
                    let corner = move |x: i32| first.wrapping_add(x);
                    mesh.elements
                        .iter()
                        .map(move |t| [8, 4, 0].map(|at| corner(t.int(at))))
                });
        for (out, triangle) in parts.elements.iter_mut().zip(elements) {
            *out = triangle;
        }
        let texcoords = self.meshes.iter().flat_map(|mesh| mesh.texcoords.iter());
        for (out, texcoord) in parts.texcoords.iter_mut().zip(texcoords) {
            *out = texcoord.floats(0);
        }
        for (i, list) in self
            .meshes
            .iter()
            .flat_map(|mesh| &mesh.vertices)
            .enumerate()
        {
            let mut strongest = Strongest::default();
            for (k, follows) in list.iter().enumerate() {
                let bone = follows.uint(28) as usize;
                let influence = follows.float(12);
                let transform = &base[bone];
                let origin = follows.vector(0);
                add_transformed(&mut parts.positions[i], transform, origin, Some(influence));
                add_transformed(&mut parts.normals[i], transform, follows.vector(16), None);
                if k == 0 {
                    // Even if it has no influence.
                    strongest.bones[0] = bone;
                    strongest.influences[0] = influence;
                } else {
                    strongest.add(bone, influence);
                }
            }
            strongest.store(i, &mut combinations, parts);
        }
        combinations.list
    }
}
