//! Random files of models that consist of triangles.

use crate::Rng;

/// How much a file has.
#[derive(Clone, Copy, Debug)]
pub struct Counts {
    /// The number of surfaces, for formats that have them.
    pub surfaces: usize,
    /// The number of vertices, of each surface where they are separate.
    pub vertices: usize,
    /// The number of triangles of each surface.
    pub triangles: usize,
    /// The number of bones or tags.
    pub bones: usize,
    /// The number of frames.
    pub frames: usize,
}

impl Counts {
    /// A few of everything.
    pub fn some(rng: &mut Rng) -> Self {
        Self {
            surfaces: 1 + rng.below(3),
            vertices: 3 + rng.below(20),
            triangles: 1 + rng.below(20),
            bones: 1 + rng.below(8),
            frames: 1 + rng.below(4),
        }
    }
}

/// The formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Format {
    Mdl,
    Md2,
    Md3,
    Zym,
    Dpm,
    Psk,
    Iqm,
}

impl Format {
    /// All of them.
    pub const ALL: [Self; 7] = [
        Self::Mdl,
        Self::Md2,
        Self::Md3,
        Self::Zym,
        Self::Dpm,
        Self::Psk,
        Self::Iqm,
    ];

    /// Makes a file, and a second one with animations if there is one.
    pub fn file(self, rng: &mut Rng, counts: Counts) -> (Vec<u8>, Option<Vec<u8>>) {
        let file = match self {
            Self::Mdl => mdl(rng, counts),
            Self::Md2 => md2(rng, counts),
            Self::Md3 => md3(rng, counts),
            Self::Zym => zym(rng, counts),
            Self::Dpm => dpm(rng, counts),
            Self::Psk => return psk(rng, counts),
            Self::Iqm => iqm(rng, counts),
        };
        (file, None)
    }
}

/// Bytes with numbers from the largest byte to the smallest if `BIG`.
#[derive(Default)]
struct Out<const BIG: bool>(Vec<u8>);

impl<const BIG: bool> Out<BIG> {
    fn ints(&mut self, numbers: &[i32]) {
        for number in numbers {
            self.0.extend(if BIG {
                number.to_be_bytes()
            } else {
                number.to_le_bytes()
            });
        }
    }

    fn int(&mut self, number: usize) {
        self.ints(&[number as i32]);
    }

    fn floats(&mut self, numbers: &[f32]) {
        self.ints(
            &numbers
                .iter()
                .map(|x| x.to_bits() as i32)
                .collect::<Vec<_>>(),
        );
    }

    fn short(&mut self, number: usize) {
        self.0.extend((number as u16).to_le_bytes());
    }

    fn text(&mut self, text: &str, size: usize) {
        let start = self.0.len();
        self.0.extend(text.bytes().take(size));
        self.0.resize(start + size, 0);
    }

    /// Puts where the next bytes are at a place that has a number already.
    fn here(&mut self, at: usize) {
        self.set(at, self.0.len());
    }

    fn set(&mut self, at: usize, number: usize) {
        let mut out = Self(Vec::new());
        out.int(number);
        self.0[at..at + 4].copy_from_slice(&out.0);
    }
}

fn floats<const N: usize>(rng: &mut Rng, scale: f64) -> [f32; N] {
    std::array::from_fn(|_| (rng.signed() * scale) as f32)
}

/// Mostly a number that is possible.
fn index(rng: &mut Rng, count: usize) -> usize {
    match rng.below(400) {
        0 => count + rng.below(5),
        _ => rng.below(count),
    }
}

fn name(rng: &mut Rng) -> String {
    let names = [
        "tag_weapon",
        "Tag_Head",
        "upper",
        "lower",
        "models/a.tga",
        "textures/common/nodraw",
        "a name with more than thirty-one letters is too long for some",
        "",
        "bone",
        "default",
    ];
    names[rng.below(names.len())].to_owned()
}

/// Seconds for a frame.
fn interval(rng: &mut Rng) -> f32 {
    [0.1, 0.05, 1.0, 0.009, 0.0, -1.0, 0.25, 0.1][rng.below(8)]
}

