//! Inter-Quake Models, version 1 and 2.

use dp_math::matrix::{BonePose, Matrix, Vec4};
use dp_math::vector::{Transform, Vec3};

use super::read::{File, Record, Table, until_zero};
use super::{
    Bone, Combinations, FrameBounds, Parts, Problem, Scene, Sizes, Skeletal, SkeletalFile, Surface,
    bitangent, check_bones, check_surfaces, larger, normalize_rotation, pose, rows, scale_for,
    with_fourth,
};
use crate::skeletal::Weights;

type Little<'a, const SIZE: usize> = Table<'a, SIZE, false>;

/// A joint: the base pose of a bone.
#[derive(Clone, Copy, Debug)]
struct Joint {
    origin: Vec3,
    rotation: Vec4,
}

impl Joint {
    fn matrix(self) -> Matrix {
        let [x, y, z, _] = self.rotation.map(f64::from);
        Matrix::from_short_quaternion(self.origin.map(f64::from), [x, y, z])
    }
}

/// How the numbers of a frame become the pose of a bone.
#[derive(Clone, Copy, Debug)]
struct Channels {
    /// Which of the following have a number in each frame.
    mask: u32,
    /// Three for the position, three or four for the rotation, and three for the size.
    offsets: [f32; 10],
    scales: [f32; 10],
    /// How many there are.
    count: usize,
}

impl Channels {
    fn numbers(&self) -> usize {
        (self.mask & ((1 << self.count) - 1)).count_ones() as usize
    }

    /// The largest coordinate that is possible.
    fn largest(&self, mut largest: f32) -> f32 {
        let offsets = &self.offsets[..3];
        for offset in offsets {
            largest = larger(largest, offset.abs());
        }
        for (offset, scale) in offsets.iter().zip(&self.scales) {
            largest = larger(largest, (offset + 65535.0 * scale).abs());
        }
        largest
    }

    /// A pose from the numbers for this bone.
    fn pose(&self, numbers: &mut impl Iterator<Item = u16>, inverse_scale: f32) -> BonePose {
        let values: [f32; 10] = std::array::from_fn(|i| {
            if i < self.count && self.mask & (1 << i) != 0 {
                let number = f32::from(numbers.next().unwrap_or(0));
                self.offsets[i] + number * self.scales[i]
            } else {
                self.offsets[i] + 0.0
            }
        });
        let [px, py, pz, x, y, z, w, ..] = values;
        let rotation = if self.count == 9 {
            with_fourth([x, y, z])
        } else {
            normalize_rotation([x, y, z, w])
        };
        pose([px, py, pz].map(|x| inverse_scale * x), rotation)
    }
}

/// The lists for vertices. Not all are always there.
#[derive(Clone, Copy, Debug, Default)]
struct Lists<'a> {
    positions: Option<Little<'a, 12>>,
    texcoords: Option<Little<'a, 8>>,
    normals: Option<Little<'a, 12>>,
    tangents: Option<Little<'a, 16>>,
    bones: Option<Little<'a, 4>>,
    influences: Option<Little<'a, 4>>,
    colors: Option<Little<'a, 16>>,
    byte_colors: Option<Little<'a, 4>>,
}

/// The kinds of numbers in these lists.
const BYTES: u32 = 1;
const FLOATS: u32 = 7;

impl<'a> Lists<'a> {
    fn new(file: File<'a, false>, lists: Little<20>, count: u32) -> Self {
        let mut all = Self::default();
        let count = i64::from(count);
        // Keeps the last one with the right format that is completely in the file.
        fn set<'a, const SIZE: usize>(
            list: &mut Option<Little<'a, SIZE>>,
            file: File<'a, false>,
            at: i64,
            count: i64,
        ) {
            if let Some(table) = file.table(at, count) {
                *list = Some(table);
            }
        }
        for list in lists.iter() {
            let [kind, _, format, size, at] = std::array::from_fn(|i| list.uint(i * 4));
            let at = i64::from(at);
            match (kind, format, size) {
                (0, FLOATS, 3) => set(&mut all.positions, file, at, count),
                (1, FLOATS, 2) => set(&mut all.texcoords, file, at, count),
                (2, FLOATS, 3) => set(&mut all.normals, file, at, count),
                (3, FLOATS, 4) => set(&mut all.tangents, file, at, count),
                (4, BYTES, 4) => set(&mut all.bones, file, at, count),
                (5, BYTES, 4) => set(&mut all.influences, file, at, count),
                (6, FLOATS, 4) => set(&mut all.colors, file, at, count),
                (6, BYTES, 4) => set(&mut all.byte_colors, file, at, count),
                _ => {}
            }
        }
        all
    }

    fn weights(&self) -> Option<(Little<'a, 4>, Little<'a, 4>)> {
        self.bones.zip(self.influences)
    }
}

