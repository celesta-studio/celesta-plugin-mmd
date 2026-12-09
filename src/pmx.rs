//! The PMX model format, versions 2.0 and 2.1: what MikuMikuDance models
//! are written in. `read` takes a file's bytes to a `Model`, in the
//! file's own terms: MMD's left-handed space and units, indices as the
//! file has them. Nothing here trusts the file: every count and index is
//! checked against what the bytes hold.
//!
//! PMX 2.1's soft bodies are not read: a model that has them is read up
//! to them.

use std::fmt;

#[cfg(test)]
pub(crate) mod fixtures;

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

#[cfg(test)]
mod tests {
    use super::fixtures::{Layout, sample, sample_2_1, write, write_as};
    use super::*;

    /// Text in UTF-8, and every kind of index a different size from the
    /// kinds read beside it.
    const SMALL_VERTICES: Layout = Layout {
        utf8: true,
        vertex_index: 1,
        texture_index: 2,
        material_index: 4,
        bone_index: 1,
        morph_index: 2,
        body_index: 4,
    };

    /// The other way about, in UTF-16.
    const SMALL_MATERIALS: Layout = Layout {
        utf8: false,
        vertex_index: 2,
        texture_index: 4,
        material_index: 1,
        bone_index: 4,
        morph_index: 1,
        body_index: 2,
    };

    /// Why `read` refuses `model` once written.
    fn refusal(model: &Model) -> String {
        read(&write(model)).unwrap_err().0
    }

    /// A model with nothing in it: the header's 17 bytes, four empty
    /// texts, and the nine counts.
    fn empty() -> Vec<u8> {
        let bytes = write(&Model {
            version: 2.0,
            ..Model::default()
        });
        assert_eq!(bytes.len(), 17 + 4 * 4 + 9 * 4);
        bytes
    }

    #[test]
    fn a_written_model_is_read_back_the_same() {
        for model in [sample(), sample_2_1()] {
            assert_eq!(read(&write(&model)).unwrap(), model);
            for utf8 in [false, true] {
                for size in [1, 2, 4] {
                    let bytes = write_as(&model, Layout::uniform(utf8, size));
                    assert_eq!(
                        read(&bytes).unwrap(),
                        model,
                        "PMX {} with {size}-byte indices, UTF-8 {utf8}",
                        model.version
                    );
                }
            }
            for layout in [SMALL_VERTICES, SMALL_MATERIALS] {
                assert_eq!(
                    read(&write_as(&model, layout)).unwrap(),
                    model,
                    "{layout:?}"
                );
            }
        }
    }

    #[test]
    fn smaller_indices_and_utf8_make_a_smaller_file() {
        // The layouts are different files, not one file read three times.
        let model = sample();
        let wide = write_as(&model, Layout::uniform(false, 4)).len();
        let narrow = write_as(&model, Layout::uniform(false, 1)).len();
        assert!(narrow < wide);
        let model = Model {
            name_en: "plain".to_owned(),
            version: 2.0,
            ..Model::default()
        };
        let utf16 = write_as(&model, Layout::uniform(false, 4)).len();
        let utf8 = write_as(&model, Layout::uniform(true, 4)).len();
        assert_eq!(utf16 - utf8, 5);
    }