fn mdl(rng: &mut Rng, counts: Counts) -> Vec<u8> {
    let mut out = Out::<false>::default();
    let skins = 1 + rng.below(3);
    let size = [4 * rng.below(5), 1 + rng.below(8)];
    let version = if rng.below(60) == 0 { 5 } else { 6 };
    out.0.extend(b"IDPO");
    out.ints(&[version]);
    out.floats(&floats::<3>(rng, 1.0));
    out.floats(&floats::<7>(rng, 30.0));
    out.ints(&[skins, size[0], size[1], counts.vertices, counts.triangles].map(|x| x as i32));
    let sync = if rng.below(60) == 0 { 2 } else { rng.below(2) };
    out.ints(&[counts.frames as i32, sync as i32, rng.bits() as i32]);
    out.floats(&[1.0]);
    for _ in 0..skins {
        let images = group(rng, &mut out, 0);
        out.0.extend(rng.bytes(images * size[0] * size[1]));
    }
    for _ in 0..counts.vertices {
        let seam = if rng.below(3) == 0 { 0x20 } else { 0 };
        out.ints(&[seam, rng.below(300) as i32 - 20, rng.below(300) as i32 - 20]);
    }
    for _ in 0..counts.triangles {
        out.int(rng.below(2));
        for _ in 0..3 {
            let vertex = index(rng, counts.vertices);
            out.int(vertex);
        }
    }
    for _ in 0..counts.frames {
        for _ in 0..group(rng, &mut out, 8) {
            out.0.extend(rng.bytes(8));
            let name = name(rng);
            // The name ends with a zero.
            out.text(&name[..name.len().min(15)], 16);
            for _ in 0..counts.vertices {
                let [x, y, z] = [(); 3].map(|()| rng.bits() as u8);
                out.0.extend([x, y, z, rng.below(162) as u8]);
            }
        }
    }
    out.0
}

/// Starts one or a group of some, with `between` bytes in between. Returns how many.
fn group(rng: &mut Rng, out: &mut Out<false>, between: usize) -> usize {
    if rng.below(3) > 0 {
        out.int(0);
        return 1;
    }
    let count = 1 + rng.below(3);
    out.ints(&[1, count as i32]);
    out.0.extend(rng.bytes(between));
    for _ in 0..count {
        let interval = interval(rng);
        out.floats(&[interval]);
    }
    count
}

fn md2(rng: &mut Rng, counts: Counts) -> Vec<u8> {
    let mut out = Out::<false>::default();
    let skins = rng.below(3);
    let texcoords = 1 + rng.below(counts.vertices);
    let version = if rng.below(60) == 0 { 7 } else { 8 };
    out.0.extend(b"IDP2");
    out.ints(&[
        version,
        1 + rng.below(200) as i32,
        1 + rng.below(200) as i32,
        0,
    ]);
    let mut sizes = [
        skins,
        counts.vertices,
        texcoords,
        counts.triangles,
        0,
        counts.frames,
    ];
    if rng.below(60) == 0 {
        sizes[[1, 3, 5][rng.below(3)]] = 0;
    }
    out.ints(&sizes.map(|x| x as i32));
    out.ints(&[0; 6]);
    out.here(44);
    for _ in 0..skins {
        let name = name(rng);
        out.text(&name, 64);
    }
    out.here(48);
    for _ in 0..texcoords {
        out.short(rng.below(204).wrapping_sub(4));
        out.short(rng.below(204).wrapping_sub(4));
    }
    out.here(52);
    for _ in 0..counts.triangles {
        for count in [counts.vertices, texcoords] {
            for _ in 0..3 {
                let number = index(rng, count);
                out.short(number);
            }
        }
    }
    out.here(56);
    for _ in 0..counts.frames {
        out.floats(&floats::<3>(rng, 1.0));
        out.floats(&floats::<3>(rng, 30.0));
        let name = name(rng);
        // The name ends with a zero.
        out.text(&name[..name.len().min(15)], 16);
        for _ in 0..counts.vertices {
            let [x, y, z] = [(); 3].map(|()| rng.bits() as u8);
            out.0.extend([x, y, z, rng.below(162) as u8]);
        }
    }
    out.here(60);
    out.ints(&[0]);
    out.here(64);
    out.0
}