/// A model of this format.
#[derive(Clone, Debug)]
pub struct Iqm<'a> {
    contents: Skeletal<'a>,
    lists: Lists<'a>,
    joints: Vec<Joint>,
    channels: Vec<Channels>,
    /// The number of frames. If there are none, the only pose is the base pose.
    frames: usize,
    /// The numbers of all frames.
    numbers: Little<'a, 2>,
    elements: Little<'a, 12>,
}

/// The header, by the order of its numbers.
struct Header<'a>(Record<'a, 124, false>);

impl Header<'_> {
    fn get(&self, index: usize) -> u32 {
        self.0.uint(16 + index * 4)
    }
}

impl<'a> Iqm<'a> {
    /// Checks a file.
    pub fn open(bytes: &'a [u8]) -> Result<Self, Problem> {
        let named = |after: String| Problem {
            before: "Mod_INTERQUAKEMODEL_Load: ",
            ..Problem::model(after)
        };
        let file = File::<false>(bytes);
        let Some(header) = file.record::<124>(0).map(Header) else {
            let size = bytes.len();
            return Err(named(format!(" is not an Inter-Quake Model {size}")));
        };
        if header.0.bytes(0) != *b"INTERQUAKEMODEL\0" {
            return Err(named(" is not an Inter-Quake Model".into()));
        }
        let version = header.get(0);
        if version != 1 && version != 2 {
            return Err(Problem {
                before: "Mod_INTERQUAKEMODEL_Load: only version 1 and 2 models are currently supported (name = ",
                ..Problem::model(")")
            });
        }
        Self::read_header(file, &header, version).unwrap_or_else(|| {
            Err(Problem::harmless(
                " has invalid size or offset information\n",
            ))
        })
    }

