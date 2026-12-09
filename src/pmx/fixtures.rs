//! PMX files made for tests: a writer that is `read` backwards, and a
//! small model that has one of everything `read` keeps.

use super::*;

/// How a file writes its text and its indices: the header fields `read`
/// goes by. Each index size is 1, 2, or 4 bytes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Layout {
    pub utf8: bool,
    pub vertex_index: u8,
    pub texture_index: u8,
    pub material_index: u8,
    pub bone_index: u8,
    pub morph_index: u8,
    pub body_index: u8,
}

impl Layout {
    /// Every index of `size` bytes.
    pub(crate) fn uniform(utf8: bool, size: u8) -> Self {
        Self {
            utf8,
            vertex_index: size,
            texture_index: size,
            material_index: size,
            bone_index: size,
            morph_index: size,
            body_index: size,
        }
    }
}

impl Default for Layout {
    /// UTF-16 text and four-byte indices.
    fn default() -> Self {
        Self::uniform(false, 4)
    }
}

/// The bytes written so far, and how text and indices are written.
struct Writer {
    bytes: Vec<u8>,
    layout: Layout,
}

impl Writer {
    fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    fn u16(&mut self, value: u16) {
        self.bytes.extend(value.to_le_bytes());
    }

    fn i32(&mut self, value: i32) {
        self.bytes.extend(value.to_le_bytes());
    }

    fn count(&mut self, count: usize) {
        self.i32(i32::try_from(count).expect("a count an i32 holds"));
    }

    fn floats(&mut self, values: &[f32]) {
        for value in values {
            self.bytes.extend(value.to_le_bytes());
        }
    }

    fn text(&mut self, text: &str) {
        let encoded: Vec<u8> = if self.layout.utf8 {
            text.as_bytes().to_vec()
        } else {
            text.encode_utf16().flat_map(u16::to_le_bytes).collect()
        };
        self.count(encoded.len());
        self.bytes.extend(encoded);
    }

    /// An index of `size` bytes that may be −1. One the size cannot hold
    /// is a mistake in the test.
    fn index(&mut self, value: i32, size: u8) {
        match size {
            1 => self.u8(i8::try_from(value).expect("an index one byte holds") as u8),
            2 => self.u16(i16::try_from(value).expect("an index two bytes hold") as u16),
            4 => self.i32(value),
            other => panic!("indices of {other} bytes"),
        }
    }

    /// A vertex index: unsigned at one and two bytes.
    fn vertex(&mut self, value: u32) {
        match self.layout.vertex_index {
            1 => self.u8(u8::try_from(value).expect("a vertex one byte holds")),
            2 => self.u16(u16::try_from(value).expect("a vertex two bytes hold")),
            4 => self.i32(value as i32),
            other => panic!("vertex indices of {other} bytes"),
        }
    }

    fn texture(&mut self, value: i32) {
        self.index(value, self.layout.texture_index);
    }

    fn bone(&mut self, value: i32) {
        self.index(value, self.layout.bone_index);
    }
}

/// `model` as a PMX file with UTF-16 text and four-byte indices.
pub(crate) fn write(model: &Model) -> Vec<u8> {
    write_as(model, Layout::default())
}

