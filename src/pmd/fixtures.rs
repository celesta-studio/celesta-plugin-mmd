//! PMD files made by the tests: the parts of a model as the format holds
//! them, a writer for them, and a small model with one of everything the
//! reader converts.

use crate::motion::shift_jis;

/// No bone, in a bone index.
pub(crate) const NONE: u16 = 0xFFFF;

pub(crate) struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub bones: [u16; 2],
    /// The first bone's share, of 100.
    pub weight: u8,
    pub edge_off: bool,
}

pub(crate) struct Material {
    pub diffuse: [f32; 3],
    pub alpha: f32,
    pub specular_power: f32,
    pub specular: [f32; 3],
    pub ambient: [f32; 3],
    /// A place in the toon list, or 0xFF for none.
    pub toon: u8,
    pub edge: bool,
    pub index_count: u32,
    /// `texture`, `sphere`, or `texture*sphere`.
    pub files: &'static str,
}

pub(crate) struct Bone {
    pub name: &'static str,
    pub english: &'static str,
    pub parent: u16,
    pub tail: u16,
    pub kind: u8,
    /// The field after the kind, whose meaning depends on the kind.
    pub other: u16,
    pub position: [f32; 3],
}

pub(crate) struct Ik {
    pub bone: u16,
    pub target: u16,
    pub iterations: u16,
    pub weight: f32,
    pub links: Vec<u16>,
}

/// The first morph of a file is its base, of panel 0: its offsets name
/// vertices, and those of the others name places in the base's list.
pub(crate) struct Morph {
    pub name: &'static str,
    pub english: &'static str,
    pub panel: u8,
    pub offsets: Vec<(u32, [f32; 3])>,
}

pub(crate) struct Body {
    pub name: &'static str,
    pub bone: u16,
    pub group: u8,
    pub mask: u16,
    pub shape: u8,
    pub size: [f32; 3],
    /// From the body's bone.
    pub offset: [f32; 3],
    pub rotation: [f32; 3],
    /// Mass, linear damping, angular damping, restitution, friction.
    pub dynamics: [f32; 5],
    pub mode: u8,
}

pub(crate) struct Joint {
    pub name: &'static str,
    pub a: u32,
    pub b: u32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    /// Linear lower and upper, then angular lower and upper.
    pub limits: [[f32; 3]; 4],
    /// Linear, then angular.
    pub springs: [[f32; 3]; 2],
}

/// The last part a file has: the parts after the display lists came with
/// later versions of the format, in this order.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub(crate) enum End {
    DisplayLists,
    English,
    Toons,
    Physics,
}

