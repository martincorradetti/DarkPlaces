//! Models of Quake (MDL), which have all vertices for each frame.

use dp_math::vector::Vec3;

use super::read::{File, Table};
use super::{Problem, Scene, fixed};
use crate::triangles::Triangle;

type Little<'a, const SIZE: usize> = Table<'a, SIZE, false>;

/// `trivertx_t`: a position between those of the smallest box around the frame, or around all of
/// them, and the number of a normal.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ByteVertex {
    /// The position.
    pub position: [u8; 3],
    /// The number of the normal.
    pub normal: u8,
}

impl ByteVertex {
    pub(super) fn new([x, y, z, normal]: [u8; 4]) -> Self {
        Self {
            position: [x, y, z],
            normal,
        }
    }
}

/// One look of a model, which can be an animation of several images.
#[derive(Clone, Debug)]
pub struct Skin<'a> {
    /// The images, by the colors of Quake.
    pub images: Vec<&'a [u8]>,
    /// How many of them are shown in a second.
    pub frame_rate: f32,
    /// What to print after the name of the model.
    pub warning: Option<String>,
}

/// A model of this format.
#[derive(Clone, Debug)]
pub struct Mdl<'a> {
    /// The scale of positions, and what is added to them.
    pub scale: [Vec3; 2],
    /// The size of images.
    pub skin_size: [i32; 2],
    /// Whether animations of several of these start at the same time.
    pub sync: i32,
    /// `MF_` bits.
    pub flags: i32,
    /// All looks.
    pub skins: Vec<Skin<'a>>,
    /// All animations.
    pub scenes: Vec<Scene<'a>>,
    /// What to print about them after the name of the model.
    pub frame_warnings: Vec<String>,
    /// The number of vertices in the file.
    pub vertex_count: i32,
    /// All triangles, see [`split_vertices`](Self::split_vertices).
    pub elements: Vec<Triangle>,
    /// Where vertices are on the texture.
    pub texcoords: Vec<[f32; 2]>,
    file_triangles: Little<'a, 16>,
    file_texcoords: Little<'a, 12>,
    /// The number of each vertex in the file.
    vertices: Vec<usize>,
    /// The vertices of all frames in the file.
    frames: Vec<Little<'a, 4>>,
}

/// Reads whether something is a group, then the number of its parts and the rest of `SIZE` bytes,
/// and then how long they are shown. Returns the number of parts, and the time for the first one.
fn read_group<const SIZE: usize>(file: &mut File<false>) -> Option<(usize, f32)> {
    if file.next::<4>()?.int(0) == 0 {
        return Some((1, 0.1));
    }
    let count = file.next::<SIZE>()?.int(0);
    // If it is empty, this is what comes next in the file.
    let interval = file.record::<4>(0).map_or(0.1, |record| record.float(0));
    file.take::<4>(count.into())?;
    Some((usize::try_from(count).ok()?, interval))
}

/// How many are shown in a second, and what to print after the name of the model if that is wrong.
fn frame_rate(interval: f32) -> (f32, Option<String>) {
    if interval < 0.01 {
        let interval = fixed(interval);
        let text = format!(" has an invalid interval {interval}, changing to 0.1\n");
        return (1.0 / 0.1, Some(text));
    }
    (1.0 / interval, None)
}

