//! Tests with small files. Those with complete models are compared with the C version in the oracle.

use super::read::{File, until_zero};
use super::*;

/// Bytes with numbers from the largest byte to the smallest if `BIG`.
#[derive(Default)]
struct Out<const BIG: bool>(Vec<u8>);

impl<const BIG: bool> Out<BIG> {
    fn ints(mut self, numbers: &[i32]) -> Self {
        for number in numbers {
            self.0.extend(if BIG {
                number.to_be_bytes()
            } else {
                number.to_le_bytes()
            });
        }
        self
    }

    fn floats(self, numbers: &[f32]) -> Self {
        let bits: Vec<_> = numbers.iter().map(|x| x.to_bits() as i32).collect();
        self.ints(&bits)
    }

    fn bytes(mut self, bytes: &[u8]) -> Self {
        self.0.extend(bytes);
        self
    }

    fn text(mut self, text: &str, size: usize) -> Self {
        let end = self.0.len() + size;
        self.0.extend(text.as_bytes());
        self.0.resize(end, 0);
        self
    }
}

const IDENTITY: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];

/// One triangle, whose first vertex is on both sides of the texture, in two frames.
fn mdl() -> Vec<u8> {
    let frame = |out: Out<false>, name: &str, x: u8| {
        out.ints(&[0])
            .bytes(&[0; 8])
            .text(name, 16)
            .bytes(&[x, 0, 0, 5, 1, 2, 3, 6, 4, 5, 6, 7])
    };
    let out = Out::default()
        .bytes(b"IDPO")
        .ints(&[6])
        .floats(&[1.0, 2.0, 3.0, 10.0, 20.0, 30.0])
        .floats(&[0.0; 4])
        // One image of 4 * 2 pixels.
        .ints(&[1, 4, 2, 3, 1, 2, 1, 8])
        .floats(&[1.0])
        .ints(&[0])
        .bytes(&[9; 8])
        // Texture coordinates, and whether they are on the seam.
        .ints(&[0x20, 1, 1, 0, 2, 1, 0, 3, 0])
        .ints(&[0, 0, 1, 2]);
    frame(frame(out, "stand", 7), "run", 8).0
}

#[test]
fn reads_mdl() {
    let file = mdl();
    let mut model = Mdl::open(&file).unwrap();
    assert_eq!(model.scale, [[1.0, 2.0, 3.0], [10.0, 20.0, 30.0]]);
    assert_eq!((model.skin_size, model.sync, model.flags), ([4, 2], 1, 8));
    assert_eq!(model.skins[0].images, [&[9; 8]]);
    let names: Vec<_> = model.scenes.iter().map(|scene| &*scene.name).collect();
    assert_eq!(names, [&b"stand"[..], b"run"]);
    assert_eq!(model.elements, [[0, 1, 2]]);
    model.split_vertices();
    // The first one is now the last, half of the texture further.
    assert_eq!(model.elements, [[2, 0, 1]]);
    assert_eq!(model.texcoords, [[0.5, 0.5], [0.75, 0.0], [0.75, 0.5]]);
    let mut vertices = [ByteVertex::default(); 6];
    model.read_vertices(&mut vertices);
    let first = |x| ByteVertex::new([x, 0, 0, 5]);
    assert_eq!([vertices[2], vertices[5]], [first(7), first(8)]);
    assert_eq!(vertices[0], ByteVertex::new([1, 2, 3, 6]));
}

/// Two parts with one vertex and one triangle each, and a tag.
fn md3() -> Vec<u8> {
    let mesh = |out: Out<false>, name: &str, x: i32| {
        out.bytes(b"IDP3")
            .text(name, 64)
            // Frames, materials, vertices, triangles, and where these are.
            .ints(&[0, 1, 1, 1, 1, 120, 132, 200, 208, 216])
            .bytes(&[0; 12])
            .ints(&[0, 0, 0])
            .text("skin", 64)
            .ints(&[0])
            .floats(&[0.25, 0.5])
            .ints(&[x, 0x0201_0000])
    };
    let out = Out::default()
        .bytes(b"IDP3")
        .ints(&[15])
        .text("model", 64)
        .ints(&[3, 1, 1, 2, 0, 108, 164, 276, 0])
        .floats(&[0.0; 10])
        .text("frame", 16)
        .text("tag_head", 64)
        .floats(&[1.0, 2.0, 3.0])
        .floats(&[4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0]);
    mesh(mesh(out, "upper", 77), "lower", 88).0
}