fn md3(rng: &mut Rng, counts: Counts) -> Vec<u8> {
    let mut out = Out::<false>::default();
    let tags = counts.bones - 1;
    let still = rng.below(4) == 0;
    out.0.extend(b"IDP3");
    out.ints(&[if rng.below(60) == 0 { 14 } else { 15 }]);
    out.text("a model", 64);
    out.ints(&[rng.bits() as i32]);
    out.ints(&[counts.frames, tags, counts.surfaces, 0].map(|x| x as i32));
    out.ints(&[0; 4]);
    out.here(92);
    for _ in 0..counts.frames {
        out.floats(&floats::<10>(rng, 30.0));
        let name = name(rng);
        // The name ends with a zero.
        out.text(&name[..name.len().min(15)], 16);
    }
    out.here(96);
    for _ in 0..counts.frames * tags {
        let name = name(rng);
        out.text(&name, 64);
        out.floats(&floats::<3>(rng, 30.0));
        out.floats(&floats::<9>(rng, 2.0));
    }
    out.here(100);
    for _ in 0..counts.surfaces {
        let start = out.0.len();
        let materials = rng.below(3);
        let vertices = 1 + rng.below(counts.vertices);
        out.0.extend(if rng.below(200) == 0 {
            b"IDP4"
        } else {
            b"IDP3"
        });
        let mesh_name = name(rng);
        out.text(&mesh_name, 64);
        let frames = counts.frames + usize::from(rng.below(200) == 0);
        let numbers = [0, frames, materials, vertices, counts.triangles];
        out.ints(&numbers.map(|x| x as i32));
        out.ints(&[0; 5]);
        let place = |out: &mut Out<false>, at: usize| out.set(start + at, out.0.len() - start);
        place(&mut out, 88);
        for _ in 0..counts.triangles * 3 {
            let vertex = index(rng, vertices);
            out.int(vertex);
        }
        place(&mut out, 92);
        for i in 0..materials {
            let name = name(rng);
            out.text(&name, 64);
            out.int(i);
        }
        place(&mut out, 96);
        for _ in 0..vertices {
            out.floats(&floats::<2>(rng, 1.0));
        }
        place(&mut out, 100);
        let first = rng.bytes(vertices * 8);
        for _ in 0..frames {
            if still {
                out.0.extend(&first);
            } else {
                out.0.extend(rng.bytes(vertices * 8));
            }
        }
        place(&mut out, 104);
    }
    out.here(104);
    out.0
}

/// The parent of a bone.
fn parent(rng: &mut Rng, bone: usize) -> i32 {
    if rng.below(300) == 0 {
        return bone as i32;
    }
    match rng.below(5) {
        0 => -1,
        1 => rng.below(bone + 1) as i32 - 1,
        _ => bone as i32 - 1,
    }
}

/// The transform of a bone. Turns it, and mostly changes its size.
fn transform(rng: &mut Rng) -> [f32; 12] {
    let rotation = rotation(rng);
    let scale = [1.0, 0.7, 2.0][rng.below(3)];
    let [x, y, z, w] = rotation;
    let rows = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    let origin: [f32; 3] = floats(rng, 30.0);
    std::array::from_fn(|i| match i % 4 {
        3 => origin[i / 4],
        column => rows[i / 4][column] * scale,
    })
}

/// A rotation, as a quaternion.
fn rotation(rng: &mut Rng) -> [f32; 4] {
    let q: [f32; 4] = floats(rng, 1.0);
    let length = q.iter().map(|x| x * x).sum::<f32>().sqrt();
    q.map(|x| x / length)
}

