//! Models of Quake 2 (MD2), which have all vertices for each frame.

use dp_math::vector::Vec3;

use super::mdl::ByteVertex;
use super::read::{File, Table};
use super::{Problem, Scene, Subject, Warn, is_possible};
use crate::triangles::Triangle;

type Little<'a, const SIZE: usize> = Table<'a, SIZE, false>;

/// A model of this format.
#[derive(Clone, Debug)]
pub struct Md2<'a> {
    /// The names of the materials.
    pub skins: Vec<&'a [u8]>,
    /// All frames, as animations.
    pub scenes: Vec<Scene<'a>>,
    /// For each frame the scale of positions, and what is added to them.
    pub scales: Vec<[Vec3; 2]>,
    /// All triangles.
    pub elements: Vec<Triangle>,
    /// For each vertex the numbers of its position and texture coordinates in the file.
    vertices: Vec<[u16; 2]>,
    file_texcoords: Little<'a, 4>,
    skin_size: [i32; 2],
    /// The positions for each frame.
    frames: Vec<Little<'a, 4>>,
}

/// Gives each combination of a position and texture coordinates a number.
struct Pairs {
    /// The last one for each hash, and the one before each.
    heads: Vec<Option<u32>>,
    before: Vec<Option<u32>>,
    pairs: Vec<[u16; 2]>,
}

impl Pairs {
    fn number(&mut self, pair: [u16; 2]) -> i32 {
        let hash = usize::from((pair[0] << 8).wrapping_add(pair[1]));
        let mut place = self.heads[hash];
        while let Some(i) = place {
            if self.pairs[i as usize] == pair {
                return i as i32;
            }
            place = self.before[i as usize];
        }
        let new = self.pairs.len() as u32;
        self.pairs.push(pair);
        self.before.push(self.heads[hash].replace(new));
        new as i32
    }
}

impl<'a> Md2<'a> {
    /// Reads a file.
    pub fn open(bytes: &'a [u8], warn: Warn) -> Result<Self, Problem> {
        let file = File::<false>(bytes);
        let header = file.record::<68>(0).ok_or_else(Problem::damaged)?;
        let version = header.int(4);
        if version != 8 {
            let text = format!(" has wrong version number ({version} should be 8)");
            return Err(Problem::model(text));
        }
        let check = |at: usize, first: i32, last: i32, what: &str| match header.int(at) {
            count if (first..=last).contains(&count) => Ok(count),
            count => Err(Problem::model(format!(
                " has invalid number of {what}: {count}"
            ))),
        };
        let triangle_count = check(32, 1, 65536, "triangles")?;
        let position_count = check(24, 1, 65536, "vertices")?;
        let frame_count = check(40, 1, 65536, "frames")?;
        let skin_count = check(20, 0, 256, "skins")?;
        let end = header.int(64);
        let is_wrong = |at: usize| !(1..end).contains(&header.int(at));
        if skin_count >= 1 && is_wrong(44) || [48, 52, 56, 60].into_iter().any(is_wrong) {
            return Err(Problem::model(" is not a valid model"));
        }
        let texcoord_count = header.int(28);

        let find = || {
            let skins = file.table::<64>(header.int(44).into(), skin_count.into())?;
            // If there are none, the first one is still in use.
            let texcoords = file.table::<4>(header.int(48).into(), texcoord_count.max(1).into())?;
            let triangles = file.table::<12>(header.int(52).into(), triangle_count.into())?;
            let mut rest = file.from(header.int(56).into());
            let (mut scenes, mut scales) = (Vec::new(), Vec::new());
            let mut frames = Vec::new();
            for i in 0..frame_count {
                let frame = rest.next::<40>()?;
                scenes.push(Scene::frame(frame.text(24, 16), i as usize));
                scales.push([frame.vector(0), frame.vector(12)]);
                frames.push(rest.take::<4>(position_count.into())?);
            }
            Some((skins, texcoords, triangles, scenes, scales, frames))
        };
        let (skins, texcoords, triangles, scenes, scales, frames) =
            find().ok_or_else(Problem::damaged)?;

        let mut pairs = Pairs {
            heads: vec![None; 1 << 16],
            before: Vec::new(),
            pairs: Vec::new(),
        };
        let mut limit = |i: usize, what: &str, number: u16, count: i32| {
            if i32::from(number) < count {
                return number;
            }
            let text = format!(
                " has an invalid {what} index ({number}) on triangle {i}, resetting to 0\n"
            );
            warn(Subject::Model, &text);
            0
        };
        let mut elements = Vec::with_capacity(triangles.len());
        for (i, triangle) in triangles.iter().enumerate() {
            elements.push([0, 2, 4].map(|at| {
                let position = limit(i, "xyz", triangle.short(at), position_count);
                let texcoord = limit(i, "st", triangle.short(6 + at), texcoord_count);
                pairs.number([position, texcoord])
            }));
        }
        // For each vertex of each frame, the directions of the texture's axes need the most.
        if !is_possible(pairs.pairs.len(), frames.len(), 6) {
            return Err(Problem::damaged());
        }
        Ok(Self {
            skins: skins.iter().map(|skin| skin.text(0, 64)).collect(),
            scenes,
            scales,
            elements,
            vertices: pairs.pairs,
            file_texcoords: texcoords,
            skin_size: [header.int(8), header.int(12)],
            frames,
        })
    }

    /// The number of vertices.
    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    /// Reads where vertices are on the texture.
    pub fn read_texcoords(&self, out: &mut [[f32; 2]], warn: Warn) {
        let scale = self.skin_size.map(|size| 1.0 / size as f32);
        for (i, (out, vertex)) in out.iter_mut().zip(&self.vertices).enumerate() {
            let texcoord = self.file_texcoords.get(vertex[1].into());
            let place = |at: usize| texcoord.map_or(0, |texcoord| texcoord.short(at) as i16);
            let [mut s, mut t] = [0, 2].map(|at| i32::from(place(at)));
            let [width, height] = self.skin_size;
            if s < 0 || s >= width || t < 0 || t >= height {
                let text = format!(
                    " has an invalid skin coordinate ({s} {t}) on vert {i}, changing to 0 0\n"
                );
                warn(Subject::Model, &text);
                (s, t) = (0, 0);
            }
            *out = [s as f32 * scale[0], t as f32 * scale[1]];
        }
    }

    /// Reads the vertices of all frames. There must be space for these.
    pub fn read_vertices(&self, out: &mut [ByteVertex]) {
        let vertices = self.frames.iter().flat_map(|frame| {
            self.vertices.iter().map(move |&[position, _]| {
                let vertex = frame.get(position.into());
                vertex.map_or_else(ByteVertex::default, |vertex| {
                    ByteVertex::new(vertex.bytes(0))
                })
            })
        });
        for (out, vertex) in out.iter_mut().zip(vertices) {
            *out = vertex;
        }
    }
}