    #[test]
    fn the_sample_has_one_of_everything() {
        let model = sample_2_1();
        let weighted = |wanted: fn(&Skinning) -> bool| {
            model.vertices.iter().any(|vertex| wanted(&vertex.skinning))
        };
        assert!(weighted(|skinning| matches!(
            skinning,
            Skinning::Bdef1 { .. }
        )));
        assert!(weighted(|skinning| matches!(
            skinning,
            Skinning::Bdef2 { .. }
        )));
        assert!(weighted(|skinning| matches!(
            skinning,
            Skinning::Bdef4 { .. }
        )));
        assert!(weighted(|skinning| matches!(
            skinning,
            Skinning::Sdef { .. }
        )));
        assert!(weighted(|skinning| matches!(
            skinning,
            Skinning::Qdef { .. }
        )));
        let morphed = |wanted: fn(&MorphOffsets) -> bool| {
            model.morphs.iter().any(|morph| wanted(&morph.offsets))
        };
        assert!(morphed(|offsets| matches!(offsets, MorphOffsets::Group(_))));
        assert!(morphed(|offsets| matches!(
            offsets,
            MorphOffsets::Vertex(_)
        )));
        assert!(morphed(|offsets| matches!(offsets, MorphOffsets::Bone(_))));
        assert!(morphed(|offsets| matches!(
            offsets,
            MorphOffsets::Uv { channel: 0, .. }
        )));
        assert!(morphed(|offsets| matches!(
            offsets,
            MorphOffsets::Uv { channel: 1, .. }
        )));
        assert!(morphed(|offsets| matches!(
            offsets,
            MorphOffsets::Material(_)
        )));
        assert!(morphed(|offsets| matches!(offsets, MorphOffsets::Flip(_))));
        assert!(morphed(|offsets| matches!(offsets, MorphOffsets::Impulse)));
        for name in ["まばたき", "あ"] {
            let morph = model.morphs.iter().find(|morph| morph.name == name);
            assert!(matches!(
                morph.map(|morph| &morph.offsets),
                Some(MorphOffsets::Vertex(_))
            ));
        }
        let boned = |wanted: fn(&Bone) -> bool| model.bones.iter().any(wanted);
        assert!(boned(|bone| bone.ik.is_some()));
        assert!(boned(|bone| bone.append.is_some()));
        assert!(boned(|bone| bone.fixed_axis.is_some()));
        assert!(boned(|bone| bone.local_axes.is_some()));
        assert!(boned(|bone| bone.external_parent.is_some()));
        assert!(boned(|bone| matches!(bone.tail, Tail::Bone(_))));
        assert!(boned(|bone| matches!(bone.tail, Tail::Offset(_))));
        // Every vertex is drawn, and the materials draw every triangle.
        for vertex in 0..model.vertices.len() as u32 {
            assert!(model.indices.contains(&vertex));
        }
        let drawn: u32 = model
            .materials
            .iter()
            .map(|material| material.index_count)
            .sum();
        assert_eq!(drawn as usize, model.indices.len());
    }

    #[test]
    fn soft_bodies_are_noticed_and_not_read() {
        let mut model = sample_2_1();
        model.soft_bodies = true;
        assert!(read(&write(&model)).unwrap().soft_bodies);
        // PMX 2.0 has none to count.
        model.version = 2.0;
        assert!(!read(&write(&model)).unwrap().soft_bodies);
    }

    #[test]
    fn what_is_not_a_pmx_is_refused() {
        assert!(read(b"").is_err());
        assert!(read(b"PMX").is_err());
        assert!(
            read(b"Pmd\0\0\x80\x3f a model of another format")
                .unwrap_err()
                .0
                .contains("not a PMX file")
        );
        let mut bytes = write(&sample());
        bytes[..4].copy_from_slice(b"pmx ");
        assert!(read(&bytes).unwrap_err().0.contains("not a PMX file"));
    }

    #[test]
    fn other_versions_are_refused() {
        for version in [1.0_f32, 1.9, 2.2, 3.0, f32::NAN] {
            let mut model = sample();
            model.version = version;
            assert!(refusal(&model).contains("PMX version"), "version {version}");
        }
    }

    #[test]
    fn a_header_that_says_what_pmx_cannot_is_refused() {
        let bytes = write(&sample());
        let with = |at: usize, value: u8| {
            let mut bytes = bytes.clone();
            bytes[at] = value;
            read(&bytes).unwrap_err().0
        };
        assert!(with(8, 7).contains("7 header fields"));
        assert!(with(9, 2).contains("text encoding 2"));
        assert!(with(10, 5).contains("5 additional UVs"));
        for (field, what) in [
            "vertex",
            "texture",
            "material",
            "bone",
            "morph",
            "rigid body",
        ]
        .into_iter()
        .enumerate()
        {
            assert!(with(11 + field, 3).contains(&format!("{what} indices of 3 bytes")));
        }
    }

    #[test]
    fn a_file_cut_short_is_refused_wherever_it_is_cut() {
        for layout in [Layout::default(), SMALL_VERTICES] {
            let bytes = write_as(&sample(), layout);
            for length in 0..bytes.len() {
                assert!(
                    read(&bytes[..length]).is_err(),
                    "{length} bytes of {}",
                    bytes.len()
                );
            }
        }
    }

