//! Zymotic models (ZYM).

use super::read::{File, Table};
use super::{
    Bone, Parts, Problem, Scene, Sizes, Skeletal, SkeletalFile, Surface, TransformPoses,
    check_bones, fixed, invert_first_pose,
};
use crate::skeletal::Weights;
use crate::triangles::Triangle;

type Big<'a, const SIZE: usize> = Table<'a, SIZE, true>;

/// A model of this format.
#[derive(Clone, Debug)]
pub struct Zym<'a> {
    contents: Skeletal<'a>,
    frames: Vec<Big<'a, 48>>,
    vertices: Big<'a, 16>,
    texcoords: Big<'a, 8>,
    /// The triangles of each surface.
    elements: Vec<Big<'a, 12>>,
}

/// In Quake, the corners are the other way around.
fn triangle(record: super::read::Record<12, true>) -> Triangle {
    [8, 4, 0].map(|at| record.int(at))
}

impl<'a> Zym<'a> {
    /// Checks a file.
    pub fn open(bytes: &'a [u8]) -> Result<Self, Problem> {
        let file = File::<true>(bytes);
        let header = file.record::<140>(0).ok_or_else(Problem::damaged)?;
        if header.bytes(0) != *b"ZYMOTICMODEL" {
            return Err(Problem {
                before: "Mod_ZYMOTICMODEL_Load: ",
                ..Problem::model(" is not a zymotic model")
            });
        }
        if header.int(12) != 1 {
            return Err(Problem {
                before: "Mod_ZYMOTICMODEL_Load: only type 1 (skeletal pose) models are currently supported (name = ",
                ..Problem::model(")")
            });
        }
        let [
            vertex_count,
            triangle_count,
            surface_count,
            bone_count,
            scene_count,
        ] = [48, 52, 56, 60, 64].map(|at| header.int(at));
        // Where each part is, and how long.
        let [
            scenes,
            poses,
            bones,
            bone_counts,
            vertices,
            texcoords,
            elements,
            materials,
        ] = std::array::from_fn(|i| [68 + i * 8, 72 + i * 8].map(|at| header.int(at)));
        if triangle_count < 1 || vertex_count < 3 || surface_count < 1 {
            return Err(Problem::harmless(" has no geometry\n"));
        }
        if scene_count < 1 || poses[1] < 48 {
            return Err(Problem::harmless(" has no animations\n"));
        }
        if bone_count < 1 {
            return Err(Problem::damaged());
        }
        fn find<const SIZE: usize>(
            file: File<true>,
            [start, _]: [i32; 2],
            count: i32,
        ) -> Result<Big<SIZE>, Problem> {
            file.table(start.into(), count.into())
                .ok_or_else(Problem::damaged)
        }

        let pose_count = poses[1] / bone_count / 48;
        let scenes = find::<76>(file, scenes, scene_count)?
            .iter()
            .map(|scene| Scene {
                // The engine has space for this many and a zero.
                name: scene.text(0, 31).into(),
                first_frame: scene.int(68),
                frame_count: scene.int(72),
                loops: scene.int(64) & 1 == 0,
                frame_rate: scene.float(60),
            })
            .collect::<Vec<_>>();
        for scene in &scenes {
            let (first, count) = (scene.first_frame, scene.frame_count);
            let text = if first as u32 >= pose_count as u32 {
                format!("firstframe ({first}) >= numposes ({pose_count})")
            } else if (first as u32).wrapping_add(count as u32) > pose_count as u32 {
                format!("firstframe ({first}) + framecount ({count}) >= numposes ({pose_count})")
            } else if scene.frame_rate < 0.0 {
                format!("framerate ({}) < 0", fixed(scene.frame_rate))
            } else {
                continue;
            };
            return Err(Problem::model(format!(" scene->{text}")));
        }

        let bones = find::<40>(file, bones, bone_count)?
            .iter()
            .map(|bone| Bone {
                name: bone.text(0, 32),
                flags: bone.int(32),
                parent: bone.int(36),
            })
            .collect::<Vec<_>>();
        check_bones(&bones)?;

        let mut bone_counts = find::<4>(file, bone_counts, vertex_count)?.iter();
        if let Some(i) = bone_counts.position(|count| count.int(0) != 1) {
            return Err(Problem::model(format!(
                " bonecount[{i}] != 1 (vertex weight support is impossible in this format)"
            )));
        }

        let all = find::<48>(file, poses, pose_count.saturating_mul(bone_count))?;
        let frames: Vec<_> = (0..pose_count as usize)
            .map(|frame| all.part(frame * bones.len(), bones.len()))
            .collect();

        let vertices = find::<16>(file, vertices, vertex_count)?;
        let exists = |bone: u32| (bone as usize) < bones.len();
        if !vertices.iter().all(|vertex| exists(vertex.uint(0))) {
            return Err(Problem::damaged());
        }
        let texcoords = find::<8>(file, texcoords, vertex_count)?;

        let size = i64::from(surface_count) * 4 + i64::from(triangle_count) * 12;
        if i64::from(elements[1]) != size {
            return Err(Problem::model(format!(
                " renderlist is wrong size ({} bytes, should be {size} bytes)",
                elements[1]
            )));
        }
        let list = find::<1>(file, elements, elements[1])?;
        let materials = find::<32>(file, materials, surface_count)?;
        let (surfaces, elements) = read_surfaces(File(list.bytes()), materials, vertex_count)?;

        let pose_scale = TransformPoses::new(frames.clone()).map_or(0.0, |poses| poses.pose_scale);
        Ok(Self {
            contents: Skeletal {
                sizes: Sizes {
                    vertices: vertices.len(),
                    triangles: triangle_count as usize,
                    bones: bones.len(),
                    poses: frames.len(),
                    colors: false,
                    weights: true,
                },
                bones,
                scenes,
                surfaces,
                pose_scale,
                normals: false,
                tangents: false,
                bounds: None,
            },
            frames,
            vertices,
            texcoords,
            elements,
        })
    }
}