#[test]
fn reads_md3() {
    let file = md3();
    let model = Md3::open(&file).unwrap();
    assert_eq!((model.flags, model.tag_count), (3, 1));
    assert_eq!((model.vertex_count, model.triangle_count), (2, 2));
    let tag = model.tags().next().unwrap();
    assert_eq!(tag.name, b"tag_head");
    // The place comes after the axes.
    assert_eq!(tag.transform[..2], [4.0, 5.0]);
    assert_eq!(tag.transform[9..], [1.0, 2.0, 3.0]);
    let names = model.surfaces.iter().map(|x| (x.name, x.material));
    assert_eq!(
        names.collect::<Vec<_>>(),
        [(&b"upper"[..], &b"skin"[..]), (b"lower", b"skin")]
    );
    assert_eq!(model.surfaces[1].vertices, [1, 1]);
    assert_eq!(model.surfaces[1].triangles, [1, 1]);
    // The second part starts after the vertices of the first.
    assert_eq!(model.elements().collect::<Vec<_>>(), [[0; 3], [1; 3]]);
    let mut vertices = [Md3Vertex::default(); 2];
    model.read_vertices(&mut vertices);
    assert_eq!(vertices.map(|v| v.position), [[77, 0, 0], [88, 0, 0]]);
    assert_eq!((vertices[1].pitch, vertices[1].yaw), (1, 2));
}

/// One bone, one triangle with one vertex, and one frame.
fn dpm() -> Vec<u8> {
    Out::<true>::default()
        .bytes(b"DARKPLACESMODEL\0")
        .ints(&[2, 0])
        .floats(&[0.0; 8])
        .ints(&[1, 1, 1, 80, 120, 176])
        // The bone.
        .text("root", 32)
        .ints(&[-1, 5])
        // The part, and where its vertices, texture coordinates and triangles are.
        .text("skin", 32)
        .ints(&[1, 1, 292, 328, 336, 0])
        // The frame.
        .text("stand", 32)
        .floats(&[0.0; 8])
        .ints(&[244])
        .floats(&IDENTITY)
        // The vertex, which follows one bone.
        .ints(&[1])
        .floats(&[1.0, 2.0, 3.0, 1.0, 0.0, 0.0, 1.0])
        .ints(&[0])
        .floats(&[0.25, 0.5])
        .ints(&[0, 0, 0])
        .0
}

#[test]
fn reads_dpm() {
    let file = dpm();
    let model = Dpm::open(&file).unwrap();
    let contents = model.contents();
    let sizes = contents.sizes;
    assert_eq!((sizes.vertices, sizes.triangles), (1, 1));
    assert_eq!((sizes.bones, sizes.poses), (1, 1));
    let bone = contents.bones[0];
    assert_eq!((bone.name, bone.flags, bone.parent), (&b"root"[..], 5, -1));
    assert_eq!(&*contents.scenes[0].name, b"stand");
    assert_eq!(contents.surfaces[0].material, b"skin");

    let read = Read::new(&model);
    assert_eq!(read.positions, [[1.0, 2.0, 3.0]]);
    assert_eq!(read.normals, [[0.0, 0.0, 1.0]]);
    assert_eq!(read.texcoords, [[0.25, 0.5]]);
    assert_eq!(
        (read.blends, read.influences),
        (vec![0], vec![[255, 0, 0, 0]])
    );
    assert_eq!(read.inverses[0].as_flattened(), IDENTITY);
    assert_eq!(read.poses, [[0, 0, 0, 0, 0, 0, -32767]]);
}

/// What [`SkeletalFile::read`] stores.
struct Read {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    texcoords: Vec<[f32; 2]>,
    blends: Vec<u16>,
    influences: Vec<[u8; 4]>,
    inverses: Vec<Transform>,
    poses: Vec<BonePose>,
}

