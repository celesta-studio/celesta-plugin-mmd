//! The PMD model format, MikuMikuDance's first, read into the PMX model
//! (`pmx::Model`) so that everything after reading knows one format. What
//! PMD leaves to the program is made explicit here as PMX would say it:
//! knees bend one way only, a material that is not opaque is drawn on
//! both faces, and names are Shift_JIS.

use crate::pmx::{
    BodyMode, BodyShape, Bone, Ik, IkLink, Joint, Material, Model, Morph, MorphOffsets, PmxError,
    RigidBody, Skinning, SphereMode, Tail, Toon, Vertex,
};

type Result<T> = std::result::Result<T, PmxError>;

fn bad<T>(what: impl Into<String>) -> Result<T> {
    Err(PmxError(what.into()))
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        if self.0.len() < count {
            return bad("the file ends before its data does");
        }
        let (taken, rest) = self.0.split_at(count);
        self.0 = rest;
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

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(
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

    /// A Shift_JIS name in a field of `length` bytes, up to its first zero.
    fn text(&mut self, length: usize) -> Result<String> {
        let bytes = self.take(length)?;
        let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(length);
        Ok(encoding_rs::SHIFT_JIS.decode(&bytes[..end]).0.into_owned())
    }

    /// A count of records of `size` bytes that the rest of the file holds.
    fn count(&mut self, count: usize, size: usize, what: &str) -> Result<usize> {
        if count
            .checked_mul(size)
            .is_none_or(|bytes| bytes > self.0.len())
        {
            return bad(format!(
                "{count} {what} in a file with {} bytes left",
                self.0.len()
            ));
        }
        Ok(count)
    }
}

/// A bone index, where 0xFFFF is none.
fn bone(index: u16) -> i32 {
    if index == u16::MAX {
        -1
    } else {
        i32::from(index)
    }
}

/// The names of MikuMikuDance's shared toons, which a PMD without a toon
/// list uses.
fn default_toons() -> Vec<String> {
    (1..=10).map(|toon| format!("toon{toon:02}.bmp")).collect()
}

/// Which shared toon `name` is, from 0, when it is one's file name.
fn shared_toon(name: &str) -> Option<u8> {
    let name = name.to_ascii_lowercase();
    let number: u8 = name
        .strip_prefix("toon")?
        .strip_suffix(".bmp")?
        .parse()
        .ok()?;
    (1..=10).contains(&number).then(|| number - 1)
}

/// Reads a PMD file. `exists` says whether a texture file is beside the
/// model: a toon named like a shared one is the model's own when it is.
pub fn read(bytes: &[u8], exists: &dyn Fn(&str) -> bool) -> Result<Model> {
    let mut reader = Reader(bytes);
    if reader.take(3)? != b"Pmd" {
        return bad("not a PMD file: it does not start with `Pmd`");
    }
    let version = reader.f32()?;
    let mut model = Model {
        version,
        name: reader.text(20)?,
        comment: reader.text(256)?,
        ..Model::default()
    };

    let count = reader.u32()? as usize;
    let vertices = reader.count(count, 38, "vertices")?;
    for _ in 0..vertices {
        let position = reader.floats()?;
        let normal = reader.floats()?;
        let uv = reader.floats()?;
        let bones = [i32::from(reader.u16()?), i32::from(reader.u16()?)];
        let weight = f32::from(reader.u8()?.min(100)) / 100.0;
        // 1 turns the edge off at this vertex.
        let edge_off = reader.u8()? != 0;
        model.vertices.push(Vertex {
            position,
            normal,
            uv,
            skinning: Skinning::Bdef2 { bones, weight },
            edge_scale: if edge_off { 0.0 } else { 1.0 },
            ..Vertex::default()
        });
    }

    let count = reader.u32()? as usize;
    let indices = reader.count(count, 2, "triangle indices")?;
    if indices % 3 != 0 {
        return bad(format!("{indices} triangle indices, not threes"));
    }
    for _ in 0..indices {
        let vertex = u32::from(reader.u16()?);
        if vertex as usize >= vertices {
            return bad(format!("a triangle names vertex {vertex}, of {vertices}"));
        }
        model.indices.push(vertex);
    }

    // Materials name their toon by number and their textures by file
    // name; both are settled once the toon list, later in the file, is
    // read.
    struct Raw {
        material: Material,
        toon: u8,
        files: String,
    }
    let count = reader.u32()? as usize;
    let materials = reader.count(count, 70, "materials")?;
    let mut raw = Vec::with_capacity(materials);
    let mut drawn = 0_u64;
    for index in 0..materials {
        let [r, g, b, alpha] = reader.floats()?;
        let specular_power = reader.f32()?;
        let specular = reader.floats()?;
        let ambient = reader.floats()?;
        let toon = reader.u8()?;
        let edge = reader.u8()? != 0;
        let index_count = reader.u32()?;
        if index_count % 3 != 0 {
            return bad(format!("material {index} draws {index_count} indices"));
        }
        drawn += u64::from(index_count);
        let files = reader.text(20)?;
        raw.push(Raw {
            material: Material {
                name: format!("material {index}"),
                diffuse: [r, g, b, alpha],
                specular,
                specular_power,
                ambient,
                // MikuMikuDance draws what is not opaque on both faces.
                no_cull: alpha < 1.0,
                ground_shadow: edge,
                // 0.98 is PMD's way to say "no self-shadow".
                cast_shadow: alpha != 0.98,
                receive_shadow: alpha != 0.98,
                edge,
                edge_color: [0.0, 0.0, 0.0, 1.0],
                edge_size: 1.0,
                texture: -1,
                sphere_texture: -1,
                index_count,
                ..Material::default()
            },
            toon,
            files,
        });
    }
    if drawn > indices as u64 {
        return bad(format!("the materials draw {drawn} indices, of {indices}"));
    }

    let count = usize::from(reader.u16()?);
    let bones = reader.count(count, 39, "bones")?;
    // The bone each rotation-linked bone follows, and by how much, which
    // PMD keeps in fields it uses for other things in other kinds of bone.
    for _ in 0..bones {
        let name = reader.text(20)?;
        let parent = bone(reader.u16()?);
        let tail = reader.u16()?;
        let kind = reader.u8()?;
        let other = reader.u16()?;
        let position = reader.floats()?;
        let mut flags = Bone::ROTATABLE | Bone::VISIBLE;
        // 1 turns and moves; 2 is an IK bone, which moves too.
        if kind == 1 || kind == 2 {
            flags |= Bone::MOVABLE;
        }
        if kind == 7 {
            flags &= !Bone::VISIBLE;
        }
        let mut made = Bone {
            name,
            position,
            parent,
            flags: flags | 0x0001,
            tail: Tail::Bone(bone(tail)),
            ..Bone::default()
        };
        match kind {
            // Under the rotation of another bone, wholly.
            5 => {
                made.flags |= Bone::APPEND_ROTATE;
                made.append = Some((bone(other), 1.0));
            }
            // Linked to its parent's rotation by a share: the tail field
            // holds the share in hundredths.
            9 => {
                made.flags |= Bone::APPEND_ROTATE;
                made.append = Some((bone(other), f32::from(tail) * 0.01));
                made.tail = Tail::Bone(-1);
            }
            _ => {}
        }
        model.bones.push(made);
    }

    let count = usize::from(reader.u16()?);
    let iks = reader.count(count, 11, "IK chains")?;
    for _ in 0..iks {
        let ik_bone = usize::from(reader.u16()?);
        let target = i32::from(reader.u16()?);
        let length = usize::from(reader.u8()?);
        let iterations = i32::from(reader.u16()?);
        let weight = reader.f32()?;
        let length = reader.count(length, 2, "IK links")?;
        let mut links = Vec::with_capacity(length);
        for _ in 0..length {
            let link = reader.u16()?;
            // A knee bends about X only, backwards: PMD says so by the
            // bone's name alone.
            let knee = model
                .bones
                .get(usize::from(link))
                .is_some_and(|bone| bone.name.contains("ひざ"));
            links.push(IkLink {
                bone: i32::from(link),
                limits: knee.then_some((
                    [-std::f32::consts::PI, 0.0, 0.0],
                    [-0.5_f32.to_radians(), 0.0, 0.0],
                )),
            });
        }
        let Some(made) = model.bones.get_mut(ik_bone) else {
            return bad(format!("an IK chain of bone {ik_bone}, of {bones}"));
        };
        made.flags |= Bone::IK;
        made.ik = Some(Ik {
            target,
            iterations,
            // PMD's "control weight" is a quarter of the angle a link
            // turns in one iteration.
            limit_angle: weight * 4.0,
            links,
        });
    }

    // Morphs: the first, `base`, lists the vertices the others move, and
    // the others name them by their place in that list.
    let count = usize::from(reader.u16()?);
    let morphs = reader.count(count, 25, "morphs")?;
    let mut base: Vec<u32> = Vec::new();
    for index in 0..morphs {
        let name = reader.text(20)?;
        let count = reader.u32()? as usize;
        let panel = reader.u8()?;
        let count = reader.count(count, 16, "morph offsets")?;
        let mut offsets = Vec::with_capacity(count);
        for _ in 0..count {
            let vertex = reader.u32()?;
            let offset: [f32; 3] = reader.floats()?;
            if panel == 0 {
                if vertex as usize >= vertices {
                    return bad(format!(
                        "the base morph names vertex {vertex}, of {vertices}"
                    ));
                }
                base.push(vertex);
            } else {
                let Some(&vertex) = base.get(vertex as usize) else {
                    return bad(format!(
                        "morph {index} names base entry {vertex}, of {}",
                        base.len()
                    ));
                };
                offsets.push((vertex, offset));
            }
        }
        if panel != 0 {
            model.morphs.push(Morph {
                name,
                panel,
                offsets: MorphOffsets::Vertex(offsets),
                ..Morph::default()
            });
        }
    }

    // What the editor lists: morphs, bone groups, and their bones.
    let count = usize::from(reader.u8()?);
    let shown = reader.count(count, 2, "listed morphs")?;
    reader.take(shown * 2)?;
    let count = usize::from(reader.u8()?);
    let groups = reader.count(count, 50, "bone groups")?;
    reader.take(groups * 50)?;
    let count = reader.u32()? as usize;
    let listed = reader.count(count, 3, "listed bones")?;
    reader.take(listed * 3)?;

    // The rest is optional, each part only in later files: English names,
    // the toon list, and physics.
    let mut toons = default_toons();
    if !reader.0.is_empty() {
        if reader.u8()? != 0 {
            model.name_en = reader.text(20)?;
            model.comment_en = reader.text(256)?;
            for bone in &mut model.bones {
                bone.name_en = reader.text(20)?;
            }
            for morph in &mut model.morphs {
                morph.name_en = reader.text(20)?;
            }
            reader.take(groups * 50)?;
        }
        if reader.0.len() >= 1000 {
            toons = (0..10).map(|_| reader.text(100)).collect::<Result<_>>()?;
        }
    }
    if reader.0.len() >= 4 {
        let count = reader.u32()? as usize;
        let bodies = reader.count(count, 83, "rigid bodies")?;
        for index in 0..bodies {
            let name = reader.text(20)?;
            let follows = bone(reader.u16()?);
            let (group, mask) = (reader.u8()?, reader.u16()?);
            let shape = match reader.u8()? {
                0 => BodyShape::Sphere,
                1 => BodyShape::Box,
                2 => BodyShape::Capsule,
                other => return bad(format!("rigid body {index} has shape {other}")),
            };
            let size = reader.floats()?;
            let offset: [f32; 3] = reader.floats()?;
            let rotation = reader.floats()?;
            let [mass, linear_damping, angular_damping, restitution, friction] = reader.floats()?;
            let mode = match reader.u8()? {
                0 => BodyMode::Static,
                1 => BodyMode::Dynamic,
                2 => BodyMode::DynamicWithBone,
                other => return bad(format!("rigid body {index} has mode {other}")),
            };
            // PMD places a body from its bone (the first bone when it
            // names none); PMX, in the model.
            let from = model
                .bones
                .get(usize::try_from(follows).unwrap_or(0))
                .map_or([0.0; 3], |bone| bone.position);
            model.rigid_bodies.push(RigidBody {
                name,
                bone: follows,
                group,
                mask,
                shape,
                size,
                position: std::array::from_fn(|axis| from[axis] + offset[axis]),
                rotation,
                mass,
                linear_damping,
                angular_damping,
                restitution,
                friction,
                mode,
                ..RigidBody::default()
            });
        }
        let count = reader.u32()? as usize;
        let joints = reader.count(count, 124, "joints")?;
        for index in 0..joints {
            let joint = Joint {
                name: reader.text(20)?,
                kind: 0,
                a: reader.u32()? as i32,
                b: reader.u32()? as i32,
                position: reader.floats()?,
                rotation: reader.floats()?,
                linear_lower: reader.floats()?,
                linear_upper: reader.floats()?,
                angular_lower: reader.floats()?,
                angular_upper: reader.floats()?,
                linear_spring: reader.floats()?,
                angular_spring: reader.floats()?,
                ..Joint::default()
            };
            for body in [joint.a, joint.b] {
                if body < 0 || body >= bodies as i32 {
                    return bad(format!("joint {index} ties rigid body {body}, of {bodies}"));
                }
            }
            model.joints.push(joint);
        }
    }

    // Each material's textures, now that the toon list is known. A
    // material's file field is `texture`, `sphere`, or `texture*sphere`.
    let texture = |name: &str, textures: &mut Vec<String>| -> i32 {
        match textures.iter().position(|known| known == name) {
            Some(index) => index as i32,
            None => {
                textures.push(name.to_owned());
                textures.len() as i32 - 1
            }
        }
    };
    for Raw {
        mut material,
        toon,
        files,
    } in raw
    {
        for file in files.split('*').filter(|file| !file.is_empty()) {
            let lower = file.to_ascii_lowercase();
            if lower.ends_with(".sph") {
                material.sphere_texture = texture(file, &mut model.textures);
                material.sphere_mode = SphereMode::Multiply;
            } else if lower.ends_with(".spa") {
                material.sphere_texture = texture(file, &mut model.textures);
                material.sphere_mode = SphereMode::Add;
            } else {
                material.texture = texture(file, &mut model.textures);
            }
        }
        material.toon = match toons.get(usize::from(toon)) {
            // 0xFF, and any number past the list, is no toon.
            None => Toon::Texture(-1),
            Some(name) => match shared_toon(name).filter(|_| !exists(name)) {
                Some(shared) => Toon::Shared(shared),
                None => Toon::Texture(texture(name, &mut model.textures)),
            },
        };
        model.materials.push(material);
    }

    // What names a bone names one the model has, or none.
    let known = |bone: i32| bone < bones as i32;
    for (index, vertex) in model.vertices.iter().enumerate() {
        if let Skinning::Bdef2 { bones: named, .. } = vertex.skinning
            && let Some(bone) = named.iter().find(|bone| !known(**bone))
        {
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
        if let Some(other) = named.into_iter().find(|bone| !known(*bone)) {
            return bad(format!("bone {index} names bone {other}, of {bones}"));
        }
    }
    if let Some(body) = model.rigid_bodies.iter().position(|body| !known(body.bone)) {
        return bad(format!("rigid body {body} follows a bone the model lacks"));
    }
    Ok(model)
}