    /// Nothing if something isn't in the file.
    fn read_header(
        file: File<'a, false>,
        header: &Header,
        version: u32,
    ) -> Option<Result<Self, Problem>> {
        // Unlike `File::table`, this also checks the place of empty lists, as C code does.
        fn table<'a, const SIZE: usize>(
            file: File<'a, false>,
            count: u32,
            at: u32,
        ) -> Option<Little<'a, SIZE>> {
            let (count, at) = (i64::from(count), i64::from(at));
            (at <= file.0.len() as i64).then(|| file.table(at, count))?
        }
        let [text_size, text_at, mesh_count, meshes_at] = [3, 4, 5, 6].map(|i| header.get(i));
        let [list_count, vertex_count, lists_at] = [7, 8, 9].map(|i| header.get(i));
        let [triangle_count, triangles_at, neighbors_at] = [10, 11, 12].map(|i| header.get(i));
        let [joint_count, joints_at, pose_count, poses_at] =
            [13, 14, 15, 16].map(|i| header.get(i));
        let [scene_count, scenes_at, frame_count, frame_size] =
            [17, 18, 19, 20].map(|i| header.get(i));
        let [frames_at, bounds_at, comment_size, comment_at] =
            [21, 22, 23, 24].map(|i| header.get(i));

        table::<1>(file, text_size, text_at)?;
        let meshes = table::<24>(file, mesh_count, meshes_at)?;
        let lists = table::<20>(file, list_count, lists_at)?;
        let elements = table::<12>(file, triangle_count, triangles_at)?;
        if neighbors_at != 0 {
            table::<12>(file, triangle_count, neighbors_at)?;
        }
        let scenes = table::<20>(file, scene_count, scenes_at)?;
        // As in C, the product only has 32 bits.
        table::<2>(file, frame_count.wrapping_mul(frame_size), frames_at)?;
        let bounds = if bounds_at != 0 {
            Some(table::<32>(file, frame_count, bounds_at)?)
        } else {
            None
        };
        table::<1>(file, comment_size, comment_at)?;
        let (joints, channels) = if version == 1 {
            (
                read_joints(table::<44>(file, joint_count, joints_at)?),
                read_channels(table::<80>(file, pose_count, poses_at)?, 9),
            )
        } else {
            (
                read_joints(table::<48>(file, joint_count, joints_at)?),
                read_channels(table::<88>(file, pose_count, poses_at)?, 10),
            )
        };

        let vertices = Lists::new(file, lists, vertex_count);
        let moves = frame_count > 0 || scene_count > 0;
        if vertex_count > 0
            && (vertices.positions.is_none()
                || vertices.texcoords.is_none()
                || moves && vertices.weights().is_none())
        {
            return Some(Err(Problem::harmless(" is missing vertex array data\n")));
        }

        let text = if text_size != 0 && text_at != 0 {
            file.from(text_at.into())
        } else {
            File(&[])
        };
        let text = |at: u32| until_zero(text.from(at.into()).0);
        // Every frame has a number for each channel that isn't always the same.
        let numbers: usize = channels.iter().map(Channels::numbers).sum();
        let numbers = i64::from(frame_count).checked_mul(numbers as i64)?;
        let numbers = file.table(frames_at.into(), numbers)?;
        if frame_count > 0 && channels.len() > joints.len() {
            return None;
        }
        // Frames in which nothing moves need nothing in the file.
        let poses = i64::from(frame_count).checked_mul(joints.len() as i64)?;
        if poses.checked_mul(size_of::<BonePose>() as i64)? > i32::MAX.into() {
            return None;
        }
        // Vertices would have to follow bones, but nothing says which.
        let lost = joints.len() > 1 || bounds.is_none() && !joints.is_empty();
        if lost && vertex_count > 0 && vertices.weights().is_none() {
            return Some(Err(Problem::harmless(" is missing vertex array data\n")));
        }

        let bones: Vec<_> = joints
            .iter()
            .map(|&(_, name, parent)| Bone {
                name: text(name),
                flags: 0,
                parent,
            })
            .collect();
        if let Err(problem) = check_bones(&bones) {
            return Some(Err(problem));
        }
        let joints: Vec<_> = joints.into_iter().map(|(joint, ..)| joint).collect();

        let mut scenes: Vec<_> = scenes
            .iter()
            .map(|scene| Scene {
                name: text(scene.uint(0)).into(),
                first_frame: scene.int(4),
                frame_count: scene.int(8),
                loops: scene.uint(16) & 1 != 0,
                frame_rate: scene.float(12),
            })
            .collect();
        if scenes.is_empty() {
            scenes.push(Scene::frame(&b"static"[..], 0));
        }
        let surfaces: Vec<_> = meshes
            .iter()
            .map(|mesh| Surface {
                name: text(mesh.uint(0)),
                material: text(mesh.uint(4)),
                vertices: [mesh.int(8), mesh.int(12)],
                triangles: [mesh.int(16), mesh.int(20)],
            })
            .collect();

        let mut largest = channels
            .iter()
            .fold(0.0, |largest, channels| channels.largest(largest));
        if frame_count == 0 {
            let origins = joints.iter().flat_map(|joint| joint.origin);
            largest = origins.fold(largest, |largest, x| larger(largest, x.abs()));
        }
        let sizes = Sizes {
            vertices: vertex_count as usize,
            triangles: triangle_count as usize,
            bones: bones.len(),
            poses: frame_count.max(1) as usize,
            colors: vertices.colors.is_some() || vertices.byte_colors.is_some(),
            weights: vertices.weights().is_some(),
        };
        if sizes.triangles > 0 && sizes.vertices == 0 || !check_surfaces(&surfaces, &sizes) {
            return None;
        }
        Some(Ok(Self {
            contents: Skeletal {
                sizes,
                bones,
                scenes,
                surfaces,
                pose_scale: scale_for(largest),
                normals: vertices.normals.is_some(),
                tangents: vertices.normals.is_some() && vertices.tangents.is_some(),
                bounds: bounds.map(read_bounds),
            },
            lists: vertices,
            joints,
            channels,
            frames: frame_count as usize,
            numbers,
            elements,
        }))
    }

    fn inverses(&self, inverses: &mut [Transform]) {
        for (i, (bone, joint)) in self.contents.bones.iter().zip(&self.joints).enumerate() {
            let local = joint.matrix().simple_inverse();
            inverses[i] = rows(match bone.parent() {
                Some(parent) => local.concat(&Matrix::from_rows(inverses[parent])),
                None => local,
            });
        }
    }

    fn poses(&self, poses: &mut [BonePose]) {
        let inverse_scale = self.contents.inverse_scale();
        if self.frames == 0 {
            for (joint, out) in self.joints.iter().zip(poses) {
                *out = pose(joint.origin.map(|x| inverse_scale * x), joint.rotation);
            }
            return;
        }
        let mut numbers = self.numbers.iter().map(|number| number.short(0));
        // If there are fewer of them than bones, C code doesn't leave gaps either.
        let count = self.frames * self.channels.len();
        for (channels, out) in self.channels.iter().cycle().take(count).zip(poses) {
            *out = channels.pose(&mut numbers, inverse_scale);
        }
    }
}