/// `model` as a PMX file laid out as `layout` says: what `read` takes back
/// to `model`. Indices are written as they are, in range or not; a bone
/// whose flags and fields disagree is a mistake in the test.
///
/// What a `Model` does not keep is still written, for `read` to pass over:
/// a display frame for the bones and one for the morphs, an impulse
/// morph's offset, and PMX 2.1's count of soft bodies.
pub(crate) fn write_as(model: &Model, layout: Layout) -> Vec<u8> {
    let mut writer = Writer {
        bytes: b"PMX ".to_vec(),
        layout,
    };
    writer.floats(&[model.version]);
    writer.u8(8);
    writer.u8(u8::from(layout.utf8));
    writer.u8(u8::try_from(model.additional_uvs).expect("a count of additional UVs"));
    for size in [
        layout.vertex_index,
        layout.texture_index,
        layout.material_index,
        layout.bone_index,
        layout.morph_index,
        layout.body_index,
    ] {
        writer.u8(size);
    }
    writer.text(&model.name);
    writer.text(&model.name_en);
    writer.text(&model.comment);
    writer.text(&model.comment_en);

    writer.count(model.vertices.len());
    for vertex in &model.vertices {
        writer.floats(&vertex.position);
        writer.floats(&vertex.normal);
        writer.floats(&vertex.uv);
        for uv in vertex.additional_uvs.iter().take(model.additional_uvs) {
            writer.floats(uv);
        }
        match &vertex.skinning {
            Skinning::Bdef1 { bone } => {
                writer.u8(0);
                writer.bone(*bone);
            }
            Skinning::Bdef2 { bones, weight } => {
                writer.u8(1);
                bones.iter().for_each(|bone| writer.bone(*bone));
                writer.floats(&[*weight]);
            }
            Skinning::Bdef4 { bones, weights } | Skinning::Qdef { bones, weights } => {
                writer.u8(match vertex.skinning {
                    Skinning::Qdef { .. } => 4,
                    _ => 2,
                });
                bones.iter().for_each(|bone| writer.bone(*bone));
                writer.floats(weights);
            }
            Skinning::Sdef {
                bones,
                weight,
                c,
                r0,
                r1,
            } => {
                writer.u8(3);
                bones.iter().for_each(|bone| writer.bone(*bone));
                writer.floats(&[*weight]);
                writer.floats(c);
                writer.floats(r0);
                writer.floats(r1);
            }
        }
        writer.floats(&[vertex.edge_scale]);
    }

    writer.count(model.indices.len());
    for vertex in &model.indices {
        writer.vertex(*vertex);
    }

    writer.count(model.textures.len());
    for texture in &model.textures {
        writer.text(texture);
    }

    writer.count(model.materials.len());
    for material in &model.materials {
        writer.text(&material.name);
        writer.text(&material.name_en);
        writer.floats(&material.diffuse);
        writer.floats(&material.specular);
        writer.floats(&[material.specular_power]);
        writer.floats(&material.ambient);
        writer.u8(u8::from(material.no_cull)
            | u8::from(material.ground_shadow) << 1
            | u8::from(material.cast_shadow) << 2
            | u8::from(material.receive_shadow) << 3
            | u8::from(material.edge) << 4);
        writer.floats(&material.edge_color);
        writer.floats(&[material.edge_size]);
        writer.texture(material.texture);
        writer.texture(material.sphere_texture);
        writer.u8(match material.sphere_mode {
            SphereMode::None => 0,
            SphereMode::Multiply => 1,
            SphereMode::Add => 2,
            SphereMode::SubTexture => 3,
        });
        match material.toon {
            Toon::Texture(texture) => {
                writer.u8(0);
                writer.texture(texture);
            }
            Toon::Shared(number) => {
                writer.u8(1);
                writer.u8(number);
            }
        }
        writer.text(&material.memo);
        writer.i32(material.index_count as i32);
    }

    writer.count(model.bones.len());
    for bone in &model.bones {
        let has = |flags: u16| bone.flags & flags != 0;
        writer.text(&bone.name);
        writer.text(&bone.name_en);
        writer.floats(&bone.position);
        writer.bone(bone.parent);
        writer.i32(bone.deform_layer);
        writer.u16(bone.flags);
        match bone.tail {
            Tail::Bone(tail) => {
                assert!(has(Bone::TAIL_IS_BONE), "`{}` points at a bone", bone.name);
                writer.bone(tail);
            }
            Tail::Offset(offset) => {
                assert!(
                    !has(Bone::TAIL_IS_BONE),
                    "`{}` points at an offset",
                    bone.name
                );
                writer.floats(&offset);
            }
        }
        assert_eq!(
            bone.append.is_some(),
            has(Bone::APPEND_ROTATE | Bone::APPEND_TRANSLATE),
            "whether `{}` is appended to",
            bone.name
        );
        if let Some((from, ratio)) = bone.append {
            writer.bone(from);
            writer.floats(&[ratio]);
        }
        assert_eq!(
            bone.fixed_axis.is_some(),
            has(Bone::FIXED_AXIS),
            "whether `{}` has a fixed axis",
            bone.name
        );
        if let Some(axis) = bone.fixed_axis {
            writer.floats(&axis);
        }
        assert_eq!(
            bone.local_axes.is_some(),
            has(Bone::LOCAL_AXES),
            "whether `{}` has local axes",
            bone.name
        );
        if let Some((x, z)) = bone.local_axes {
            writer.floats(&x);
            writer.floats(&z);
        }
        assert_eq!(
            bone.external_parent.is_some(),
            has(Bone::EXTERNAL_PARENT),
            "whether `{}` has an external parent",
            bone.name
        );
        if let Some(parent) = bone.external_parent {
            writer.i32(parent);
        }
        assert_eq!(
            bone.ik.is_some(),
            has(Bone::IK),
            "whether `{}` is an IK bone",
            bone.name
        );
        if let Some(ik) = &bone.ik {
            writer.bone(ik.target);
            writer.i32(ik.iterations);
            writer.floats(&[ik.limit_angle]);
            writer.count(ik.links.len());
            for link in &ik.links {
                writer.bone(link.bone);
                writer.u8(u8::from(link.limits.is_some()));
                if let Some((least, greatest)) = link.limits {
                    writer.floats(&least);
                    writer.floats(&greatest);
                }
            }
        }
    }

    writer.count(model.morphs.len());
    for morph in &model.morphs {
        writer.text(&morph.name);
        writer.text(&morph.name_en);
        writer.u8(morph.panel);
        match &morph.offsets {
            MorphOffsets::Group(offsets) | MorphOffsets::Flip(offsets) => {
                writer.u8(match morph.offsets {
                    MorphOffsets::Flip(_) => 9,
                    _ => 0,
                });
                writer.count(offsets.len());
                for (other, weight) in offsets {
                    writer.index(*other, layout.morph_index);
                    writer.floats(&[*weight]);
                }
            }
            MorphOffsets::Vertex(offsets) => {
                writer.u8(1);
                writer.count(offsets.len());
                for (vertex, offset) in offsets {
                    writer.vertex(*vertex);
                    writer.floats(offset);
                }
            }
            MorphOffsets::Bone(offsets) => {
                writer.u8(2);
                writer.count(offsets.len());
                for offset in offsets {
                    writer.bone(offset.bone);
                    writer.floats(&offset.translation);
                    writer.floats(&offset.rotation);
                }
            }
            MorphOffsets::Uv { channel, offsets } => {
                assert!(*channel <= 4, "`{}` moves UV {channel}", morph.name);
                writer.u8(3 + channel);
                writer.count(offsets.len());
                for (vertex, offset) in offsets {
                    writer.vertex(*vertex);
                    writer.floats(offset);
                }
            }
            MorphOffsets::Material(offsets) => {
                writer.u8(8);
                writer.count(offsets.len());
                for offset in offsets {
                    writer.index(offset.material, layout.material_index);
                    writer.u8(u8::from(offset.add));
                    writer.floats(&offset.diffuse);
                    writer.floats(&offset.specular);
                    writer.floats(&[offset.specular_power]);
                    writer.floats(&offset.ambient);
                    writer.floats(&offset.edge_color);
                    writer.floats(&[offset.edge_size]);
                    writer.floats(&offset.texture);
                    writer.floats(&offset.sphere);
                    writer.floats(&offset.toon);
                }
            }
            MorphOffsets::Impulse => {
                // One push on the first rigid body: a body, whether it is
                // in the body's own space, a velocity, and a torque.
                writer.u8(10);
                writer.count(1);
                writer.index(0, layout.body_index);
                writer.u8(1);
                writer.floats(&[0.0, 1.0, 0.0, 0.0, 0.0, 0.5]);
            }
        }
    }

    // The display frames: one of every bone, one of every morph.
    writer.count(usize::from(!model.bones.is_empty()) + usize::from(!model.morphs.is_empty()));
    if !model.bones.is_empty() {
        writer.text("Root");
        writer.text("Root");
        writer.u8(1);
        writer.count(model.bones.len());
        for bone in 0..model.bones.len() {
            writer.u8(0);
            writer.bone(bone as i32);
        }
    }
    if !model.morphs.is_empty() {
        writer.text("表情");
        writer.text("Exp");
        writer.u8(1);
        writer.count(model.morphs.len());
        for morph in 0..model.morphs.len() {
            writer.u8(1);
            writer.index(morph as i32, layout.morph_index);
        }
    }

    writer.count(model.rigid_bodies.len());
    for body in &model.rigid_bodies {
        writer.text(&body.name);
        writer.text(&body.name_en);
        writer.bone(body.bone);
        writer.u8(body.group);
        writer.u16(body.mask);
        writer.u8(match body.shape {
            BodyShape::Sphere => 0,
            BodyShape::Box => 1,
            BodyShape::Capsule => 2,
        });
        writer.floats(&body.size);
        writer.floats(&body.position);
        writer.floats(&body.rotation);
        writer.floats(&[
            body.mass,
            body.linear_damping,
            body.angular_damping,
            body.restitution,
            body.friction,
        ]);
        writer.u8(match body.mode {
            BodyMode::Static => 0,
            BodyMode::Dynamic => 1,
            BodyMode::DynamicWithBone => 2,
        });
    }

    writer.count(model.joints.len());
    for joint in &model.joints {
        writer.text(&joint.name);
        writer.text(&joint.name_en);
        writer.u8(joint.kind);
        writer.index(joint.a, layout.body_index);
        writer.index(joint.b, layout.body_index);
        writer.floats(&joint.position);
        writer.floats(&joint.rotation);
        writer.floats(&joint.linear_lower);
        writer.floats(&joint.linear_upper);
        writer.floats(&joint.angular_lower);
        writer.floats(&joint.angular_upper);
        writer.floats(&joint.linear_spring);
        writer.floats(&joint.angular_spring);
    }

    // Only the count of soft bodies: `read` stops there.
    if model.version >= 2.1 {
        writer.i32(i32::from(model.soft_bodies));
    }
    writer.bytes
}

