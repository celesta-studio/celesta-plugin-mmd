//! The PMX model format, versions 2.0 and 2.1: what MikuMikuDance models
//! are written in. `read` takes a file's bytes to a `Model`, in the
//! file's own terms: MMD's left-handed space and units, indices as the
//! file has them. Nothing here trusts the file: every count and index is
//! checked against what the bytes hold.
//!
//! PMX 2.1's soft bodies are not read: a model that has them is read up
//! to them.

use std::fmt;

/// Why a file is not a PMX model this reader takes.
#[derive(Clone, Debug, PartialEq)]
pub struct PmxError(pub String);

impl fmt::Display for PmxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PmxError {}

type Result<T> = std::result::Result<T, PmxError>;

fn bad<T>(what: impl Into<String>) -> Result<T> {
    Err(PmxError(what.into()))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    /// 2.0 or 2.1.
    pub version: f32,
    pub name: String,
    pub name_en: String,
    pub comment: String,
    pub comment_en: String,
    /// How many additional UVs every vertex has, 0 to 4.
    pub additional_uvs: usize,
    pub vertices: Vec<Vertex>,
    /// Three vertices a triangle, in the materials' order.
    pub indices: Vec<u32>,
    /// Paths as the file writes them: relative to the model, with `\` or
    /// `/`.
    pub textures: Vec<String>,
    pub materials: Vec<Material>,
    pub bones: Vec<Bone>,
    pub morphs: Vec<Morph>,
    pub rigid_bodies: Vec<RigidBody>,
    pub joints: Vec<Joint>,
    /// Whether the file has PMX 2.1 soft bodies, which are not read.
    pub soft_bodies: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub additional_uvs: [[f32; 4]; 4],
    pub skinning: Skinning,
    /// Scales the material's edge size at this vertex.
    pub edge_scale: f32,
}

/// How a vertex follows its bones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Skinning {
    Bdef1 {
        bone: i32,
    },
    /// `weight` is the first bone's; the second has the rest.
    Bdef2 {
        bones: [i32; 2],
        weight: f32,
    },
    Bdef4 {
        bones: [i32; 4],
        weights: [f32; 4],
    },
    /// Spherical deform between two bones.
    Sdef {
        bones: [i32; 2],
        weight: f32,
        c: [f32; 3],
        r0: [f32; 3],
        r1: [f32; 3],
    },
    /// Dual-quaternion deform (PMX 2.1).
    Qdef {
        bones: [i32; 4],
        weights: [f32; 4],
    },
}

