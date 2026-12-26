//! Models of the Unreal Engine (PSK), with animations in a second file (PSA).

use dp_math::matrix::{BonePose, Matrix, Vec4};
use dp_math::vector::Vec3;

use super::read::{File, Record, Table};
use super::{
    Bone, Combinations, Parts, Problem, Scene, Sizes, Skeletal, SkeletalFile, Strongest, Subject,
    Surface, Warn, check_bones, invert_all, larger, normalize_rotation, pose, scale_for,
};
use crate::skeletal::Weights;

type Little<'a, const SIZE: usize> = Table<'a, SIZE, false>;

/// The versions of chunks that are known.
const VERSIONS: [i32; 5] = [0x1e83b9, 0x1e9179, 0x2e, 0x12f2bc, 0x12f2f0];

/// A model of this format.
#[derive(Clone, Debug)]
pub struct Psk<'a> {
    contents: Skeletal<'a>,
    positions: Little<'a, 12>,
    vertices: Vec<Vertex>,
    faces: Vec<Face>,
    /// Which bone each position follows, and how much.
    weights: Vec<(u32, usize, f32)>,
    /// The base pose.
    joints: Vec<Joint>,
    /// The poses, if there are animations.
    keys: Option<Vec<Joint>>,
}

#[derive(Clone, Copy, Debug)]
struct Vertex {
    position: u16,
    texcoord: [f32; 2],
}

#[derive(Clone, Copy, Debug)]
struct Face {
    vertices: [u16; 3],
    material: u8,
}

/// Where a bone is in relation to its parent.
#[derive(Clone, Copy, Debug)]
struct Joint {
    origin: Vec3,
    rotation: Vec4,
}

impl Joint {
    /// In these files, the first bone turns the other way around than the others.
    fn new(origin: Vec3, [x, y, z, w]: Vec4, first: bool) -> Self {
        let rotation = if first {
            [x, -y, z, w]
        } else {
            [-x, -y, -z, w]
        };
        Self { origin, rotation }
    }
}

#[derive(Clone, Copy, Debug)]
struct NamedJoint<'a> {
    name: &'a [u8],
    parent: i32,
    joint: Joint,
}

/// The start of a chunk.
#[derive(Clone, Copy, Debug)]
struct Chunk<'a> {
    id: &'a [u8],
    record_size: i32,
    count: i32,
}

/// The chunks of a file.
struct Chunks<'a, 'w> {
    rest: File<'a, false>,
    subject: Subject,
    warn: Warn<'w>,
    /// Whether to print all chunks.
    verbose: Option<Warn<'w>>,
}

impl<'a> Chunks<'a, '_> {
    fn next(&mut self) -> Option<Chunk<'a>> {
        let header = self.rest.next::<32>()?;
        let id = header.text(0, 20);
        let [version, record_size, count] = [20, 24, 28].map(|at| header.int(at));
        let name = String::from_utf8_lossy(id);
        if let Some(print) = &mut self.verbose {
            let size = record_size.wrapping_mul(count);
            let text = format!(": {name} {version:x}: {record_size} * {count} = {size}\n");
            print(self.subject, &text);
        }
        if !VERSIONS.contains(&version) {
            let text = format!(
                ": chunk {name} has unknown version {version:x} (0x1e83b9, 0x1e9179, 0x2e, 0x12f2bc, 0x12f2f0 are currently supported), trying to load anyway!\n"
            );
            (self.warn)(self.subject, &text);
        }
        Some(Chunk {
            id,
            record_size,
            count,
        })
    }

    /// The records of a chunk.
    fn records<const SIZE: usize>(&mut self, chunk: Chunk) -> Result<Little<'a, SIZE>, Problem> {
        if chunk.record_size != SIZE as i32 {
            let id = String::from_utf8_lossy(chunk.id);
            let text = format!(": {id} has unsupported recordsize");
            return Err(Problem::new(self.subject, text));
        }
        self.rest
            .take(chunk.count.into())
            .ok_or_else(Problem::damaged)
    }

    /// A number that has to be lower than `count`, or 0 with a warning.
    fn limit(&mut self, what: &str, number: i32, count: usize, counted: &str) -> i32 {
        if usize::try_from(number).is_ok_and(|number| number < count) {
            return number;
        }
        (self.warn)(
            self.subject,
            &format!(": {what} {number} >= {counted} {count}\n"),
        );
        0
    }

    fn joints(&mut self, chunk: Chunk, counted: &str) -> Result<Vec<NamedJoint<'a>>, Problem> {
        let records = self.records::<120>(chunk)?;
        let read = |(i, record): (usize, Record<'a, 120, false>)| NamedJoint {
            name: record.text(0, 64),
            parent: self.limit("bone->parent", record.int(72), records.len(), counted),
            joint: Joint::new(record.vector(92), record.floats(76), i == 0),
        };
        Ok(records.iter().enumerate().map(read).collect())
    }
}