    #[test]
    fn a_2_1_file_may_end_before_its_count_of_soft_bodies() {
        let model = sample_2_1();
        let bytes = write(&model);
        let counted = bytes.len() - 4;
        for length in 0..counted {
            assert!(
                read(&bytes[..length]).is_err(),
                "{length} bytes of {}",
                bytes.len()
            );
        }
        // The count is read when all four of its bytes are there.
        for length in counted..=bytes.len() {
            assert_eq!(read(&bytes[..length]).unwrap(), model);
        }
    }

    #[test]
    fn a_count_the_file_does_not_hold_is_refused() {
        let bytes = empty();
        // The model's name, then the counts of vertices, triangle indices,
        // textures, materials, bones, morphs, display frames, rigid
        // bodies, and joints.
        let counts = std::iter::once(17).chain((0..9).map(|count| 33 + 4 * count));
        for at in counts {
            for count in [i32::MAX, 1 << 20, -1, i32::MIN] {
                let mut bytes = bytes.clone();
                bytes[at..at + 4].copy_from_slice(&count.to_le_bytes());
                let refusal = read(&bytes).unwrap_err().0;
                assert!(
                    refusal.contains(&format!("{count} ")) && refusal.contains("bytes left"),
                    "{count} at byte {at}: {refusal}"
                );
            }
        }
        // And inside a section: an IK bone's links, a morph's offsets.
        let bytes = one_morph();
        // The links follow the IK's target, iterations, and limit angle.
        let links = bytes
            .windows(8)
            .position(|window| window == [5, 0, 0, 0, 20, 0, 0, 0])
            .expect("the IK is written")
            + 12;
        assert_eq!(bytes[links..links + 4], [2, 0, 0, 0]);
        for (at, what) in [
            (links, "IK links"),
            (morph_offsets(&bytes), "morph offsets"),
        ] {
            let mut bytes = bytes.clone();
            bytes[at..at + 4].copy_from_slice(&i32::MAX.to_le_bytes());
            let refusal = read(&bytes).unwrap_err().0;
            assert!(
                refusal.contains(&format!("{} {what}", i32::MAX)),
                "{refusal}"
            );
        }
    }

    /// The sample with `まばたき` its only morph, in UTF-8 with four-byte
    /// indices.
    fn one_morph() -> Vec<u8> {
        let mut model = sample();
        model.morphs.truncate(1);
        write_as(&model, Layout::uniform(true, 4))
    }

    /// Where `one_morph` counts its morph's offsets: after the morph's
    /// English name, its panel, and its kind.
    fn morph_offsets(bytes: &[u8]) -> usize {
        let name = b"blink";
        let at = bytes
            .windows(name.len())
            .position(|window| window == name)
            .expect("the morph's name is written");
        let count = at + name.len() + 2;
        assert_eq!(bytes[count - 1..count + 4], [1, 1, 0, 0, 0]);
        count
    }

    #[test]
    fn a_vertex_that_follows_a_bone_the_model_lacks_is_refused() {
        let mut model = sample();
        model.vertices[0].skinning = Skinning::Bdef1 { bone: 10 };
        assert!(refusal(&model).contains("vertex 0 follows bone 10, of 10"));
        let mut model = sample();
        model.vertices[2].skinning = Skinning::Bdef4 {
            bones: [0, 1, 2, 99],
            weights: [0.25; 4],
        };
        assert!(refusal(&model).contains("vertex 2 follows bone 99"));
        let mut model = sample();
        model.vertices[3].skinning = Skinning::Bdef2 {
            bones: [3, 50],
            weight: 0.5,
        };
        assert!(refusal(&model).contains("vertex 3 follows bone 50"));
    }

    #[test]
    fn a_vertex_may_follow_no_bone() {
        let mut model = sample();
        model.vertices[0].skinning = Skinning::Bdef1 { bone: -1 };
        assert_eq!(read(&write(&model)).unwrap(), model);
    }

    #[test]
    fn a_triangle_of_a_vertex_the_model_lacks_is_refused() {
        let mut model = sample();
        model.indices[4] = 5;
        assert!(refusal(&model).contains("a triangle names vertex 5, of 5"));
        // A one-byte vertex index is not signed: 255 is a vertex.
        model.indices[4] = 255;
        let bytes = write_as(&model, Layout::uniform(false, 1));
        assert!(read(&bytes).unwrap_err().0.contains("vertex 255"));
        let mut model = sample();
        model.indices.pop();
        assert!(refusal(&model).contains("5 triangle indices"));
    }