/// Bones and vertices of a bone model come together from these.
fn zym(rng: &mut Rng, counts: Counts) -> Vec<u8> {
    let mut out = Out::<true>::default();
    let Counts {
        surfaces,
        vertices,
        triangles,
        bones,
        frames,
    } = counts;
    let scenes = 1 + rng.below(3);
    out.0.extend(b"ZYMOTICMODEL");
    out.ints(&[1 + i32::from(rng.below(60) == 0), 0]);
    out.floats(&floats::<7>(rng, 50.0));
    let mut sizes = [vertices, surfaces * triangles, surfaces, bones, scenes];
    if rng.below(60) == 0 {
        sizes[[0, 1, 2, 4][rng.below(4)]] = 0;
    }
    out.ints(&sizes.map(|x| x as i32));
    out.ints(&[0; 18]);
    let place = |out: &mut Out<true>, list: usize, start: usize| {
        out.set(68 + list * 8, start);
        out.set(72 + list * 8, out.0.len() - start);
    };
    let start = out.0.len();
    for _ in 0..scenes {
        let name = name(rng);
        // The name ends with a zero.
        out.text(&name[..name.len().min(31)], 32);
        out.floats(&floats::<7>(rng, 50.0));
        let rate = if rng.below(100) == 0 { -1.5 } else { 12.5 };
        let first = index(rng, frames);
        let count = 1 + index(rng, frames.saturating_sub(first).max(1));
        out.floats(&[rate]);
        out.ints(&[rng.below(2) as i32, first as i32, count as i32]);
    }
    place(&mut out, 0, start);
    let start = out.0.len();
    for _ in 0..frames * bones {
        out.floats(&transform(rng));
    }
    place(&mut out, 1, start);
    let start = out.0.len();
    for bone in 0..bones {
        let name = name(rng);
        out.text(&name, 32);
        out.ints(&[rng.below(4) as i32, parent(rng, bone)]);
    }
    place(&mut out, 2, start);
    let start = out.0.len();
    for _ in 0..vertices {
        out.int(1 + usize::from(rng.below(2000 + 100 * vertices) == 0));
    }
    place(&mut out, 3, start);
    let start = out.0.len();
    for _ in 0..vertices {
        out.int(rng.below(bones));
        out.floats(&floats::<3>(rng, 20.0));
    }
    place(&mut out, 4, start);
    let start = out.0.len();
    for _ in 0..vertices {
        out.floats(&floats::<2>(rng, 1.0));
    }
    place(&mut out, 5, start);
    let start = out.0.len();
    let mut left = surfaces * triangles;
    for surface in 0..surfaces {
        let own = if surface + 1 == surfaces {
            left
        } else {
            rng.below(left + 1)
        };
        left -= own;
        out.int(own + usize::from(rng.below(300) == 0));
        for _ in 0..own * 3 {
            let vertex = if rng.below(2000 + 100 * counts.triangles) == 0 {
                vertices
            } else {
                rng.below(vertices)
            };
            out.int(vertex);
        }
    }
    if rng.below(100) == 0 {
        out.int(0);
    }
    place(&mut out, 6, start);
    let start = out.0.len();
    for _ in 0..surfaces {
        let name = name(rng);
        // The name ends with a zero.
        out.text(&name[..name.len().min(31)], 32);
    }
    place(&mut out, 7, start);
    out.here(16);
    out.0
}