pub(crate) struct Pmd {
    pub name: &'static str,
    pub comment: &'static str,
    /// The model's English name and comment; without them the file says
    /// that it has no English names.
    pub english: Option<(&'static str, &'static str)>,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
    pub materials: Vec<Material>,
    pub bones: Vec<Bone>,
    pub iks: Vec<Ik>,
    pub morphs: Vec<Morph>,
    pub toons: [&'static str; 10],
    pub bodies: Vec<Body>,
    pub joints: Vec<Joint>,
    pub end: End,
}

/// A written file, and where its parts are.
pub(crate) struct Written {
    pub bytes: Vec<u8>,
    /// Each count of records in the file: where it is, and its bytes.
    pub counts: Vec<(usize, usize)>,
    pub morphs_end: usize,
    pub display_lists_end: usize,
    pub english_end: usize,
    pub toons_end: usize,
}

/// `text` in Shift_JIS in a field of `length` bytes. As MikuMikuDance's
/// tools do, what follows the zero that ends the text is filled with 0xFD.
fn field(text: &str, length: usize) -> Vec<u8> {
    let mut bytes = shift_jis(text);
    assert!(bytes.len() <= length, "`{text}` is over {length} bytes");
    if bytes.len() < length {
        bytes.push(0);
        bytes.resize(length, 0xFD);
    }
    bytes
}

fn floats(bytes: &mut Vec<u8>, values: &[f32]) {
    for value in values {
        bytes.extend(value.to_le_bytes());
    }
}

impl Pmd {
    pub(crate) fn write(&self) -> Written {
        let mut counts = Vec::new();
        let mut count = |bytes: &mut Vec<u8>, value: usize, width: usize| {
            counts.push((bytes.len(), width));
            bytes.extend(&(value as u32).to_le_bytes()[..width]);
        };

        let mut bytes = b"Pmd".to_vec();
        floats(&mut bytes, &[1.0]);
        bytes.extend(field(self.name, 20));
        bytes.extend(field(self.comment, 256));

        count(&mut bytes, self.vertices.len(), 4);
        for vertex in &self.vertices {
            floats(&mut bytes, &vertex.position);
            floats(&mut bytes, &vertex.normal);
            floats(&mut bytes, &vertex.uv);
            for bone in vertex.bones {
                bytes.extend(bone.to_le_bytes());
            }
            bytes.extend([vertex.weight, u8::from(vertex.edge_off)]);
        }

        count(&mut bytes, self.indices.len(), 4);
        for index in &self.indices {
            bytes.extend(index.to_le_bytes());
        }

        count(&mut bytes, self.materials.len(), 4);
        for material in &self.materials {
            floats(&mut bytes, &material.diffuse);
            floats(&mut bytes, &[material.alpha, material.specular_power]);
            floats(&mut bytes, &material.specular);
            floats(&mut bytes, &material.ambient);
            bytes.extend([material.toon, u8::from(material.edge)]);
            bytes.extend(material.index_count.to_le_bytes());
            bytes.extend(field(material.files, 20));
        }

        count(&mut bytes, self.bones.len(), 2);
        for bone in &self.bones {
            bytes.extend(field(bone.name, 20));
            bytes.extend(bone.parent.to_le_bytes());
            bytes.extend(bone.tail.to_le_bytes());
            bytes.push(bone.kind);
            bytes.extend(bone.other.to_le_bytes());
            floats(&mut bytes, &bone.position);
        }

        count(&mut bytes, self.iks.len(), 2);
        for ik in &self.iks {
            bytes.extend(ik.bone.to_le_bytes());
            bytes.extend(ik.target.to_le_bytes());
            count(&mut bytes, ik.links.len(), 1);
            bytes.extend(ik.iterations.to_le_bytes());
            floats(&mut bytes, &[ik.weight]);
            for link in &ik.links {
                bytes.extend(link.to_le_bytes());
            }
        }

        count(&mut bytes, self.morphs.len(), 2);
        for morph in &self.morphs {
            bytes.extend(field(morph.name, 20));
            count(&mut bytes, morph.offsets.len(), 4);
            bytes.push(morph.panel);
            for (vertex, offset) in &morph.offsets {
                bytes.extend(vertex.to_le_bytes());
                floats(&mut bytes, offset);
            }
        }
        let morphs_end = bytes.len();

        // The editor's lists: every morph but the base, one group of
        // bones, and every bone in it.
        let group = field("Bones", 50);
        let listed = self.morphs.len().saturating_sub(1);
        count(&mut bytes, listed, 1);
        for morph in 1..=listed {
            bytes.extend((morph as u16).to_le_bytes());
        }
        count(&mut bytes, 1, 1);
        bytes.extend(&group);
        count(&mut bytes, self.bones.len(), 4);
        for bone in 0..self.bones.len() {
            bytes.extend((bone as u16).to_le_bytes());
            bytes.push(1);
        }
        let display_lists_end = bytes.len();

        if self.end >= End::English {
            bytes.push(u8::from(self.english.is_some()));
            if let Some((name, comment)) = self.english {
                bytes.extend(field(name, 20));
                bytes.extend(field(comment, 256));
                for bone in &self.bones {
                    bytes.extend(field(bone.english, 20));
                }
                for morph in self.morphs.iter().skip(1) {
                    bytes.extend(field(morph.english, 20));
                }
                bytes.extend(&group);
            }
        }
        let english_end = bytes.len();

        if self.end >= End::Toons {
            for toon in self.toons {
                bytes.extend(field(toon, 100));
            }
        }
        let toons_end = bytes.len();

        if self.end >= End::Physics {
            count(&mut bytes, self.bodies.len(), 4);
            for body in &self.bodies {
                bytes.extend(field(body.name, 20));
                bytes.extend(body.bone.to_le_bytes());
                bytes.push(body.group);
                bytes.extend(body.mask.to_le_bytes());
                bytes.push(body.shape);
                floats(&mut bytes, &body.size);
                floats(&mut bytes, &body.offset);
                floats(&mut bytes, &body.rotation);
                floats(&mut bytes, &body.dynamics);
                bytes.push(body.mode);
            }
            count(&mut bytes, self.joints.len(), 4);
            for joint in &self.joints {
                bytes.extend(field(joint.name, 20));
                bytes.extend(joint.a.to_le_bytes());
                bytes.extend(joint.b.to_le_bytes());
                floats(&mut bytes, &joint.position);
                floats(&mut bytes, &joint.rotation);
                for values in joint.limits.iter().chain(&joint.springs) {
                    floats(&mut bytes, values);
                }
            }
        }

        Written {
            bytes,
            counts,
            morphs_end,
            display_lists_end,
            english_end,
            toons_end,
        }
    }
}

/// A model of four vertices in three triangles, one to a material, with a
/// leg under IK, two bones that turn with another, two morphs, and a
/// rigid body of each mode with a joint between the first two.
pub(crate) fn sample() -> Pmd {
    let vertex = |position, uv, bones, weight, edge_off| Vertex {
        position,
        normal: [0.0, 0.0, 1.0],
        uv,
        bones,
        weight,
        edge_off,
    };
    let material = |alpha, toon, edge, files| Material {
        diffuse: [1.0, 0.5, 0.25],
        alpha,
        specular_power: 5.0,
        specular: [0.5, 0.5, 0.5],
        ambient: [0.25, 0.25, 0.25],
        toon,
        edge,
        index_count: 3,
        files,
    };
    let bone = |name, english, parent, tail, kind, other, position| Bone {
        name,
        english,
        parent,
        tail,
        kind,
        other,
        position,
    };
    let body = |name, bone, group, mask, shape, offset, mode| Body {
        name,
        bone,
        group,
        mask,
        shape,
        size: [0.5, 1.0, 0.25],
        offset,
        rotation: [0.0, 0.5, 0.0],
        dynamics: [2.0, 0.5, 0.75, 0.25, 0.125],
        mode,
    };
    Pmd {
        name: "テスト",
        comment: "テスト用のモデル",
        english: Some(("Sample", "A model for tests")),
        vertices: vec![
            vertex([0.0, 0.0, 0.0], [0.0, 0.0], [1, 2], 100, false),
            vertex([1.0, 0.0, 0.0], [1.0, 0.0], [1, 2], 50, true),
            vertex([1.0, 2.0, 0.0], [1.0, 1.0], [2, 3], 0, false),
            vertex([0.0, 2.0, 0.5], [0.0, 1.0], [0, 6], 70, false),
        ],
        indices: vec![0, 1, 2, 0, 2, 3, 1, 3, 2],
        materials: vec![
            material(1.0, 0, true, "body.bmp*shine.sph"),
            material(0.5, 2, false, "glow.spa"),
            material(0.98, 0xFF, false, "body.bmp"),
        ],
        bones: vec![
            bone("センター", "center", NONE, 1, 1, 0, [0.0, 8.0, 0.0]),
            bone("左足", "leg_L", 0, 2, 0, 0, [1.0, 6.0, 0.0]),
            bone("左ひざ", "knee_L", 1, 3, 4, 4, [1.0, 3.0, 0.25]),
            bone("左足首", "ankle_L", 2, NONE, 4, 4, [1.0, 0.5, 0.0]),
            bone("左足ＩＫ", "leg IK_L", NONE, 5, 2, 0, [1.0, 0.5, 0.0]),
            bone("左足ＩＫ先", "leg IK tip_L", 4, NONE, 7, 0, [1.0, 0.5, 1.0]),
            bone("左腕", "arm_L", 0, 7, 0, 0, [2.0, 12.0, 0.0]),
            bone("左腕捩", "arm twist_L", 6, NONE, 8, 0, [3.0, 12.0, 0.0]),
            // Turns by a quarter of what bone 7 turns.
            bone("左腕捩1", "arm twist1_L", 6, 7, 9, 25, [2.5, 12.0, 0.0]),
            // Turns as bone 10 turns.
            bone("左目", "eye_L", 0, NONE, 5, 10, [0.5, 15.0, 0.0]),
            bone("両目", "eyes", 0, NONE, 0, 0, [0.0, 16.0, 0.0]),
        ],
        iks: vec![Ik {
            bone: 4,
            target: 3,
            iterations: 40,
            weight: 0.25,
            links: vec![2, 1],
        }],
        morphs: vec![
            Morph {
                name: "base",
                english: "",
                panel: 0,
                offsets: vec![
                    (1, [1.0, 0.0, 0.0]),
                    (3, [0.0, 2.0, 0.5]),
                    (2, [1.0, 2.0, 0.0]),
                ],
            },
            Morph {
                name: "あ",
                english: "a",
                panel: 3,
                offsets: vec![(0, [0.0, 0.5, 0.0]), (2, [0.25, 0.0, 0.0])],
            },
            Morph {
                name: "まばたき",
                english: "blink",
                panel: 2,
                offsets: vec![(1, [0.0, -0.5, 0.0])],
            },
        ],
        toons: [
            "toon01.bmp",
            "toon02.bmp",
            "skin.bmp",
            "toon04.bmp",
            "toon05.bmp",
            "toon06.bmp",
            "toon07.bmp",
            "toon08.bmp",
            "toon09.bmp",
            "toon10.bmp",
        ],
        bodies: vec![
            body("腰", 0, 1, 0xFFFD, 0, [0.0, 0.5, 0.0], 0),
            body("ひざ", 2, 3, 0x00FF, 1, [0.25, -1.0, 0.5], 1),
            body("飾り", NONE, 15, 0x7FFF, 2, [1.0, 1.0, 1.0], 2),
        ],
        joints: vec![Joint {
            name: "腰とひざ",
            a: 0,
            b: 1,
            position: [1.0, 2.0, 3.0],
            rotation: [0.0, 0.25, 0.0],
            limits: [
                [-1.0, -2.0, -3.0],
                [1.0, 2.0, 3.0],
                [-0.5, -0.25, -0.125],
                [0.5, 0.25, 0.125],
            ],
            springs: [[10.0, 20.0, 30.0], [40.0, 50.0, 60.0]],
        }],
        end: End::Physics,
    }
}