    #[test]
    fn a_material_with_a_texture_the_model_lacks_is_refused() {
        let slots: [fn(&mut Material, i32); 3] = [
            |material, texture| material.texture = texture,
            |material, texture| material.sphere_texture = texture,
            |material, texture| material.toon = Toon::Texture(texture),
        ];
        for set in slots {
            for texture in [4, 99, -2] {
                let mut model = sample();
                set(&mut model.materials[1], texture);
                assert!(
                    refusal(&model).contains(&format!("material 1 uses texture {texture}, of 4"))
                );
            }
            // No texture is −1.
            let mut model = sample();
            set(&mut model.materials[1], -1);
            assert_eq!(read(&write(&model)).unwrap(), model);
        }
    }

    #[test]
    fn materials_that_draw_more_than_the_triangles_are_refused() {
        let mut model = sample();
        model.materials[1].index_count = 6;
        assert!(refusal(&model).contains("the materials draw 9 indices, of 6"));
        let mut model = sample();
        model.materials[0].index_count = 4;
        assert!(refusal(&model).contains("material 0 draws 4 indices"));
        let mut model = sample();
        model.materials[0].index_count = u32::MAX - 2;
        assert!(refusal(&model).contains("material 0 draws -3 indices"));
        // They may draw fewer.
        let mut model = sample();
        model.materials[1].index_count = 0;
        assert_eq!(read(&write(&model)).unwrap(), model);
    }

    #[test]
    fn a_morph_of_a_vertex_the_model_lacks_is_read_as_written() {
        // Nothing refuses it here: building the scene leaves out the
        // offsets of vertices it has not got.
        let mut model = sample();
        model.morphs[0].offsets = MorphOffsets::Vertex(vec![(99, [0.0, 1.0, 0.0])]);
        model.morphs[2].offsets = MorphOffsets::Uv {
            channel: 0,
            offsets: vec![(99, [0.5; 4])],
        };
        assert_eq!(read(&write(&model)).unwrap(), model);
    }

    #[test]
    fn a_morph_of_a_kind_pmx_has_not_is_refused() {
        let mut bytes = one_morph();
        let kind = morph_offsets(&bytes) - 1;
        bytes[kind] = 11;
        assert!(
            read(&bytes)
                .unwrap_err()
                .0
                .contains("morph `まばたき` is of kind 11")
        );
    }

    #[test]
    fn a_bone_that_names_a_bone_the_model_lacks_is_refused() {
        let mut model = sample();
        model.bones[1].parent = 10;
        assert!(refusal(&model).contains("bone 1 names bone 10, of 10"));
        let mut model = sample();
        model.bones[8].append = Some((12, 0.5));
        assert!(refusal(&model).contains("bone 8 names bone 12"));
        let mut model = sample();
        model.bones[6].ik.as_mut().unwrap().target = 40;
        assert!(refusal(&model).contains("bone 6 names bone 40"));
        let mut model = sample();
        model.bones[6].ik.as_mut().unwrap().links[1].bone = 41;
        assert!(refusal(&model).contains("bone 6 names bone 41"));
    }

    #[test]
    fn a_rigid_body_or_joint_that_names_what_the_model_lacks_is_refused() {
        let mut model = sample();
        model.rigid_bodies[1].bone = 10;
        assert!(refusal(&model).contains("rigid body 1 follows a bone the model lacks"));
        let mut model = sample();
        model.joints[0].b = 2;
        assert!(refusal(&model).contains("joint 0 ties rigid body 2, of 2"));
        // A rigid body may follow no bone.
        let mut model = sample();
        model.rigid_bodies[1].bone = -1;
        assert_eq!(read(&write(&model)).unwrap(), model);
    }

    #[test]
    fn no_changed_count_or_index_makes_the_reader_panic() {
        // Every four bytes of the file in turn hold a count too great, a
        // negative one, and a small wrong one. Whether the file is still
        // read does not matter; that the reader returns does.
        for (model, layout) in [
            (sample_2_1(), Layout::default()),
            (sample(), SMALL_VERTICES),
        ] {
            let bytes = write_as(&model, layout);
            for at in 0..bytes.len() - 3 {
                for value in [i32::MAX, -1, 0x0101_0101, 0] {
                    let mut bytes = bytes.clone();
                    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
                    let _ = read(&bytes);
                }
            }
        }
    }
}