/// Joints, with the place of each name and the parent.
fn read_joints<const SIZE: usize>(joints: Little<SIZE>) -> Vec<(Joint, u32, i32)> {
    let read = |joint: Record<SIZE, false>| {
        // Version 1 doesn't have the fourth part of rotations.
        let rotation = if SIZE == 44 {
            with_fourth(joint.vector(20))
        } else {
            normalize_rotation(joint.floats(20))
        };
        let origin = joint.vector(8);
        (Joint { origin, rotation }, joint.uint(0), joint.int(4))
    };
    joints.iter().map(read).collect()
}

fn read_channels<const SIZE: usize>(poses: Little<SIZE>, count: usize) -> Vec<Channels> {
    let list = |pose: Record<SIZE, false>, at: usize| {
        std::array::from_fn(|i| {
            if i < count {
                pose.float(at + i * 4)
            } else {
                0.0
            }
        })
    };
    let read = |pose: Record<SIZE, false>| Channels {
        mask: pose.uint(4),
        offsets: list(pose, 8),
        scales: list(pose, 8 + count * 4),
        count,
    };
    poses.iter().map(read).collect()
}

fn read_bounds(frames: Little<32>) -> FrameBounds {
    let mut all = FrameBounds::default();
    for (i, frame) in frames.iter().enumerate() {
        let (mins, maxs) = (frame.vector(0), frame.vector(12));
        if i == 0 {
            (all.mins, all.maxs) = (mins, maxs);
        }
        for axis in 0..3 {
            if all.mins[axis] > mins[axis] {
                all.mins[axis] = mins[axis];
            }
            if all.maxs[axis] < maxs[axis] {
                all.maxs[axis] = maxs[axis];
            }
        }
        all.yaw_radius = larger(frame.float(24), all.yaw_radius);
        all.radius = larger(frame.float(28), all.radius);
    }
    all
}

/// Reads a list, if it is there.
fn copy<const SIZE: usize, T>(
    list: Option<Little<SIZE>>,
    out: &mut [T],
    read: impl Fn(Record<SIZE, false>) -> T,
) {
    if let Some(list) = list {
        for (out, record) in out.iter_mut().zip(list.iter()) {
            *out = read(record);
        }
    }
}

impl SkeletalFile for Iqm<'_> {
    fn contents(&self) -> &Skeletal<'_> {
        &self.contents
    }

    fn read(&self, parts: &mut Parts) -> Vec<Weights> {
        self.inverses(parts.inverses);
        self.poses(parts.poses);
        copy(Some(self.elements), parts.elements, |triangle| {
            std::array::from_fn(|i| triangle.int(i * 4))
        });
        let lists = &self.lists;
        copy(lists.positions, parts.positions, |v| v.vector(0));
        copy(lists.texcoords, parts.texcoords, |v| v.floats(0));
        copy(lists.normals, parts.normals, |v| v.vector(0));
        if self.contents.tangents {
            let [tangents, bitangents] = &mut parts.tangents;
            copy(lists.tangents, tangents, |v| v.vector(0));
            let normals = parts.normals.iter();
            let mut normals = normals.zip(&**tangents);
            for (out, record) in bitangents
                .iter_mut()
                .zip(lists.tangents.iter().flat_map(|x| x.iter()))
            {
                if let Some((&normal, &tangent)) = normals.next() {
                    *out = bitangent(normal, tangent, record.float(12) < 0.0);
                }
            }
        }
        if lists.colors.is_some() {
            copy(lists.colors, parts.colors, |v| v.floats(0));
        } else {
            copy(lists.byte_colors, parts.colors, |v| {
                v.bytes(0).map(|x: u8| f32::from(x) * (1.0 / 255.0))
            });
        }

        let bones = self.contents.bones.len();
        let mut combinations = Combinations::new(bones);
        if let Some((list, influences)) = lists.weights() {
            let [bones_out, influences_out] = &mut parts.influences;
            let out = parts
                .blends
                .iter_mut()
                .zip(bones_out.iter_mut().zip(&mut **influences_out));
            for ((blend, out), (list, influences)) in out.zip(list.iter().zip(influences.iter())) {
                let (mut list, influences) = (list.bytes::<4>(0), influences.bytes(0));
                for (i, bone) in list.iter_mut().enumerate() {
                    // The first bone replaces others.
                    let used = i == 0 || influences[i] > 0;
                    if used && bones > 0 && usize::from(*bone) >= bones {
                        *bone = 0;
                    }
                }
                *blend = combinations.add(Weights {
                    bones: list,
                    influences,
                });
                (*out.0, *out.1) = (list, influences);
            }
        }
        combinations.list
    }
}