const TURNS: u16 = Bone::ROTATABLE | Bone::VISIBLE;

fn bone(name: &str, name_en: &str, position: [f32; 3], parent: i32, flags: u16) -> Bone {
    Bone {
        name: name.to_owned(),
        name_en: name_en.to_owned(),
        position,
        parent,
        flags,
        tail: Tail::Offset([0.0, 1.0, 0.0]),
        ..Bone::default()
    }
}

fn vertex(position: [f32; 3], uv: [f32; 2], skinning: Skinning) -> Vertex {
    Vertex {
        position,
        normal: [0.0, 0.0, -1.0],
        uv,
        // The model has one additional UV.
        additional_uvs: [[uv[0], uv[1], 0.25, 0.5], [0.0; 4], [0.0; 4], [0.0; 4]],
        skinning,
        edge_scale: 1.0,
    }
}

fn morph(name: &str, name_en: &str, panel: u8, offsets: MorphOffsets) -> Morph {
    Morph {
        name: name.to_owned(),
        name_en: name_en.to_owned(),
        panel,
        offsets,
    }
}

/// A PMX 2.0 model with one of everything `read` keeps from 2.0.
///
/// Bones: 0 `センター`, 1 `上半身`, 2 `頭` (local axes), 3 `左足`,
/// 4 `左ひざ`, 5 `左足首`, 6 `左足ＩＫ` (reaches 5 through 4, which has
/// limits, and 3), 7 `左腕捩` (fixed axis), 8 `左腕捩1` (takes half of 7's
/// rotation), 9 `髪`.
///
/// Five vertices, weighted BDEF1, BDEF2, BDEF4, SDEF, and BDEF1 to `髪`,
/// in two triangles: the first is material 0 `体` (`toon03.bmp`, a
/// multiplied sphere, an edge, shadows), the second material 1 `顔` (toon
/// from a texture, both faces drawn, no edge).
///
/// Morphs: 0 `まばたき` and 1 `あ` (vertex), 2 `UV移動` (UV),
/// 3 `追加UV移動` (additional UV 1), 4 `首かしげ` (bone), 5 `照れ`
/// (material), 6 `笑い` (group of 0 and 1).
///
/// Rigid bodies: 0 `頭` follows bone 2, 1 `髪` is dynamic on bone 9; joint
/// 0 `髪` ties them.
pub(crate) fn sample() -> Model {
    let vertices = vec![
        vertex([0.0, 10.0, 0.0], [0.0, 0.0], Skinning::Bdef1 { bone: 0 }),
        vertex(
            [1.0, 10.0, 0.0],
            [1.0, 0.0],
            Skinning::Bdef2 {
                bones: [1, 2],
                weight: 0.75,
            },
        ),
        vertex(
            [0.0, 11.0, 0.0],
            [0.0, 1.0],
            Skinning::Bdef4 {
                bones: [0, 1, 2, -1],
                weights: [0.5, 0.25, 0.25, 0.0],
            },
        ),
        vertex(
            [1.0, 5.0, 0.0],
            [1.0, 1.0],
            Skinning::Sdef {
                bones: [3, 4],
                weight: 0.5,
                c: [1.0, 5.0, 0.0],
                r0: [1.0, 5.5, 0.0],
                r1: [1.0, 4.5, 0.0],
            },
        ),
        Vertex {
            edge_scale: 0.5,
            ..vertex([0.0, 13.0, 1.0], [0.5, 0.5], Skinning::Bdef1 { bone: 9 })
        },
    ];

    let materials = vec![
        Material {
            name: "体".to_owned(),
            name_en: "Body".to_owned(),
            diffuse: [0.8, 0.7, 0.6, 1.0],
            specular: [0.1, 0.2, 0.3],
            specular_power: 5.0,
            ambient: [0.4, 0.35, 0.3],
            no_cull: false,
            ground_shadow: true,
            cast_shadow: true,
            receive_shadow: true,
            edge: true,
            edge_color: [0.1, 0.1, 0.1, 1.0],
            edge_size: 1.5,
            texture: 0,
            sphere_texture: 3,
            sphere_mode: SphereMode::Multiply,
            toon: Toon::Shared(2),
            memo: "body".to_owned(),
            index_count: 3,
        },
        Material {
            name: "顔".to_owned(),
            name_en: "Face".to_owned(),
            diffuse: [1.0, 0.9, 0.8, 0.5],
            specular: [0.0, 0.0, 0.0],
            specular_power: 0.0,
            ambient: [0.5, 0.45, 0.4],
            no_cull: true,
            ground_shadow: false,
            cast_shadow: false,
            receive_shadow: false,
            edge: false,
            edge_color: [0.0, 0.0, 0.0, 1.0],
            edge_size: 0.0,
            texture: 1,
            sphere_texture: -1,
            sphere_mode: SphereMode::None,
            toon: Toon::Texture(2),
            memo: String::new(),
            index_count: 3,
        },
    ];

    let bones = vec![
        bone(
            "センター",
            "center",
            [0.0, 8.0, 0.0],
            -1,
            TURNS | Bone::MOVABLE,
        ),
        Bone {
            tail: Tail::Bone(2),
            ..bone(
                "上半身",
                "upper body",
                [0.0, 10.0, 0.0],
                0,
                TURNS | Bone::TAIL_IS_BONE,
            )
        },
        Bone {
            local_axes: Some(([1.0, 0.0, 0.0], [0.0, 0.0, 1.0])),
            ..bone("頭", "head", [0.0, 12.0, 0.0], 1, TURNS | Bone::LOCAL_AXES)
        },
        Bone {
            tail: Tail::Bone(4),
            ..bone(
                "左足",
                "leg_L",
                [1.0, 6.0, 0.0],
                0,
                TURNS | Bone::TAIL_IS_BONE,
            )
        },
        Bone {
            tail: Tail::Bone(5),
            ..bone(
                "左ひざ",
                "knee_L",
                [1.0, 3.0, -0.25],
                3,
                TURNS | Bone::TAIL_IS_BONE,
            )
        },
        bone("左足首", "ankle_L", [1.0, 0.5, 0.0], 4, TURNS),
        Bone {
            deform_layer: 1,
            ik: Some(Ik {
                target: 5,
                iterations: 20,
                limit_angle: 2.0,
                links: vec![
                    IkLink {
                        bone: 4,
                        limits: Some(([-3.0, 0.0, 0.0], [-0.01, 0.0, 0.0])),
                    },
                    IkLink {
                        bone: 3,
                        limits: None,
                    },
                ],
            }),
            ..bone(
                "左足ＩＫ",
                "leg IK_L",
                [1.0, 0.5, 0.0],
                -1,
                TURNS | Bone::MOVABLE | Bone::IK,
            )
        },
        Bone {
            fixed_axis: Some([1.0, 0.0, 0.0]),
            ..bone(
                "左腕捩",
                "arm twist_L",
                [2.0, 11.0, 0.0],
                1,
                TURNS | Bone::FIXED_AXIS,
            )
        },
        Bone {
            append: Some((7, 0.5)),
            ..bone(
                "左腕捩1",
                "arm twist1_L",
                [1.5, 11.0, 0.0],
                1,
                TURNS | Bone::APPEND_ROTATE,
            )
        },
        bone("髪", "hair", [0.0, 13.0, 0.5], 2, TURNS),
    ];

    let morphs = vec![
        morph(
            "まばたき",
            "blink",
            2,
            MorphOffsets::Vertex(vec![(1, [0.0, -0.125, 0.0])]),
        ),
        morph(
            "あ",
            "a",
            3,
            MorphOffsets::Vertex(vec![(2, [0.0, -0.25, 0.0]), (3, [0.0, 0.25, 0.125])]),
        ),
        morph(
            "UV移動",
            "uv",
            4,
            MorphOffsets::Uv {
                channel: 0,
                offsets: vec![(0, [0.25, 0.5, 0.0, 0.0])],
            },
        ),
        morph(
            "追加UV移動",
            "additional uv",
            4,
            MorphOffsets::Uv {
                channel: 1,
                offsets: vec![(4, [0.125, 0.0, 0.5, 1.0])],
            },
        ),
        morph(
            "首かしげ",
            "tilt",
            4,
            MorphOffsets::Bone(vec![BoneOffset {
                bone: 2,
                translation: [0.0, 0.5, 0.0],
                rotation: [0.0, 0.0, 0.6, 0.8],
            }]),
        ),
        morph(
            "照れ",
            "blush",
            4,
            MorphOffsets::Material(vec![
                MaterialOffset {
                    material: 1,
                    add: true,
                    diffuse: [0.25, 0.0, 0.0, 0.0],
                    specular: [0.0, 0.125, 0.0],
                    specular_power: 1.0,
                    ambient: [0.5, 0.0, 0.0],
                    edge_color: [0.0, 0.0, 0.0, 0.5],
                    edge_size: 0.25,
                    texture: [0.0, 0.0, 0.0, 0.0],
                    sphere: [0.0, 0.0, 0.0, 0.0],
                    toon: [0.0, 0.0, 0.0, 0.0],
                },
                // Every material, multiplied.
                MaterialOffset {
                    material: -1,
                    add: false,
                    diffuse: [1.0, 1.0, 1.0, 0.5],
                    specular: [1.0, 1.0, 1.0],
                    specular_power: 1.0,
                    ambient: [1.0, 1.0, 1.0],
                    edge_color: [1.0, 1.0, 1.0, 1.0],
                    edge_size: 1.0,
                    texture: [1.0, 1.0, 1.0, 1.0],
                    sphere: [1.0, 1.0, 1.0, 1.0],
                    toon: [1.0, 1.0, 1.0, 1.0],
                },
            ]),
        ),
        morph(
            "笑い",
            "smile",
            2,
            MorphOffsets::Group(vec![(0, 1.0), (1, 0.5)]),
        ),
    ];

    let rigid_bodies = vec![
        RigidBody {
            name: "頭".to_owned(),
            name_en: "head".to_owned(),
            bone: 2,
            group: 0,
            mask: 0xFFFE,
            shape: BodyShape::Sphere,
            size: [1.0, 0.0, 0.0],
            position: [0.0, 12.5, 0.0],
            rotation: [0.0, 0.0, 0.0],
            mass: 1.0,
            linear_damping: 0.5,
            angular_damping: 0.5,
            restitution: 0.0,
            friction: 0.5,
            mode: BodyMode::Static,
        },
        RigidBody {
            name: "髪".to_owned(),
            name_en: "hair".to_owned(),
            bone: 9,
            group: 1,
            mask: 0xFFFD,
            shape: BodyShape::Capsule,
            size: [0.25, 1.0, 0.0],
            position: [0.0, 13.0, 1.0],
            rotation: [0.5, 0.0, 0.0],
            mass: 0.25,
            linear_damping: 0.75,
            angular_damping: 0.875,
            restitution: 0.125,
            friction: 0.25,
            mode: BodyMode::Dynamic,
        },
    ];

    let joints = vec![Joint {
        name: "髪".to_owned(),
        name_en: "hair".to_owned(),
        kind: 0,
        a: 0,
        b: 1,
        position: [0.0, 13.0, 0.5],
        rotation: [0.0, 0.25, 0.0],
        linear_lower: [-0.125, -0.25, -0.5],
        linear_upper: [0.125, 0.25, 0.5],
        angular_lower: [-0.5, -0.25, -0.125],
        angular_upper: [0.5, 0.25, 0.125],
        linear_spring: [1.0, 2.0, 3.0],
        angular_spring: [10.0, 20.0, 30.0],
    }];

    Model {
        version: 2.0,
        name: "見本".to_owned(),
        name_en: "Sample".to_owned(),
        comment: "テスト用のモデル\r\n二行目".to_owned(),
        comment_en: "A model made for tests".to_owned(),
        additional_uvs: 1,
        vertices,
        indices: vec![0, 1, 2, 2, 3, 4],
        textures: vec![
            "tex\\body.png".to_owned(),
            "tex/顔.png".to_owned(),
            "toon\\ramp.bmp".to_owned(),
            "body.spa".to_owned(),
        ],
        materials,
        bones,
        morphs,
        rigid_bodies,
        joints,
        soft_bodies: false,
    }
}