/// What the first file has.
#[derive(Default)]
struct Base<'a> {
    positions: Option<Little<'a, 12>>,
    vertices: Vec<Vertex>,
    faces: Vec<Face>,
    materials: Option<Little<'a, 88>>,
    joints: Vec<NamedJoint<'a>>,
    weights: Vec<(u32, usize, f32)>,
}

impl<'a> Base<'a> {
    fn read(mut chunks: Chunks<'a, '_>) -> Result<Self, Problem> {
        let mut all = Self::default();
        while let Some(chunk) = chunks.next() {
            let position_count = all.positions.map_or(0, Table::len);
            match chunk.id {
                b"PNTS0000" => all.positions = Some(chunks.records(chunk)?),
                b"VTXW0000" => {
                    let records = chunks.records::<16>(chunk)?.iter();
                    let what = "vtxw->pntsindex";
                    let read = |record: Record<16, false>| Vertex {
                        position: chunks.limit(
                            what,
                            record.short(0).into(),
                            position_count,
                            "numpnts",
                        ) as u16,
                        texcoord: record.floats(4),
                    };
                    all.vertices = records.map(read).collect();
                }
                b"FACE0000" => {
                    let records = chunks.records::<12>(chunk)?.iter();
                    let count = all.vertices.len();
                    let read = |record: Record<12, false>| Face {
                        vertices: std::array::from_fn(|i| {
                            let what = [
                                "face->vtxwindex[0]",
                                "face->vtxwindex[1]",
                                "face->vtxwindex[2]",
                            ][i];
                            let vertex = record.short(i * 2).into();
                            chunks.limit(what, vertex, count, "numvtxw") as u16
                        }),
                        material: record.bytes::<1>(6)[0],
                    };
                    all.faces = records.map(read).collect();
                }
                b"MATT0000" => all.materials = Some(chunks.records(chunk)?),
                b"REFSKELT" => all.joints = chunks.joints(chunk, "numbones")?,
                b"RAWWEIGHTS" => {
                    let records = chunks.records::<12>(chunk)?.iter();
                    let count = all.joints.len();
                    let read = |record: Record<12, false>| {
                        let [position, bone] = [record.int(4), record.int(8)];
                        let what = "weight->pntsindex";
                        let position = chunks.limit(what, position, position_count, "numpnts");
                        let bone = chunks.limit("weight->boneindex", bone, count, "numbones");
                        (position as u32, bone as usize, record.float(0))
                    };
                    all.weights = records.map(read).collect();
                }
                // C code doesn't skip chunks that it doesn't know, and says nothing.
                _ => {}
            }
        }
        Ok(all)
    }
}

/// What the second file has.
#[derive(Default)]
struct Animations<'a> {
    scenes: Vec<(&'a [u8], f32, i32)>,
    keys: Vec<Joint>,
    /// The last chunk of all, for a message.
    last: &'a [u8],
}

