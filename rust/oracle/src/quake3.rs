//! Random maps in the format of Quake 3.

use crate::Rng;

/// The parts of a file, in this order.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(missing_docs)]
pub enum Lump {
    Entities,
    Textures,
    Planes,
    Nodes,
    Leafs,
    LeafFaces,
    LeafBrushes,
    Models,
    Brushes,
    Sides,
    Vertices,
    Elements,
    Effects,
    Faces,
    Lightmaps,
    LightGrid,
    Visibility,
    Advertisements,
}

/// A map, as in a file.
#[derive(Clone, Debug)]
pub struct Map {
    /// 46, 47 or 48.
    pub version: i32,
    /// The data of each part.
    pub lumps: Vec<Vec<u8>>,
}

/// How a map is made.
#[derive(Clone, Debug)]
pub struct Options {
    /// The version of the format.
    pub version: i32,
    /// How often rooms are divided.
    pub depth: usize,
    /// The number of brushes.
    pub brushes: usize,
    /// The number of flat surfaces and those with any triangles.
    pub faces: usize,
    /// The number of curves.
    pub curves: usize,
    /// The number of images with light.
    pub lightmaps: usize,
    /// Whether every second one of them has directions, as much as the images show.
    pub directions: bool,
    /// Whether some surfaces are wrong.
    pub odd: bool,
    /// What the world says about itself.
    pub entities: Vec<u8>,
    /// How far apart the samples of light are.
    pub cell: [f32; 3],
    /// How many more samples there are than necessary, or nothing if there aren't any.
    pub samples: Option<isize>,
    /// Whether the map says what is visible.
    pub visibility: bool,
}

/// Values of a structure.
trait Put {
    fn ints(&mut self, values: &[i32]);
    fn floats(&mut self, values: &[f32]);
    fn name(&mut self, name: &str);
}

impl Put for Vec<u8> {
    fn ints(&mut self, values: &[i32]) {
        self.extend(values.iter().flat_map(|x| x.to_le_bytes()));
    }

    fn floats(&mut self, values: &[f32]) {
        self.extend(values.iter().flat_map(|x| x.to_le_bytes()));
    }

    fn name(&mut self, name: &str) {
        let end = self.len() + 64;
        self.extend(name.bytes());
        self.resize(end, 0);
    }
}

/// One for a surface.
struct Face {
    texture: i32,
    effect: i32,
    kind: i32,
    vertices: [i32; 2],
    elements: [i32; 2],
    lightmap: i32,
    /// The box of curves that belong together.
    group: [f32; 6],
    grid: [i32; 2],
}

/// A map that isn't complete yet.
struct Builder<'a> {
    rng: &'a mut Rng,
    lumps: Vec<Vec<u8>>,
    /// How many of each kind there are.
    planes: i32,
    nodes: Vec<[i32; 9]>,
    leafs: Vec<[f32; 6]>,
    vertices: i32,
    elements: i32,
    faces: Vec<Face>,
}