impl Read {
    fn new(file: &dyn SkeletalFile) -> Self {
        let sizes = file.contents().sizes;
        let count = sizes.vertices;
        let mut all = Self {
            positions: vec![[0.0; 3]; count],
            normals: vec![[0.0; 3]; count],
            texcoords: vec![[0.0; 2]; count],
            blends: vec![0; count],
            influences: vec![[0; 4]; count],
            inverses: vec![[[0.0; 4]; 3]; sizes.bones],
            poses: vec![[0; 7]; sizes.bones * sizes.poses],
        };
        let mut tangents = [(); 2].map(|()| vec![[0.0; 3]; count]);
        let [tangents, bitangents] = &mut tangents;
        let combinations = file.read(&mut Parts {
            positions: &mut all.positions,
            normals: &mut all.normals,
            tangents: [tangents, bitangents],
            texcoords: &mut all.texcoords,
            colors: &mut vec![[0.0; 4]; count],
            blends: &mut all.blends,
            influences: [&mut vec![[0; 4]; count], &mut all.influences],
            inverses: &mut all.inverses,
            elements: &mut vec![[0; 3]; sizes.triangles],
            poses: &mut all.poses,
        });
        assert!(combinations.is_empty());
        all
    }
}

/// Two bones, and no vertices. One animation with a frame, in which only the second bone moves.
fn iqm() -> Vec<u8> {
    let joint = |out: Out<false>, name: i32, parent: i32, x: f32| {
        out.ints(&[name, parent])
            .floats(&[x, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0])
    };
    let channels = |out: Out<false>, parent: i32, mask: i32| {
        out.ints(&[parent, mask])
            .floats(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0])
            .floats(&[0.5; 10])
    };
    let out = Out::default()
        .bytes(b"INTERQUAKEMODEL\0")
        .ints(&[2, 446, 0, 16, 124, 0, 0, 0, 0, 0, 0, 0, 0])
        // Bones, their channels, animations, and frames.
        .ints(&[2, 140, 2, 236, 1, 412, 1, 1, 432, 0, 0, 0, 0, 0])
        .bytes(b"\0root\0hand\0walk\0");
    let out = joint(joint(out, 1, -1, 1.0), 6, 0, 2.0);
    channels(channels(out, -1, 0), 0, 1)
        .ints(&[11, 0, 1])
        .floats(&[25.0])
        .ints(&[1])
        .bytes(&[4, 0])
        .bytes(&[0; 12])
        .0
}

#[test]
fn reads_iqm() {
    let file = iqm();
    let model = Iqm::open(&file).unwrap();
    let contents = model.contents();
    let bones: Vec<_> = contents.bones.iter().map(|x| (x.name, x.parent)).collect();
    assert_eq!(bones, [(&b"root"[..], -1), (b"hand", 0)]);
    let scene = &contents.scenes[0];
    assert_eq!(
        (&*scene.name, scene.frame_rate, scene.loops),
        (&b"walk"[..], 25.0, true)
    );
    let read = Read::new(&model);
    // The opposite of where the second bone is, which is 1 + 2.
    assert_eq!(read.inverses[1][0], [1.0, 0.0, 0.0, -3.0]);
    // The number 4 in the frame, times 0.5, of the largest that is possible.
    let x = f32::from(read.poses[1][0]) * contents.pose_scale;
    assert!((x - 2.0).abs() <= contents.pose_scale, "{x}");
    assert_eq!(read.poses[0][..3], [0; 3]);
}

/// A file that ends too early is refused, wherever that is.
#[test]
fn refuses_incomplete_files() {
    fn try_all(file: &[u8], open: impl Fn(&[u8]) -> Result<(), Problem>) {
        assert_eq!(open(file), Ok(()));
        for end in 0..file.len() {
            assert!(open(&file[..end]).is_err(), "{end} of {}", file.len());
        }
    }
    try_all(&mdl(), |file| Mdl::open(file).map(drop));
    try_all(&md3(), |file| Md3::open(file).map(drop));
    try_all(&dpm(), |file| Dpm::open(file).map(drop));
    // The last bytes are not in use.
    try_all(&iqm()[..434], |file| Iqm::open(file).map(drop));
}