fn dpm(rng: &mut Rng, counts: Counts) -> Vec<u8> {
    let mut out = Out::<true>::default();
    let Counts {
        surfaces,
        vertices,
        triangles,
        bones,
        frames,
    } = counts;
    out.0.extend(b"DARKPLACESMODEL\0");
    out.ints(&[2 + i32::from(rng.below(60) == 0), 0]);
    out.floats(&floats::<8>(rng, 50.0));
    let mut sizes = [bones, surfaces, frames];
    if rng.below(60) == 0 {
        sizes[rng.below(3)] = 0;
    }
    out.ints(&sizes.map(|x| x as i32));
    out.ints(&[0; 3]);
    out.here(68);
    for bone in 0..bones {
        let name = name(rng);
        out.text(&name, 32);
        out.ints(&[parent(rng, bone), rng.below(4) as i32]);
    }
    out.here(72);
    let headers = out.0.len();
    for _ in 0..surfaces {
        let name = name(rng);
        out.text(&name, 32);
        out.ints(&[1 + rng.below(vertices) as i32, triangles as i32, 0, 0, 0, 0]);
    }
    out.here(76);
    let frame_headers = out.0.len();
    for _ in 0..frames {
        let name = name(rng);
        // The name ends with a zero.
        out.text(&name[..name.len().min(31)], 32);
        out.floats(&floats::<8>(rng, 50.0));
        out.int(0);
    }
    for i in 0..surfaces {
        let header = headers + i * 56;
        let count = u32::from_be_bytes(out.0[header + 32..header + 36].try_into().unwrap());
        out.here(header + 40);
        for _ in 0..count {
            let follows = if rng.below(100) == 0 {
                0
            } else {
                1 + rng.below(6)
            };
            out.int(follows);
            for _ in 0..follows {
                let influence = match rng.below(4) {
                    0 => 0.0,
                    1 => 1.0,
                    _ => rng.signed().abs() as f32,
                };
                out.floats(&floats::<3>(rng, 20.0));
                out.floats(&[influence]);
                out.floats(&floats::<3>(rng, 1.0));
                out.int(rng.below(bones));
            }
        }
        out.here(header + 44);
        for _ in 0..count {
            out.floats(&floats::<2>(rng, 1.0));
        }
        out.here(header + 48);
        for _ in 0..triangles * 3 {
            let vertex = index(rng, count as usize);
            out.int(vertex);
        }
    }
    let still = rng.below(4) == 0;
    let first: Vec<_> = (0..bones).map(|_| transform(rng)).collect();
    for i in 0..frames {
        out.here(frame_headers + i * 68 + 64);
        for bone in &first {
            let own = if still { *bone } else { transform(rng) };
            out.floats(&own);
        }
    }
    out.here(20);
    out.0
}

/// Starts a chunk.
fn chunk(rng: &mut Rng, out: &mut Out<false>, name: &str, mut size: i32, count: usize) {
    let version = [0x1e83b9, 0x1e9179, 0x2e, 0x12f2bc, 0x12f2f0, 7][rng.below(6)];
    if rng.below(1000) == 0 && size > 0 {
        size += 1;
    }
    out.text(name, 20);
    out.ints(&[version, size, count as i32]);
}

fn psk(rng: &mut Rng, counts: Counts) -> (Vec<u8>, Option<Vec<u8>>) {
    let mut out = Out::<false>::default();
    let Counts {
        surfaces,
        vertices: positions,
        triangles,
        bones,
        frames,
    } = counts;
    let vertices = positions + rng.below(5);
    chunk(rng, &mut out, "ACTRHEAD", 0, 0);
    chunk(rng, &mut out, "PNTS0000", 12, positions);
    for _ in 0..positions {
        out.floats(&floats::<3>(rng, 40.0));
    }
    chunk(rng, &mut out, "VTXW0000", 16, vertices);
    for _ in 0..vertices {
        let position = index(rng, positions);
        out.short(position);
        out.short(rng.bits() as usize);
        out.floats(&floats::<2>(rng, 1.0));
        out.ints(&[rng.bits() as i32]);
    }
    chunk(rng, &mut out, "FACE0000", 12, surfaces * triangles);
    for _ in 0..surfaces * triangles {
        for _ in 0..3 {
            let vertex = index(rng, vertices);
            out.short(vertex);
        }
        out.0.extend([rng.below(surfaces) as u8, 0]);
        out.int(1);
    }
    chunk(rng, &mut out, "MATT0000", 88, surfaces);
    for _ in 0..surfaces {
        let name = name(rng);
        out.text(&name, 64);
        out.0.extend(rng.bytes(24));
    }
    let list: Vec<_> = (0..bones)
        .map(|bone| {
            (
                name(rng),
                if bone == 0 { 0 } else { rng.below(bone) as i32 },
            )
        })
        .collect();
    let push_bones = |rng: &mut Rng, out: &mut Out<false>, list: &[(String, i32)]| {
        for (name, parent) in list {
            out.text(name, 64);
            out.ints(&[0, 0, *parent]);
            let turn = rotation(rng);
            out.floats(&turn);
            out.floats(&floats::<3>(rng, 10.0));
            out.floats(&floats::<4>(rng, 1.0));
        }
    };
    chunk(rng, &mut out, "REFSKELT", 120, bones);
    push_bones(rng, &mut out, &list);
    let weights = 1 + rng.below(positions * 4);
    if rng.below(60) > 0 {
        chunk(rng, &mut out, "RAWWEIGHTS", 12, weights);
        for i in 0..weights {
            out.floats(&[match rng.below(4) {
                0 => 1.0,
                _ => rng.signed().abs() as f32,
            }]);
            // Each vertex follows at least one, if there are enough.
            let position = if i < positions {
                i
            } else {
                index(rng, positions)
            };
            let bone = index(rng, bones);
            out.ints(&[position as i32, bone as i32]);
        }
    }
    let file = std::mem::take(&mut out.0);
    if rng.below(3) == 0 {
        return (file, None);
    }

    chunk(rng, &mut out, "ANIMHEAD", 0, 0);
    let mut other = list.clone();
    if rng.below(60) == 0 {
        other[0].0 += "x";
    }
    chunk(rng, &mut out, "BONENAMES", 120, bones);
    push_bones(rng, &mut out, &other);
    if rng.below(30) == 0 {
        chunk(rng, &mut out, "NEW", 0, 0);
    }
    let scenes = rng.below(4);
    let mut lengths: Vec<_> = (0..scenes).map(|_| rng.below(frames + 1)).collect();
    if let Some(first) = lengths.first_mut() {
        // There has to be a frame.
        *first = (*first).max(1);
    }
    chunk(rng, &mut out, "ANIMINFO", 168, scenes);
    for length in &lengths {
        let name = name(rng);
        out.text(&name, 64);
        out.text("group", 64);
        out.int(bones + usize::from(rng.below(60) == 0));
        out.ints(&[0; 5]);
        out.floats(&[interval(rng) * 100.0]);
        out.ints(&[0, 0, *length as i32]);
    }
    let keys = lengths.iter().sum::<usize>() * bones + usize::from(rng.below(60) == 0);
    chunk(rng, &mut out, "ANIMKEYS", 32, keys);
    for _ in 0..keys {
        out.floats(&floats::<3>(rng, 10.0));
        let turn = rotation(rng);
        out.floats(&turn);
        out.floats(&[1.0]);
    }
    (file, Some(out.0))
}