impl Builder<'_> {
    fn lump(&mut self, lump: Lump) -> &mut Vec<u8> {
        &mut self.lumps[lump as usize]
    }

    /// A number up to `size` in any direction.
    fn any(&mut self, size: f64) -> f32 {
        (self.rng.signed() * size) as f32
    }

    fn below(&mut self, count: usize) -> i32 {
        self.rng.below(count) as i32
    }

    /// Adds a plane, and the opposite one.
    fn plane(&mut self, normal: [f32; 3], distance: f32) -> i32 {
        let [x, y, z] = normal;
        let planes = self.lump(Lump::Planes);
        planes.floats(&[x, y, z, distance, -x, -y, -z, -distance]);
        self.planes += 2;
        self.planes - 2
    }

    /// Divides a room. Returns the number of the node or leaf.
    fn divide(&mut self, bounds: [f32; 6], depth: usize) -> i32 {
        if depth == 0 || self.rng.below(12) == 0 {
            self.leafs.push(bounds);
            return -(self.leafs.len() as i32);
        }
        let axis = self.rng.below(3);
        let middle = (bounds[axis] + bounds[axis + 3]) / 2.0;
        let middle = (middle + self.any(20.0)).round();
        let mut normal = [0.0; 3];
        normal[axis] = 1.0;
        if self.rng.below(8) == 0 {
            normal = [0.6, 0.0, 0.8];
        }
        let plane = self.plane(normal, middle) + self.below(2);
        let [a, b, c, d, e, f] = bounds.map(|x| x as i32);
        let index = self.nodes.len();
        self.nodes.push([plane, 0, 0, a, b, c, d, e, f]);
        let (mut front, mut back) = (bounds, bounds);
        front[axis] = middle;
        back[axis + 3] = middle;
        self.nodes[index][1] = self.divide(front, depth - 1);
        self.nodes[index][2] = self.divide(back, depth - 1);
        index as i32
    }

    fn vertex(&mut self, position: [f32; 3], [s, t]: [f32; 2]) {
        let mut normal = [0; 3].map(|_: i32| self.any(1.0));
        if self.rng.below(4) > 0 {
            normal = [0.0, 0.0, 1.0];
        }
        let color = self.rng.bits().to_le_bytes();
        let vertices = self.lump(Lump::Vertices);
        vertices.floats(&position);
        vertices.floats(&[s * 3.0, t * 5.0, s, t]);
        vertices.floats(&normal);
        vertices.extend(&color[..4]);
        self.vertices += 1;
    }

    /// Adds a surface whose vertices and triangles were added since these numbers.
    fn face(&mut self, options: &Options, kind: i32, first: [i32; 2]) -> &mut Face {
        let texture = self.below(6);
        let effect = self.below(8) - 5;
        let lightmap = match self.rng.below(8) {
            0 => -1 - self.below(3),
            1 if options.odd => self.below(20),
            _ if options.lightmaps == 0 => -1,
            _ if options.directions => self.below(options.lightmaps.div_ceil(2)) * 2,
            _ => self.below(options.lightmaps),
        };
        self.faces.push(Face {
            texture,
            effect: effect.max(-1),
            kind,
            vertices: [first[0], self.vertices - first[0]],
            elements: [first[1], self.elements - first[1]],
            lightmap,
            group: [0.0; 6],
            grid: [0; 2],
        });
        self.faces.last_mut().unwrap()
    }

    /// A surface with triangles.
    fn triangles(&mut self, options: &Options) {
        let first = [self.vertices, self.elements];
        let count = 3 + self.below(6);
        let middle = [0; 3].map(|_: i32| self.any(200.0));
        let is_flat = self.rng.below(2) == 0;
        for i in 0..count {
            let angle = i as f32 * std::f32::consts::TAU / count as f32;
            let [s, t] = [angle.cos(), angle.sin()];
            let height = if is_flat { 0.0 } else { self.any(30.0) };
            let position = [
                middle[0] + s * 40.0,
                middle[1] + t * 40.0,
                middle[2] + height,
            ];
            self.vertex(position, [s * 0.5 + 0.5, t * 0.5 + 0.5]);
        }
        let mut elements: Vec<i32> = (2..count).flat_map(|i| [0, i - 1, i]).collect();
        if options.odd && self.rng.below(10) == 0 {
            // It isn't one of this surface.
            let place = self.rng.below(elements.len());
            elements[place] = count + self.below(3);
        }
        self.lump(Lump::Elements).ints(&elements);
        self.elements += elements.len() as i32;
        self.face(options, if is_flat { 1 } else { 3 }, first);
    }

    /// Up to four curves. Each one continues the one before it.
    fn curves(&mut self, options: &Options) {
        let size = [3 + self.below(4) * 2, 3 + self.below(3) * 2];
        let middle = [0; 3].map(|_: i32| self.any(200.0));
        let is_sharp = self.rng.below(5) == 0;
        let height = [4.0, 60.0][self.rng.below(2)];
        let rows: Vec<Vec<[f32; 3]>> = (0..size[1])
            .map(|y| {
                let point = |x: i32| {
                    let up = if is_sharp { 0.0 } else { self.any(height) };
                    let [x, y] = [x, y].map(|x| x as f32 * 16.0);
                    [middle[0] + x, middle[1] + y, middle[2] + up]
                };
                (0..size[0]).map(point).collect()
            })
            .collect();
        let mut group = [0.0; 6];
        for i in 0..3 {
            group[i] = middle[i] - 300.0;
            group[i + 3] = middle[i] + 300.0;
        }
        let mut all = vec![rows];
        for _ in 0..self.rng.below(4) {
            // It shares the last row, so how fine it is can change all others.
            let last = all.last().unwrap().last().unwrap().clone();
            let height = [20.0, 150.0][self.rng.below(2)];
            let mut next = |i: i32| -> Vec<[f32; 3]> {
                let up = self.any(20.0);
                let mut lift = |&[x, y, z]: &[f32; 3]| {
                    let up = if height > 100.0 { self.any(height) } else { up };
                    [x, y + i as f32 * 16.0, z + up]
                };
                last.iter().map(&mut lift).collect()
            };
            let more: Vec<_> = (1..3).map(&mut next).collect();
            all.push([vec![last.clone()], more].concat());
        }
        for rows in all {
            let first = [self.vertices, self.elements];
            let size = [rows[0].len() as i32, rows.len() as i32];
            for (y, row) in rows.iter().enumerate() {
                for (x, &point) in row.iter().enumerate() {
                    let place = [
                        x as f32 / (size[0] - 1) as f32,
                        y as f32 / (size[1] - 1) as f32,
                    ];
                    self.vertex(point, place);
                }
            }
            let face = self.face(options, 2, first);
            face.group = group;
            face.grid = size;
        }
    }

    /// A box, sometimes with another side.
    fn brush(&mut self) {
        let first = (self.lump(Lump::Sides).len() / 4) as i32;
        let middle = [0; 3].map(|_: i32| self.any(200.0).round());
        let size = [0; 3].map(|_: i32| 4.0 + self.any(1.0).abs() * 60.0);
        let mut planes = Vec::new();
        for axis in 0..3 {
            for sign in [1.0, -1.0] {
                let mut normal = [0.0; 3];
                normal[axis] = sign;
                planes.push(self.plane(normal, middle[axis] * sign + size[axis]));
            }
        }
        if self.rng.below(3) == 0 {
            let normal = [0.6, 0.0, 0.8];
            let distance = middle[0] * 0.6 + middle[2] * 0.8;
            let distance = distance + self.any(5.0);
            planes.push(self.plane(normal, distance));
        }
        if self.rng.below(20) == 0 {
            // It isn't closed.
            planes.truncate(5);
        }
        // The caller knows how many numbers a side has.
        for &plane in &planes {
            let texture = self.below(6);
            self.lump(Lump::Sides).ints(&[plane, texture]);
        }
        let texture = self.below(6);
        let brushes = self.lump(Lump::Brushes);
        brushes.ints(&[first / 2, planes.len() as i32, texture]);
    }

    /// Surfaces that aren't used, or not complete.
    fn odd_faces(&mut self, options: &Options) {
        for kind in 0..14 {
            if self.rng.below(3) == 0 {
                continue;
            }
            self.triangles(options);
            let most = [self.vertices, self.elements];
            let face = self.faces.last_mut().unwrap();
            match kind {
                0 => face.kind = 0,
                1 => face.kind = 5,
                2 => face.texture = 6,
                3 => face.texture = -1,
                4 => face.kind = 4,
                5 => face.elements[1] -= 1,
                6 => face.vertices[0] = -1,
                7 => face.vertices[1] = most[0] - face.vertices[0] + 1,
                8 => face.elements[0] = -3,
                9 => face.elements[0] = most[1],
                10 => face.effect = 9,
                11 => face.effect = -4,
                12 => (face.kind, face.grid) = (2, [3, 4]),
                _ => face.elements[1] = 0,
            }
        }
    }
}