/// `sample` as PMX 2.1, with what 2.1 adds: a sixth vertex weighted QDEF
/// in a third triangle (material 1's), bone 10 `外部親` (an external
/// parent, and half of bone 0's translation in its own space), and morphs
/// 7 `フリップ` (flip) and 8 `インパルス` (impulse).
pub(crate) fn sample_2_1() -> Model {
    let mut model = sample();
    model.version = 2.1;
    model.vertices.push(vertex(
        [1.0, 13.0, 1.0],
        [0.75, 0.25],
        Skinning::Qdef {
            bones: [2, 9, -1, -1],
            weights: [0.5, 0.5, 0.0, 0.0],
        },
    ));
    model.indices.extend([3, 4, 5]);
    model.materials[1].index_count += 3;
    model.bones.push(Bone {
        append: Some((0, 0.5)),
        external_parent: Some(0),
        ..bone(
            "外部親",
            "external parent",
            [0.0, 0.0, 0.0],
            -1,
            TURNS | Bone::APPEND_TRANSLATE | Bone::APPEND_LOCAL | Bone::EXTERNAL_PARENT,
        )
    });
    model.morphs.push(morph(
        "フリップ",
        "flip",
        4,
        MorphOffsets::Flip(vec![(0, 1.0), (1, 0.0)]),
    ));
    model
        .morphs
        .push(morph("インパルス", "impulse", 4, MorphOffsets::Impulse));
    model
}