#[test]
fn messages_name_the_problem() {
    let mut file = mdl();
    file[4] = 7;
    let problem = Mdl::open(&file).unwrap_err();
    assert_eq!(problem.after, " has wrong version number (7 should be 6)");
    assert_eq!((problem.subject, problem.harmless), (Subject::Model, false));

    let mut file = dpm();
    // The parent of the only bone.
    file[112..116].copy_from_slice(&[0; 4]);
    assert_eq!(Dpm::open(&file).unwrap_err().after, " bone[0].parent >= 0");
    file[56..60].copy_from_slice(&[0; 4]);
    assert!(Dpm::open(&file).unwrap_err().harmless);
}

#[test]
fn lists_stay_in_the_file() {
    let file = File::<false>(&[1, 0, 2, 0, 3, 0, 4]);
    let table = file.table::<2>(2, 2).unwrap();
    assert_eq!((table.len(), table.get(1).unwrap().short(0)), (2, 3));
    assert!(table.get(2).is_none());
    assert_eq!(table.part(1, 1).len(), 1);
    assert!(table.part(1, 2).is_empty());
    assert!(file.table::<2>(4, 2).is_none());
    assert!(file.table::<2>(-2, 1).is_none());
    assert!(file.table::<2>(0, -1).is_none());
    assert!(file.table::<2>(i64::MAX, i64::MAX).is_none());
    assert!(file.table::<2>(1000, 0).unwrap().is_empty());
    let mut rest = file.from(4);
    assert_eq!(rest.next::<2>().unwrap().short(0), 3);
    assert!(rest.next::<2>().is_none());
    assert_eq!(rest.take_bytes(1), Some(&[4][..]));
    assert_eq!(until_zero(b"ab\0c"), b"ab");
    assert_eq!(until_zero(b"ab"), b"ab");
}

#[test]
fn combinations_are_stored_once() {
    let mut all = Combinations::new(10);
    assert_eq!(all.add_floats([3, 0, 0, 0], [0.5, 0.0, 0.0, 0.0]), 3);
    assert_eq!(all.add_floats([3, 4, 0, 0], [0.5, 0.5, 0.0, 0.0]), 10);
    assert_eq!(all.add_floats([4, 3, 0, 0], [0.5, 0.5, 0.0, 0.0]), 11);
    assert_eq!(all.add_floats([3, 4, 0, 0], [2.0, 2.0, 0.0, 0.0]), 10);
    assert_eq!(all.list.len(), 2);
    let sum: i32 = all.list[0].influences.iter().map(|&x| i32::from(x)).sum();
    assert_eq!(sum, 255);
}

#[test]
fn strongest_come_first() {
    let mut all = Strongest::default();
    for (bone, influence) in [(1, 0.1), (2, 0.4), (3, 0.2), (4, 0.05), (5, 0.25)] {
        all.add(bone, influence);
    }
    assert_eq!(all.bones, [2, 5, 3, 1]);
    assert_eq!(all.influences, [0.4, 0.25, 0.2, 0.1]);
}

#[test]
fn extent_of_all_frames() {
    let mut extent = Extent::default();
    extent.add(&[[3.0, 4.0, 0.0]]);
    extent.add(&[[0.0, 0.0, -12.0], [1.0, 0.0, 0.0]]);
    let bounds = extent.finish();
    assert_eq!(
        (bounds.mins, bounds.maxs),
        ([0.0, 0.0, -12.0], [3.0, 4.0, 0.0])
    );
    assert_eq!((bounds.yaw_radius, bounds.radius), (5.0, 12.0));
    assert_eq!(Extent::default().finish().radius, 0.0);
}

#[test]
fn numbers_in_messages() {
    let texts = [0.1, -2.0, f32::INFINITY, f32::NAN].map(fixed);
    assert_eq!(texts, ["0.100000", "-2.000000", "inf", "nan"]);
}