impl<'a> Mdl<'a> {
    /// Reads a file.
    pub fn open(bytes: &'a [u8]) -> Result<Self, Problem> {
        let mut file = File::<false>(bytes);
        let header = file.next::<84>().ok_or_else(Problem::damaged)?;
        let version = header.int(4);
        if version != 6 {
            let text = format!(" has wrong version number ({version} should be 6)");
            return Err(Problem::model(text));
        }
        let check = |at: usize, end: i32| match header.int(at) {
            number if (0..end).contains(&number) => Ok(number),
            number => Err(Problem {
                before: "model ",
                ..Problem::model(format!(
                    " has an invalid ##VALUE ({number} exceeds 0 - {end})"
                ))
            }),
        };
        let skin_count = check(48, 65536)?;
        let skin_size = [check(52, 65536)?, check(56, 65536)?];
        let vertex_count = check(60, 65536)?;
        let triangle_count = check(64, 65536)?;
        let frame_count = check(68, 65536)?;
        let sync = check(72, 2)?;

        let mut frame_warnings = Vec::new();
        let mut open = || {
            let mut skins = Vec::new();
            for _ in 0..skin_count {
                let size = usize::try_from(skin_size[0].checked_mul(skin_size[1])?).ok()?;
                let (count, interval) = read_group::<4>(&mut file)?;
                let images = (0..count).map(|_| file.take_bytes(size));
                let images = images.collect::<Option<_>>()?;
                let (frame_rate, warning) = frame_rate(interval);
                skins.push(Skin {
                    images,
                    frame_rate,
                    warning,
                });
            }
            let texcoords = file.take::<12>(vertex_count.into())?;
            let triangles = file.take::<16>(triangle_count.into())?;
            let mut scenes = Vec::new();
            let mut frames = Vec::new();
            for _ in 0..frame_count {
                let (count, interval) = read_group::<12>(&mut file)?;
                let (frame_rate, warning) = frame_rate(interval);
                frame_warnings.extend(warning);
                let name = file.record::<24>(0);
                scenes.push(Scene {
                    name: name.map_or(&b""[..], |frame| frame.text(8, 16)).into(),
                    first_frame: frames.len() as i32,
                    frame_count: count as i32,
                    loops: true,
                    frame_rate,
                });
                for _ in 0..count {
                    file.next::<24>()?;
                    frames.push(file.take::<4>(vertex_count.into())?);
                }
            }
            Some((skins, texcoords, triangles, scenes, frames))
        };
        let (skins, texcoords, triangles, scenes, frames) = open().ok_or_else(Problem::damaged)?;
        if vertex_count == 0 && triangle_count > 0 {
            return Err(Problem::damaged());
        }

        Ok(Self {
            scale: [header.vector(8), header.vector(20)],
            skin_size,
            sync,
            flags: header.int(76),
            skins,
            scenes,
            frame_warnings,
            vertex_count,
            elements: triangles
                .iter()
                .map(|triangle| [4, 8, 12].map(|at| triangle.int(at)))
                .collect(),
            texcoords: Vec::new(),
            file_triangles: triangles,
            file_texcoords: texcoords,
            vertices: Vec::new(),
            frames,
        })
    }

    /// The number of frames.
    pub fn pose_count(&self) -> usize {
        self.frames.len()
    }

    /// Changes `elements` from the vertices in the file to those that are in use, and finds the
    /// texture coordinates of these. All elements must be lower than `vertex_count`.
    ///
    /// A vertex where the front and the back of the texture meet has different ones for each, so
    /// it becomes two.
    pub fn split_vertices(&mut self) {
        let count = self.vertex_count as usize;
        let texcoords: Vec<_> = self
            .file_texcoords
            .iter()
            .map(|vertex| (vertex.int(0) != 0, [vertex.int(4), vertex.int(8)]))
            .collect();
        let corners = self
            .file_triangles
            .iter()
            .flat_map(|triangle| [triangle.int(0) == 0; 3]);
        let elements = self.elements.as_flattened_mut();
        let mut used = vec![false; count * 2];
        for (element, back) in elements.iter_mut().zip(corners) {
            if back && texcoords[*element as usize].0 {
                *element += self.vertex_count;
            }
            used[*element as usize] = true;
        }
        let mut numbers = vec![0; used.len()];
        for (i, _) in used.iter().enumerate().filter(|&(_, &used)| used) {
            numbers[i] = self.vertices.len() as i32;
            let (_, texcoord) = texcoords[i % count];
            let scale = self.skin_size.map(|size| (1.0 / f64::from(size)) as f32);
            let [mut s, t] = std::array::from_fn(|axis| texcoord[axis] as f32 * scale[axis]);
            if i >= count {
                s = (f64::from(s) + 0.5) as f32;
            }
            self.texcoords.push([s, t]);
            self.vertices.push(i % count);
        }
        for element in elements {
            *element = numbers[*element as usize];
        }
    }

    /// Reads the vertices of all frames. There must be space for these.
    pub fn read_vertices(&self, out: &mut [ByteVertex]) {
        let vertices = self.frames.iter().flat_map(|frame| {
            let vertex = |&i: &usize| frame.get(i).map(|vertex| ByteVertex::new(vertex.bytes(0)));
            self.vertices
                .iter()
                .map(move |i| vertex(i).unwrap_or_default())
        });
        for (out, vertex) in out.iter_mut().zip(vertices) {
            *out = vertex;
        }
    }
}