impl<'a> Animations<'a> {
    fn read(mut chunks: Chunks<'a, '_>, bones: &[NamedJoint]) -> Result<Self, Problem> {
        let other_bones = |subject| {
            let text = ": this loader only supports animations with the same bones as the mesh";
            Problem::new(subject, text)
        };
        let mut all = Self::default();
        while let Some(chunk) = chunks.next() {
            all.last = chunk.id;
            match chunk.id {
                b"ANIMHEAD" => {}
                b"BONENAMES" => {
                    if chunk.record_size == 120 && chunk.count != bones.len() as i32 {
                        return Err(other_bones(Subject::Model));
                    }
                    let joints = chunks.joints(chunk, "numanimbones")?;
                    let same = |(a, b): (&NamedJoint, &NamedJoint)| {
                        a.name == b.name && a.parent == b.parent
                    };
                    if !joints.iter().zip(bones).all(same) {
                        return Err(other_bones(Subject::Animations));
                    }
                }
                b"ANIMINFO" => {
                    let records = chunks.records::<168>(chunk)?.iter();
                    let read = |record: Record<'a, 168, false>| {
                        if record.int(128) != bones.len() as i32 {
                            let text = ": animinfo->numbones != numbones, trying to load anyway!\n";
                            (chunks.warn)(Subject::Animations, text);
                        }
                        (record.text(0, 64), record.float(152), record.int(164))
                    };
                    all.scenes = records.map(read).collect();
                }
                b"ANIMKEYS" => {
                    let records = chunks.records::<32>(chunk)?;
                    if bones.is_empty() && !records.is_empty() {
                        return Err(Problem::damaged());
                    }
                    let read = |(i, record): (usize, Record<32, false>)| {
                        let first = i % bones.len() == 0;
                        Joint::new(record.vector(0), record.floats(12), first)
                    };
                    all.keys = records.iter().enumerate().map(read).collect();
                }
                id => {
                    let id = String::from_utf8_lossy(id);
                    let text = format!(": unknown chunk ID \"{id}\"\n");
                    (chunks.warn)(Subject::Animations, &text);
                }
            }
        }
        Ok(all)
    }
}

impl<'a> Psk<'a> {
    /// Checks whether a file has this format.
    pub fn check(bytes: &[u8]) -> Result<(), Problem> {
        let chunk = File::<false>(bytes).record::<32>(0);
        if chunk.is_some_and(|chunk| chunk.text(0, 20) == b"ACTRHEAD") {
            return Ok(());
        }
        Err(Problem {
            before: "Mod_PSKMODEL_Load: ",
            ..Problem::model(" is not an Unreal Engine ActorX (.psk + .psa) model")
        })
    }