impl Default for Skinning {
    fn default() -> Self {
        Self::Bdef1 { bone: 0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SphereMode {
    #[default]
    None,
    Multiply,
    Add,
    /// The sphere texture is sampled with additional UV 1.
    SubTexture,
}

/// Where a material's toon ramp comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toon {
    /// One of the model's textures, or none (−1).
    Texture(i32),
    /// MikuMikuDance's own `toon01.bmp` to `toon10.bmp`: 0 to 9.
    Shared(u8),
}

impl Default for Toon {
    fn default() -> Self {
        Self::Texture(-1)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Material {
    pub name: String,
    pub name_en: String,
    pub diffuse: [f32; 4],
    pub specular: [f32; 3],
    pub specular_power: f32,
    pub ambient: [f32; 3],
    /// Both faces are drawn.
    pub no_cull: bool,
    pub ground_shadow: bool,
    /// Drawn into the self-shadow map.
    pub cast_shadow: bool,
    pub receive_shadow: bool,
    pub edge: bool,
    pub edge_color: [f32; 4],
    pub edge_size: f32,
    /// Indices into `Model::textures`, or −1.
    pub texture: i32,
    pub sphere_texture: i32,
    pub sphere_mode: SphereMode,
    pub toon: Toon,
    pub memo: String,
    /// How many of `Model::indices` are this material's, after the
    /// materials before it.
    pub index_count: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bone {
    pub name: String,
    pub name_en: String,
    pub position: [f32; 3],
    /// −1 for none.
    pub parent: i32,
    pub deform_layer: i32,
    pub flags: u16,
    /// Where the bone points: another bone, or an offset from itself.
    pub tail: Tail,
    /// The bone it takes rotation or translation from, and how much.
    pub append: Option<(i32, f32)>,
    pub fixed_axis: Option<[f32; 3]>,
    /// The bone's local X and Z axes.
    pub local_axes: Option<([f32; 3], [f32; 3])>,
    pub external_parent: Option<i32>,
    pub ik: Option<Ik>,
}

impl Bone {
    pub const ROTATABLE: u16 = 0x0002;
    pub const MOVABLE: u16 = 0x0004;
    pub const VISIBLE: u16 = 0x0008;
    pub const IK: u16 = 0x0020;
    pub const APPEND_LOCAL: u16 = 0x0080;
    pub const APPEND_ROTATE: u16 = 0x0100;
    pub const APPEND_TRANSLATE: u16 = 0x0200;
    pub const FIXED_AXIS: u16 = 0x0400;
    pub const LOCAL_AXES: u16 = 0x0800;
    pub const AFTER_PHYSICS: u16 = 0x1000;
    pub const EXTERNAL_PARENT: u16 = 0x2000;
    const TAIL_IS_BONE: u16 = 0x0001;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tail {
    Bone(i32),
    Offset([f32; 3]),
}

impl Default for Tail {
    fn default() -> Self {
        Self::Bone(-1)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ik {
    pub target: i32,
    pub iterations: i32,
    /// The most a link turns in one iteration, in radians.
    pub limit_angle: f32,
    pub links: Vec<IkLink>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IkLink {
    pub bone: i32,
    /// The least and greatest Euler angles the link may take, in radians.
    pub limits: Option<([f32; 3], [f32; 3])>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Morph {
    pub name: String,
    pub name_en: String,
    /// 1 eyebrows, 2 eyes, 3 mouth, 4 other; 0 is the system's.
    pub panel: u8,
    pub offsets: MorphOffsets,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MorphOffsets {
    Group(Vec<(i32, f32)>),
    Vertex(Vec<(u32, [f32; 3])>),
    Bone(Vec<BoneOffset>),
    /// `channel` 0 is the UV; 1 to 4 the additional UVs.
    Uv {
        channel: u8,
        offsets: Vec<(u32, [f32; 4])>,
    },
    Material(Vec<MaterialOffset>),
    /// PMX 2.1.
    Flip(Vec<(i32, f32)>),
    /// PMX 2.1: read and not kept.
    Impulse,
}

impl Default for MorphOffsets {
    fn default() -> Self {
        Self::Group(Vec::new())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoneOffset {
    pub bone: i32,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MaterialOffset {
    /// −1 for every material.
    pub material: i32,
    /// Added rather than multiplied.
    pub add: bool,
    pub diffuse: [f32; 4],
    pub specular: [f32; 3],
    pub specular_power: f32,
    pub ambient: [f32; 3],
    pub edge_color: [f32; 4],
    pub edge_size: f32,
    pub texture: [f32; 4],
    pub sphere: [f32; 4],
    pub toon: [f32; 4],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BodyShape {
    #[default]
    Sphere,
    Box,
    Capsule,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BodyMode {
    /// Follows its bone.
    #[default]
    Static,
    Dynamic,
    /// Dynamic, with its position kept on its bone.
    DynamicWithBone,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RigidBody {
    pub name: String,
    pub name_en: String,
    pub bone: i32,
    /// 0 to 15.
    pub group: u8,
    /// A bit for each group the body collides with.
    pub mask: u16,
    pub shape: BodyShape,
    /// A sphere's radius; a box's half extents; a capsule's radius and
    /// height.
    pub size: [f32; 3],
    pub position: [f32; 3],
    /// Euler angles in radians.
    pub rotation: [f32; 3],
    pub mass: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub restitution: f32,
    pub friction: f32,
    pub mode: BodyMode,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Joint {
    pub name: String,
    pub name_en: String,
    /// 0 is the six-degree-of-freedom spring; PMX 2.1 has others.
    pub kind: u8,
    pub a: i32,
    pub b: i32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub linear_lower: [f32; 3],
    pub linear_upper: [f32; 3],
    pub angular_lower: [f32; 3],
    pub angular_upper: [f32; 3],
    pub linear_spring: [f32; 3],
    pub angular_spring: [f32; 3],
}

/// The bytes left to read, and how the file writes its text and indices.
struct Reader<'a> {
    bytes: &'a [u8],
    utf8: bool,
    vertex_index: u8,
    texture_index: u8,
    material_index: u8,
    bone_index: u8,
    morph_index: u8,
    body_index: u8,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        if self.bytes.len() < count {
            return bad("the file ends before its data does");
        }
        let (taken, rest) = self.bytes.split_at(count);
        self.bytes = rest;
        Ok(taken)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(
            self.take(2)?.try_into().expect("two bytes"),
        ))
    }

    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    fn floats<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut floats = [0.0; N];
        for value in &mut floats {
            *value = self.f32()?;
        }
        Ok(floats)
    }

    /// A count of things that each take at least `least` bytes: more than
    /// the rest of the file holds is refused before anything is allocated.
    fn count(&mut self, least: usize, what: &str) -> Result<usize> {
        let count = self.i32()?;
        let fits = usize::try_from(count).ok().filter(|count| {
            count
                .checked_mul(least)
                .is_some_and(|bytes| bytes <= self.bytes.len())
        });
        match fits {
            Some(count) => Ok(count),
            None => bad(format!(
                "{count} {what} in a file with {} bytes left",
                self.bytes.len()
            )),
        }
    }

    fn text(&mut self) -> Result<String> {
        let length = self.count(1, "bytes of text")?;
        let bytes = self.take(length)?;
        if self.utf8 {
            Ok(String::from_utf8_lossy(bytes).into_owned())
        } else {
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|unit| u16::from_le_bytes(*unit))
                .collect();
            Ok(String::from_utf16_lossy(&units))
        }
    }

    /// An index of `size` bytes that may be −1.
    fn index(&mut self, size: u8) -> Result<i32> {
        Ok(match size {
            1 => i32::from(self.u8()? as i8),
            2 => i32::from(self.u16()? as i16),
            _ => self.i32()?,
        })
    }

    /// A vertex index: unsigned at one and two bytes.
    fn vertex(&mut self) -> Result<u32> {
        Ok(match self.vertex_index {
            1 => u32::from(self.u8()?),
            2 => u32::from(self.u16()?),
            _ => self.i32()? as u32,
        })
    }

    fn bone(&mut self) -> Result<i32> {
        self.index(self.bone_index)
    }
}

/// Reads a PMX file.
pub fn read(bytes: &[u8]) -> Result<Model> {
    let mut reader = Reader {
        bytes,
        utf8: false,
        vertex_index: 4,
        texture_index: 4,
        material_index: 4,
        bone_index: 4,
        morph_index: 4,
        body_index: 4,
    };
    if reader.take(4)? != b"PMX " {
        return bad("not a PMX file: it does not start with `PMX `");
    }
    let version = reader.f32()?;
    if !(2.0..2.2).contains(&version) {
        return bad(format!("PMX version {version}; 2.0 and 2.1 are read"));
    }
    let globals = usize::from(reader.u8()?);
    if globals < 8 {
        return bad(format!("{globals} header fields; PMX has 8"));
    }
    let fields = reader.take(globals)?;
    let size = |field: usize, what: &str| match fields[field] {
        size @ (1 | 2 | 4) => Ok(size),
        other => bad(format!("{what} indices of {other} bytes")),
    };
    reader.utf8 = match fields[0] {
        0 => false,
        1 => true,
        other => return bad(format!("text encoding {other}")),
    };
    let additional_uvs = usize::from(fields[1]);
    if additional_uvs > 4 {
        return bad(format!(
            "{additional_uvs} additional UVs; PMX has at most 4"
        ));
    }
    reader.vertex_index = size(2, "vertex")?;
    reader.texture_index = size(3, "texture")?;
    reader.material_index = size(4, "material")?;
    reader.bone_index = size(5, "bone")?;
    reader.morph_index = size(6, "morph")?;
    reader.body_index = size(7, "rigid body")?;

    let mut model = Model {
        version,
        additional_uvs,
        name: reader.text()?,
        name_en: reader.text()?,
        comment: reader.text()?,
        comment_en: reader.text()?,
        ..Model::default()
    };

    // A vertex is at least a position, a normal, a UV, a one-bone weight,
    // and an edge scale.
    let vertices = reader.count(38, "vertices")?;
    model.vertices.reserve(vertices);
    for _ in 0..vertices {
        let mut vertex = Vertex {
            position: reader.floats()?,
            normal: reader.floats()?,
            uv: reader.floats()?,
            ..Vertex::default()
        };
        for uv in vertex.additional_uvs.iter_mut().take(additional_uvs) {
            *uv = reader.floats()?;
        }
        vertex.skinning = match reader.u8()? {
            0 => Skinning::Bdef1 {
                bone: reader.bone()?,
            },
            1 => Skinning::Bdef2 {
                bones: [reader.bone()?, reader.bone()?],
                weight: reader.f32()?,
            },
            kind @ (2 | 4) => {
                let bones = [
                    reader.bone()?,
                    reader.bone()?,
                    reader.bone()?,
                    reader.bone()?,
                ];
                let weights = reader.floats()?;
                if kind == 2 {
                    Skinning::Bdef4 { bones, weights }
                } else {
                    Skinning::Qdef { bones, weights }
                }
            }
            3 => Skinning::Sdef {
                bones: [reader.bone()?, reader.bone()?],
                weight: reader.f32()?,
                c: reader.floats()?,
                r0: reader.floats()?,
                r1: reader.floats()?,
            },
            other => return bad(format!("a vertex weighted by method {other}")),
        };
        vertex.edge_scale = reader.f32()?;
        model.vertices.push(vertex);
    }

    let indices = reader.count(usize::from(reader.vertex_index), "triangle indices")?;
    if indices % 3 != 0 {
        return bad(format!("{indices} triangle indices, not threes"));
    }
    model.indices.reserve(indices);
    for _ in 0..indices {
        let vertex = reader.vertex()?;
        if vertex as usize >= vertices {
            return bad(format!("a triangle names vertex {vertex}, of {vertices}"));
        }
        model.indices.push(vertex);
    }

    let textures = reader.count(4, "textures")?;
    for _ in 0..textures {
        model.textures.push(reader.text()?);
    }

    let materials = reader.count(4, "materials")?;
    let mut drawn = 0_u64;
    for index in 0..materials {
        let mut material = Material {
            name: reader.text()?,
            name_en: reader.text()?,
            diffuse: reader.floats()?,
            specular: reader.floats()?,
            specular_power: reader.f32()?,
            ambient: reader.floats()?,
            ..Material::default()
        };
        let flags = reader.u8()?;
        material.no_cull = flags & 0x01 != 0;
        material.ground_shadow = flags & 0x02 != 0;
        material.cast_shadow = flags & 0x04 != 0;
        material.receive_shadow = flags & 0x08 != 0;
        material.edge = flags & 0x10 != 0;
        material.edge_color = reader.floats()?;
        material.edge_size = reader.f32()?;
        material.texture = reader.index(reader.texture_index)?;
        material.sphere_texture = reader.index(reader.texture_index)?;
        material.sphere_mode = match reader.u8()? {
            0 => SphereMode::None,
            1 => SphereMode::Multiply,
            2 => SphereMode::Add,
            3 => SphereMode::SubTexture,
            other => return bad(format!("material {index} has sphere mode {other}")),
        };
        material.toon = match reader.u8()? {
            0 => Toon::Texture(reader.index(reader.texture_index)?),
            _ => Toon::Shared(reader.u8()?),
        };
        material.memo = reader.text()?;
        let count = reader.i32()?;
        if count < 0 || count % 3 != 0 {
            return bad(format!("material {index} draws {count} indices"));
        }
        material.index_count = count as u32;
        drawn += u64::from(material.index_count);
        let toon = match material.toon {
            Toon::Texture(texture) => texture,
            Toon::Shared(_) => -1,
        };
        for texture in [material.texture, material.sphere_texture, toon] {
            if texture < -1 || texture >= textures as i32 {
                return bad(format!(
                    "material {index} uses texture {texture}, of {textures}"
                ));
            }
        }
        model.materials.push(material);
    }
    if drawn > indices as u64 {
        return bad(format!("the materials draw {drawn} indices, of {indices}"));
    }

    let bones = reader.count(4, "bones")?;
    for _ in 0..bones {
        let mut bone = Bone {
            name: reader.text()?,
            name_en: reader.text()?,
            position: reader.floats()?,
            parent: reader.bone()?,
            deform_layer: reader.i32()?,
            flags: reader.u16()?,
            ..Bone::default()
        };
        bone.tail = if bone.flags & Bone::TAIL_IS_BONE != 0 {
            Tail::Bone(reader.bone()?)
        } else {
            Tail::Offset(reader.floats()?)
        };
        if bone.flags & (Bone::APPEND_ROTATE | Bone::APPEND_TRANSLATE) != 0 {
            bone.append = Some((reader.bone()?, reader.f32()?));
        }
        if bone.flags & Bone::FIXED_AXIS != 0 {
            bone.fixed_axis = Some(reader.floats()?);
        }
        if bone.flags & Bone::LOCAL_AXES != 0 {
            bone.local_axes = Some((reader.floats()?, reader.floats()?));
        }
        if bone.flags & Bone::EXTERNAL_PARENT != 0 {
            bone.external_parent = Some(reader.i32()?);
        }
        if bone.flags & Bone::IK != 0 {
            let mut ik = Ik {
                target: reader.bone()?,
                iterations: reader.i32()?,
                limit_angle: reader.f32()?,
                links: Vec::new(),
            };
            let links = reader.count(usize::from(reader.bone_index) + 1, "IK links")?;
            for _ in 0..links {
                let bone = reader.bone()?;
                let limits = if reader.u8()? != 0 {
                    Some((reader.floats()?, reader.floats()?))
                } else {
                    None
                };
                ik.links.push(IkLink { bone, limits });
            }
            bone.ik = Some(ik);
        }
        model.bones.push(bone);
    }

    let morphs = reader.count(4, "morphs")?;
    for _ in 0..morphs {
        let (name, name_en, panel) = (reader.text()?, reader.text()?, reader.u8()?);
        let kind = reader.u8()?;
        let count = reader.count(1, "morph offsets")?;
        let offsets = match kind {
            0 | 9 => {
                let mut offsets = Vec::new();
                for _ in 0..count {
                    offsets.push((reader.index(reader.morph_index)?, reader.f32()?));
                }
                if kind == 0 {
                    MorphOffsets::Group(offsets)
                } else {
                    MorphOffsets::Flip(offsets)
                }
            }
            1 => {
                let mut offsets = Vec::new();
                for _ in 0..count {
                    offsets.push((reader.vertex()?, reader.floats()?));
                }
                MorphOffsets::Vertex(offsets)
            }
            2 => {
                let mut offsets = Vec::new();
                for _ in 0..count {
                    offsets.push(BoneOffset {
                        bone: reader.bone()?,
                        translation: reader.floats()?,
                        rotation: reader.floats()?,
                    });
                }
                MorphOffsets::Bone(offsets)
            }
            3..=7 => {
                let mut offsets = Vec::new();
                for _ in 0..count {
                    offsets.push((reader.vertex()?, reader.floats()?));
                }
                MorphOffsets::Uv {
                    channel: kind - 3,
                    offsets,
                }
            }
            8 => {
                let mut offsets = Vec::new();
                for _ in 0..count {
                    offsets.push(MaterialOffset {
                        material: reader.index(reader.material_index)?,
                        add: reader.u8()? != 0,
                        diffuse: reader.floats()?,
                        specular: reader.floats()?,
                        specular_power: reader.f32()?,
                        ambient: reader.floats()?,
                        edge_color: reader.floats()?,
                        edge_size: reader.f32()?,
                        texture: reader.floats()?,
                        sphere: reader.floats()?,
                        toon: reader.floats()?,
                    });
                }
                MorphOffsets::Material(offsets)
            }
            10 => {
                for _ in 0..count {
                    reader.index(reader.body_index)?;
                    reader.u8()?;
                    reader.floats::<6>()?;
                }
                MorphOffsets::Impulse
            }
            other => return bad(format!("morph `{name}` is of kind {other}")),
        };
        model.morphs.push(Morph {
            name,
            name_en,
            panel,
            offsets,
        });
    }

    // Display frames: which bones and morphs the editor lists together.
    let frames = reader.count(4, "display frames")?;
    for _ in 0..frames {
        reader.text()?;
        reader.text()?;
        reader.u8()?;
        let entries = reader.count(2, "display frame entries")?;
        for _ in 0..entries {
            let size = if reader.u8()? == 0 {
                reader.bone_index
            } else {
                reader.morph_index
            };
            reader.index(size)?;
        }
    }

    let bodies = reader.count(4, "rigid bodies")?;
    for index in 0..bodies {
        let mut body = RigidBody {
            name: reader.text()?,
            name_en: reader.text()?,
            bone: reader.bone()?,
            group: reader.u8()?,
            mask: reader.u16()?,
            ..RigidBody::default()
        };
        body.shape = match reader.u8()? {
            0 => BodyShape::Sphere,
            1 => BodyShape::Box,
            2 => BodyShape::Capsule,
            other => return bad(format!("rigid body {index} has shape {other}")),
        };
        body.size = reader.floats()?;
        body.position = reader.floats()?;
        body.rotation = reader.floats()?;
        [
            body.mass,
            body.linear_damping,
            body.angular_damping,
            body.restitution,
            body.friction,
        ] = reader.floats()?;
        body.mode = match reader.u8()? {
            0 => BodyMode::Static,
            1 => BodyMode::Dynamic,
            2 => BodyMode::DynamicWithBone,
            other => return bad(format!("rigid body {index} has mode {other}")),
        };
        model.rigid_bodies.push(body);
    }

    let joints = reader.count(4, "joints")?;
    for index in 0..joints {
        let joint = Joint {
            name: reader.text()?,
            name_en: reader.text()?,
            kind: reader.u8()?,
            a: reader.index(reader.body_index)?,
            b: reader.index(reader.body_index)?,
            position: reader.floats()?,
            rotation: reader.floats()?,
            linear_lower: reader.floats()?,
            linear_upper: reader.floats()?,
            angular_lower: reader.floats()?,
            angular_upper: reader.floats()?,
            linear_spring: reader.floats()?,
            angular_spring: reader.floats()?,
        };
        for body in [joint.a, joint.b] {
            if body >= bodies as i32 {
                return bad(format!("joint {index} ties rigid body {body}, of {bodies}"));
            }
        }
        model.joints.push(joint);
    }

    // PMX 2.1 may go on with soft bodies.
    if version >= 2.1 && reader.bytes.len() >= 4 {
        model.soft_bodies = reader.i32()? > 0;
    }

    // What names a bone names one the model has, or none.
    let bone_exists = |bone: i32| bone < bones as i32;
    for (index, vertex) in model.vertices.iter().enumerate() {
        let named: &[i32] = match &vertex.skinning {
            Skinning::Bdef1 { bone } => std::slice::from_ref(bone),
            Skinning::Bdef2 { bones, .. } | Skinning::Sdef { bones, .. } => bones,
            Skinning::Bdef4 { bones, .. } | Skinning::Qdef { bones, .. } => bones,
        };
        if let Some(bone) = named.iter().find(|bone| !bone_exists(**bone)) {
            return bad(format!("vertex {index} follows bone {bone}, of {bones}"));
        }
    }
    for (index, bone) in model.bones.iter().enumerate() {
        let mut named = vec![bone.parent];
        named.extend(bone.append.map(|(bone, _)| bone));
        if let Some(ik) = &bone.ik {
            named.push(ik.target);
            named.extend(ik.links.iter().map(|link| link.bone));
        }
        if let Some(other) = named.into_iter().find(|bone| !bone_exists(*bone)) {
            return bad(format!("bone {index} names bone {other}, of {bones}"));
        }
    }
    if let Some(body) = model
        .rigid_bodies
        .iter()
        .position(|body| !bone_exists(body.bone))
    {
        return bad(format!("rigid body {body} follows a bone the model lacks"));
    }
    Ok(model)
}