/// A random list of numbers below `count`. Returns where it starts, and how many there are.
fn some(rng: &mut Rng, list: &mut Vec<u8>, count: usize) -> [i32; 2] {
    let first = (list.len() / 4) as i32;
    let used = if count == 0 { 0 } else { rng.below(6) };
    for _ in 0..used {
        list.ints(&[rng.below(count) as i32]);
    }
    [first, used as i32]
}

impl Map {
    /// Makes a random one.
    pub fn new(rng: &mut Rng, options: &Options) -> Self {
        let mut new = Builder {
            rng,
            lumps: vec![Vec::new(); 18],
            planes: 0,
            nodes: Vec::new(),
            leafs: Vec::new(),
            vertices: 0,
            elements: 0,
            faces: Vec::new(),
        };
        new.lump(Lump::Entities).extend(&options.entities);

        for i in 0..6 {
            let flags = 1 << new.rng.below(20);
            let contents = [1, 0x20, 0x10001, 0x2000_0020, 0, new.rng.bits() as i32][i];
            let textures = new.lump(Lump::Textures);
            textures.name(&format!("textures/some/thing{i}"));
            textures.ints(&[flags, contents]);
        }
        for _ in 0..options.brushes {
            new.brush();
        }
        if options.version == 48 {
            // Each side has another number.
            let sides = std::mem::take(new.lump(Lump::Sides));
            for side in sides.chunks_exact(8) {
                let flags = new.below(1000);
                let sides = new.lump(Lump::Sides);
                sides.extend(side);
                sides.ints(&[flags]);
            }
        }
        for i in 0..3 {
            let brush = match new.rng.below(4) {
                0 => -1,
                1 if options.odd => 1000,
                _ => new.below(options.brushes.max(1)),
            };
            let effects = new.lump(Lump::Effects);
            effects.name(&format!("effects/fog{i}"));
            effects.ints(&[brush, 5]);
        }
        for i in 0..options.faces.max(options.curves) {
            if i < options.faces {
                new.triangles(options);
            }
            if i < options.curves {
                new.curves(options);
            }
        }
        // The rest is in no model.
        let used = new.faces.len();
        if options.odd {
            new.odd_faces(options);
        }

        let size = 256.0;
        if new.divide([-size, -size, -size, size, size, size], options.depth) < 0 {
            // A map always has a node.
            new.leafs.clear();
            new.divide([-size, -size, -size, size, size, size], 1);
            if new.nodes.is_empty() {
                let leaf = new.leafs[0];
                new.leafs.push(leaf);
                let plane = new.plane([0.0, 0.0, 1.0], 0.0);
                new.nodes.push([plane, -1, -2, -9, -9, -9, 9, 9, 9]);
            }
        }
        for node in std::mem::take(&mut new.nodes) {
            new.lump(Lump::Nodes).ints(&node);
        }
        let leafs = std::mem::take(&mut new.leafs);
        for (i, bounds) in leafs.iter().enumerate() {
            let cluster = if new.rng.below(5) == 0 { -1 } else { i as i32 };
            let faces = &mut new.lumps[Lump::LeafFaces as usize];
            let faces = some(new.rng, faces, used);
            let brushes = &mut new.lumps[Lump::LeafBrushes as usize];
            let brushes = some(new.rng, brushes, options.brushes);
            let area = new.below(3);
            let bounds = bounds.map(|x| x as i32);
            let leafs = new.lump(Lump::Leafs);
            leafs.ints(&[cluster, area]);
            leafs.ints(&bounds);
            leafs.ints(&faces);
            leafs.ints(&brushes);
        }

        let count = 1 + new.rng.below(4);
        let (mut face, mut brush) = (0, 0);
        let mut world = [[0.0; 3]; 2];
        for i in 0..count {
            let part = |rng: &mut Rng, first: usize, all: usize| match i + 1 == count {
                true => all - first,
                false => rng.below(all - first + 1),
            };
            let faces = part(new.rng, face, used);
            let brushes = part(new.rng, brush, options.brushes);
            let mins = [0; 3].map(|_: i32| -20.0 - new.any(80.0).abs());
            let maxs = [0; 3].map(|_: i32| 20.0 + new.any(80.0).abs());
            if i == 0 {
                world = [mins, maxs];
            }
            let models = new.lump(Lump::Models);
            models.floats(&mins);
            models.floats(&maxs);
            models.ints(&[face, faces, brush, brushes].map(|x| x as i32));
            face += faces;
            brush += brushes;
        }

        if let Some(more) = options.samples {
            let axis = |i: usize| {
                let scale = 1.0 / options.cell[i];
                let first = (world[0][i] * scale).ceil() as isize;
                ((world[1][i] * scale).floor() as isize - first + 1).max(0)
            };
            let count = (axis(0) * axis(1) * axis(2) + more).max(0);
            for _ in 0..count {
                let sample = new.rng.bits().to_le_bytes();
                new.lump(Lump::LightGrid).extend(sample);
            }
        }
        for i in 0..options.lightmaps {
            let (color, mut seed) = (new.rng.bits(), new.rng.bits() as u32 | 1);
            let is_empty = options.directions && i == 1;
            let pixel = |i: usize| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (seed >> 24) as u8;
                if is_empty {
                    0
                } else {
                    noise & color.to_le_bytes()[i % 3]
                }
            };
            let lightmaps = new.lump(Lump::Lightmaps);
            lightmaps.extend((0..128 * 128 * 3).map(pixel));
        }
        if options.visibility {
            let clusters = leafs.len();
            let size = clusters.div_ceil(8) + new.rng.below(3);
            let more = new.rng.below(2) * 5;
            let bits: Vec<u8> = (0..clusters * size + more)
                .map(|_| new.rng.bits() as u8)
                .collect();
            let visibility = new.lump(Lump::Visibility);
            visibility.ints(&[clusters as i32, size as i32]);
            visibility.extend(bits);
        }
        for face in std::mem::take(&mut new.faces) {
            let faces = new.lump(Lump::Faces);
            faces.ints(&[face.texture, face.effect, face.kind]);
            faces.ints(&face.vertices);
            faces.ints(&face.elements);
            faces.ints(&[face.lightmap, 0, 0, 128, 128, 1, 2, 3]);
            faces.floats(&face.group);
            faces.ints(&[4, 5, 6]);
            faces.ints(&face.grid);
        }
        Self {
            version: options.version,
            lumps: new.lumps,
        }
    }

    /// Reads the parts of a file, if it is such a map.
    pub fn from_file(file: &[u8]) -> Option<Self> {
        let int = |place: usize| -> Option<i32> {
            Some(i32::from_le_bytes(
                file.get(place..place + 4)?.try_into().unwrap(),
            ))
        };
        let version = int(4)?;
        if !file.starts_with(b"IBSP") || !(46..=48).contains(&version) {
            return None;
        }
        let count = if version == 47 { 18 } else { 17 };
        let lump = |i: usize| {
            let [first, size] = [int(8 + i * 8)?, int(12 + i * 8)?].map(|x| x as usize);
            Some(file.get(first..first + size)?.to_vec())
        };
        let mut lumps = (0..count).map(lump).collect::<Option<Vec<_>>>()?;
        lumps.resize(18, Vec::new());
        Some(Self { version, lumps })
    }

    /// The contents of a part.
    pub fn lump(&mut self, lump: Lump) -> &mut Vec<u8> {
        &mut self.lumps[lump as usize]
    }

    /// Changes a number in a part.
    pub fn set(&mut self, lump: Lump, place: usize, value: i32) {
        self.lump(lump)[place..place + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// The whole file.
    pub fn file(&self) -> Vec<u8> {
        let count = if self.version == 47 { 18 } else { 17 };
        let mut file = b"IBSP".to_vec();
        file.ints(&[self.version]);
        let mut place = file.len() + count * 8;
        for lump in &self.lumps[..count] {
            file.ints(&[place as i32, lump.len() as i32]);
            // Numbers have to be aligned.
            place += lump.len().next_multiple_of(4);
        }
        for lump in &self.lumps[..count] {
            file.extend(lump);
            file.resize(file.len().next_multiple_of(4), 0);
        }
        file
    }
}