    /// Reads a file, and the one with animations if there is one. `verbose` prints all chunks.
    pub fn open<'w>(
        bytes: &'a [u8],
        animations: Option<&'a [u8]>,
        warn: Warn<'w>,
        mut verbose: Option<Warn<'w>>,
    ) -> Result<Self, Problem> {
        Self::check(bytes)?;
        let base = Base::read(Chunks {
            rest: File(bytes),
            subject: Subject::Model,
            warn: &mut *warn,
            verbose: match &mut verbose {
                Some(verbose) => Some(&mut **verbose),
                None => None,
            },
        })?;
        let chunks = Chunks {
            rest: File(animations.unwrap_or(&[])),
            subject: Subject::Animations,
            warn,
            verbose,
        };
        let animations = Animations::read(chunks, &base.joints)?;
        let missing = || Problem::model(": missing required chunks");
        let positions = base.positions.ok_or_else(missing)?;
        let materials = base.materials.ok_or_else(missing)?;
        let empty = [
            positions.is_empty(),
            base.vertices.is_empty(),
            base.faces.is_empty(),
            materials.is_empty(),
            base.joints.is_empty(),
            base.weights.is_empty(),
        ];
        if empty.contains(&true) {
            return Err(missing());
        }

        let bone_count = base.joints.len();
        let animated = !animations.scenes.is_empty();
        let frame_count = if animated {
            let counts = animations
                .scenes
                .iter()
                .map(|&(.., count)| usize::try_from(count));
            let counts: Result<Vec<_>, _> = counts.collect();
            let count: usize = counts.map_err(|_| Problem::damaged())?.iter().sum();
            if count.checked_mul(bone_count) != Some(animations.keys.len()) {
                let last = String::from_utf8_lossy(animations.last);
                let text = format!(": {last} has incorrect number of animation keys");
                return Err(Problem::new(Subject::Animations, text));
            }
            count
        } else {
            1
        };

        let vertex_count = base.vertices.len();
        // Later chunks can replace earlier ones, which others were already compared with.
        let valid = base
            .vertices
            .iter()
            .all(|v| usize::from(v.position) < positions.len())
            && base.weights.iter().all(|&(_, bone, _)| bone < bone_count)
            && base.faces.iter().all(|face| {
                usize::from(face.material) < materials.len()
                    && face.vertices.iter().all(|&v| usize::from(v) < vertex_count)
            });
        if !valid {
            return Err(Problem::damaged());
        }

        let mut first = 0;
        let surfaces = materials.iter().enumerate().map(|(i, material)| {
            let faces = base
                .faces
                .iter()
                .filter(|face| usize::from(face.material) == i);
            let name = material.text(0, 64);
            let count = faces.count() as i32;
            first += count;
            Surface {
                // Parts have no names of their own.
                name,
                material: name,
                vertices: [0, vertex_count as i32],
                triangles: [first - count, count],
            }
        });
        let surfaces: Vec<_> = surfaces.collect();

        let bones = base.joints.iter().enumerate().map(|(i, joint)| Bone {
            name: joint.name,
            flags: 0,
            // A bone without a parent also has 0 there.
            parent: if i == 0 && joint.parent == 0 {
                -1
            } else {
                joint.parent
            },
        });
        let bones: Vec<_> = bones.collect();
        check_bones(&bones)?;

        let scenes: Vec<_> = if animated {
            let frames = animations.scenes.iter().flat_map(|&(name, rate, count)| {
                (0..count).map(move |frame| ([name, format!("_{frame}").as_bytes()].concat(), rate))
            });
            let scene = |(i, (name, frame_rate))| Scene {
                frame_rate,
                ..Scene::frame(name, i)
            };
            frames.enumerate().map(scene).collect()
        } else {
            vec![Scene::frame(&b"base"[..], 0)]
        };
        let joints: Vec<_> = base.joints.iter().map(|joint| joint.joint).collect();
        let keys = animated.then_some(animations.keys);
        let origins = keys
            .as_ref()
            .unwrap_or(&joints)
            .iter()
            .flat_map(|joint| joint.origin);
        let largest = origins.fold(0.0, |largest, x| larger(largest, x.abs()));
        let mut pose_scale = scale_for(largest);
        if pose_scale == 0.0 {
            pose_scale = 1.0;
        }
        Ok(Self {
            contents: Skeletal {
                sizes: Sizes {
                    vertices: vertex_count,
                    triangles: base.faces.len(),
                    bones: bone_count,
                    poses: frame_count,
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
            positions,
            vertices: base.vertices,
            faces: base.faces,
            weights: base.weights,
            joints,
            keys,
        })
    }

    fn poses(&self, poses: &mut [BonePose]) {
        let inverse_scale = self.contents.inverse_scale();
        let joints = self.keys.as_ref().unwrap_or(&self.joints);
        for (out, joint) in poses.iter_mut().zip(joints) {
            let origin = joint.origin.map(|x| x * inverse_scale);
            *out = pose(origin, normalize_rotation(joint.rotation));
        }
    }
}

impl SkeletalFile for Psk<'_> {
    fn contents(&self) -> &Skeletal<'_> {
        &self.contents
    }

    fn read(&self, parts: &mut Parts) -> Vec<Weights> {
        let bones = &self.contents.bones;
        self.poses(parts.poses);
        let locals = self.joints.iter().map(|joint| {
            Matrix::from_quaternion(joint.origin.map(f64::from), joint.rotation.map(f64::from))
        });
        invert_all(bones, locals, parts.inverses);

        // The triangles of a surface have to be together.
        let mut next: Vec<_> = self
            .contents
            .surfaces
            .iter()
            .map(|s| s.triangles[0])
            .collect();
        for face in &self.faces {
            let place = &mut next[usize::from(face.material)];
            parts.elements[*place as usize] = face.vertices.map(i32::from);
            *place += 1;
        }

        let mut combinations = Combinations::new(bones.len());
        for (i, vertex) in self.vertices.iter().enumerate() {
            let position = self.positions.get(vertex.position.into());
            parts.positions[i] = position.map_or([0.0; 3], |position| position.vector(0));
            parts.texcoords[i] = vertex.texcoord;
            let mut strongest = Strongest::default();
            for &(position, bone, influence) in &self.weights {
                if position == u32::from(vertex.position) {
                    strongest.add(bone, influence);
                }
            }
            strongest.store(i, &mut combinations, parts);
        }
        combinations.list
    }
}