type Surfaces<'a> = (Vec<Surface<'a>>, Vec<Big<'a, 12>>);

/// Reads the surfaces, which are the number of triangles, followed by these.
fn read_surfaces<'a>(
    mut list: File<'a, true>,
    materials: Big<'a, 32>,
    vertex_count: i32,
) -> Result<Surfaces<'a>, Problem> {
    let corrupt = |why: &str| Problem::model(format!(" corrupt renderlist ({why})"));
    let mut surfaces = Vec::with_capacity(materials.len());
    let mut elements = Vec::with_capacity(materials.len());
    let mut first_triangle = 0;
    for material in materials.iter() {
        let count = list
            .next::<4>()
            .ok_or_else(|| corrupt("wrong size"))?
            .int(0);
        let table = list
            .take::<12>(count.into())
            .ok_or_else(|| corrupt("wrong size"))?;
        let (mut first, mut last) = (vertex_count, 0);
        for corner in table.iter().flat_map(triangle) {
            if corner as u32 >= vertex_count as u32 {
                return Err(corrupt("out of bounds index"));
            }
            first = first.min(corner);
            last = last.max(corner);
        }
        // Parts have no names of their own.
        let name = material.text(0, 32);
        surfaces.push(Surface {
            name,
            material: name,
            // Without triangles, the number is negative.
            vertices: [first, last + 1 - first],
            triangles: [first_triangle, count],
        });
        first_triangle += count;
        elements.push(table);
    }
    if !list.0.is_empty() {
        return Err(corrupt("wrong size"));
    }
    Ok((surfaces, elements))
}

impl SkeletalFile for Zym<'_> {
    fn contents(&self) -> &Skeletal<'_> {
        &self.contents
    }

    fn read(&self, parts: &mut Parts) -> Vec<Weights> {
        let Some(poses) = TransformPoses::new(self.frames.clone()) else {
            return Vec::new();
        };
        let bones = &self.contents.bones;
        poses.read(bones, parts.poses);
        invert_first_pose(bones, self.contents.pose_scale, parts.poses, parts.inverses);
        let base = poses.first(bones);

        for (i, vertex) in self.vertices.iter().enumerate() {
            let bone = vertex.uint(0) as usize;
            let [x, y, z] = vertex.vector(4);
            parts.positions[i] =
                base[bone].map(|row| x * row[0] + y * row[1] + z * row[2] + row[3]);
            parts.blends[i] = bone as u16;
            parts.influences[0][i] = [bone as u8, 0, 0, 0];
            parts.influences[1][i] = [255, 0, 0, 0];
        }
        for (out, texcoord) in parts.texcoords.iter_mut().zip(self.texcoords.iter()) {
            let [s, t] = texcoord.floats(0);
            *out = [s, 1.0 - t];
        }
        let elements = self.elements.iter().flat_map(|list| list.iter());
        for (out, record) in parts.elements.iter_mut().zip(elements) {
            *out = triangle(record);
        }
        Vec::new()
    }
}