fn iqm(rng: &mut Rng, counts: Counts) -> Vec<u8> {
    let mut out = Out::<false>::default();
    let Counts {
        surfaces,
        vertices,
        triangles,
        mut bones,
        mut frames,
    } = counts;
    let version = 1 + rng.below(2);
    let total = surfaces * triangles;
    match rng.below(8) {
        0 => frames = 0,
        1 => (frames, bones) = (0, 0),
        _ => {}
    }
    let scenes = if frames == 0 { 0 } else { rng.below(4) };
    let at = |number: usize| 16 + number * 4;
    out.0.extend(b"INTERQUAKEMODEL\0");
    out.0.extend(vec![0; 27 * 4]);
    out.set(at(0), if rng.below(60) == 0 { 3 } else { version });

    // Names, of which the first is empty.
    out.here(at(4));
    let start = out.0.len();
    out.0.push(0);
    let mut names = vec![0];
    for _ in 0..12 {
        names.push(out.0.len() - start);
        let mut name = name(rng);
        if rng.below(20) == 0 {
            name = name.repeat(5);
        }
        out.0.extend(name.bytes());
        out.0.push(0);
    }
    out.0.resize(out.0.len().next_multiple_of(4), 0);
    out.set(at(3), out.0.len() - start);

    out.set(at(5), surfaces);
    out.here(at(6));
    for surface in 0..surfaces {
        let [mesh, material] = [(); 2].map(|()| names[rng.below(names.len())]);
        // Triangles can also use vertices of other surfaces.
        let first = rng.below(vertices);
        let own = 1 + rng.below(vertices - first);
        let numbers = [mesh, material, first, own, surface * triangles, triangles];
        out.ints(&numbers.map(|x| x as i32));
    }

    // The lists of the vertices, some of which don't have to exist.
    let has_bones = bones > 0 || rng.below(2) == 0;
    let mut lists = vec![(0, 7, 3), (1, 7, 2)];
    if has_bones {
        lists.extend([(4, 1, 4), (5, 1, 4)]);
    }
    if rng.below(3) > 0 {
        lists.push((2, 7, 3));
    }
    if rng.below(2) == 0 {
        lists.push((3, 7, 4));
    }
    match rng.below(3) {
        0 => lists.push((6, 1, 4)),
        1 => lists.push((6, 7, 4)),
        _ => {}
    }
    if rng.below(10) == 0 {
        // Of a kind that isn't known, or not in this way.
        lists.push((16, 7, 3));
        lists.push((2, 1, 3));
    }
    if rng.below(10) == 0 {
        // The last one of a kind counts.
        lists.push(lists[rng.below(lists.len())]);
    }
    if rng.below(60) == 0 {
        lists.remove(rng.below(2));
    }
    out.set(at(7), lists.len());
    out.set(at(8), vertices);
    out.here(at(9));
    let start = out.0.len();
    for &(kind, format, size) in &lists {
        out.ints(&[kind, 0, format, size, 0]);
    }
    for (i, &(kind, format, size)) in lists.iter().enumerate() {
        out.here(start + i * 20 + 16);
        for _ in 0..vertices {
            match (kind, format) {
                (4, _) => {
                    for _ in 0..4 {
                        out.0.push(rng.below(bones.max(1)) as u8);
                    }
                }
                (5, _) => {
                    let mut influences = [0; 4];
                    influences[..1 + rng.below(4)].fill_with(|| rng.bits() as u8);
                    out.0.extend(influences);
                }
                (_, 1) => out.0.extend(rng.bytes(size as usize)),
                (kind, _) => {
                    let scale = if kind == 0 { 40.0 } else { 1.0 };
                    out.floats(&floats::<4>(rng, scale)[..size as usize]);
                }
            }
        }
        out.0.resize(out.0.len().next_multiple_of(4), 0);
    }

    out.set(at(10), total);
    out.here(at(11));
    for _ in 0..total * 3 {
        let vertex = index(rng, vertices);
        out.int(vertex);
    }
    if rng.below(3) == 0 {
        out.here(at(12));
        out.ints(&vec![-1; total * 3]);
    }

    out.set(at(13), bones);
    out.here(at(14));
    for bone in 0..bones {
        out.ints(&[names[rng.below(names.len())] as i32, parent(rng, bone)]);
        out.floats(&floats::<3>(rng, 20.0));
        let turn = rotation(rng);
        out.floats(&turn[..if version == 1 { 3 } else { 4 }]);
        out.floats(&[1.0; 3]);
    }
    out.set(at(15), if frames == 0 { 0 } else { bones });
    out.here(at(16));
    let mut numbers = 0;
    if frames > 0 {
        let channels = if version == 1 { 9 } else { 10 };
        for _ in 0..bones {
            let mask = rng.below(1 << channels);
            numbers += mask.count_ones() as usize;
            out.ints(&[-1, mask as i32]);
            let turn = rotation(rng);
            let mut offsets = floats::<10>(rng, 20.0);
            offsets[3..channels - 3].copy_from_slice(&turn[..channels - 6]);
            offsets[channels - 3..].fill(1.0);
            out.floats(&offsets[..channels]);
            let scales: [f32; 10] = floats(rng, 1.0 / 65535.0);
            out.floats(&scales[..channels]);
        }
    }
    out.set(at(17), scenes);
    out.here(at(18));
    for _ in 0..scenes {
        let first = rng.below(frames);
        let count = 1 + rng.below(frames - first);
        out.ints(&[names[rng.below(names.len())], first, count].map(|x| x as i32));
        out.floats(&[20.0]);
        out.int(rng.below(2));
    }
    out.set(at(19), frames);
    out.set(at(20), numbers);
    out.here(at(21));
    out.0.extend(rng.bytes(frames * numbers * 2));
    out.0.resize(out.0.len().next_multiple_of(4), 0);
    if rng.below(2) == 0 {
        out.here(at(22));
        for _ in 0..frames {
            out.floats(&floats::<6>(rng, 40.0));
            out.floats(&floats::<2>(rng, 40.0).map(f32::abs));
        }
    }
    out.here(at(1));
    if rng.below(100) == 0 {
        out.set(at([4, 6, 9, 11, 12, 14][rng.below(6)]), 1 << 30);
    }
    out.0
}
