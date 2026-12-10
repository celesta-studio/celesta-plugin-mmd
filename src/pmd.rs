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
        // 0xFFFF is no bone, as some tools write the second of a vertex
        // wholly on its first.
        let bone = |index: u16| {
            if index == 0xFFFF {
                -1
            } else {
                i32::from(index)
            }
        };
        let bones = [bone(reader.u16()?), bone(reader.u16()?)];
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
            // Under a share of the rotation of another bone: the tail
            // field names that bone, and the other field holds the share
            // in hundredths.
            9 => {
                made.flags |= Bone::APPEND_ROTATE;
                made.append = Some((bone(tail), f32::from(other) * 0.01));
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
        if let Skinning::Bdef2 {
            bones: named,
            weight,
        } = vertex.skinning
        {
            // No bone is allowed only where it carries no weight.
            let unused = |at: usize| {
                if at == 0 {
                    weight == 0.0
                } else {
                    weight == 1.0
                }
            };
            let refused = named
                .iter()
                .enumerate()
                .find(|(at, bone)| !(known(**bone) && **bone >= 0 || **bone == -1 && unused(*at)));
            if let Some((_, bone)) = refused {
                return bad(format!("vertex {index} follows bone {bone}, of {bones}"));
            }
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

#[cfg(test)]
pub(crate) mod fixtures;

#[cfg(test)]
mod tests {
    use super::fixtures::{End, NONE, Pmd, sample};
    use super::*;

    /// The model `pmd` reads as, with no texture file beside it.
    fn model(pmd: &Pmd) -> Model {
        read(&pmd.write().bytes, &|_| false).unwrap()
    }

    /// Why `pmd` is refused.
    fn refusal(pmd: &Pmd) -> String {
        read(&pmd.write().bytes, &|_| false).unwrap_err().0
    }

    #[test]
    fn the_names_of_a_model_are_read_from_shift_jis() {
        let model = model(&sample());
        assert_eq!(model.version, 1.0);
        assert_eq!(model.name, "テスト");
        assert_eq!(model.comment, "テスト用のモデル");
        assert_eq!(model.name_en, "Sample");
        assert_eq!(model.comment_en, "A model for tests");
    }

    #[test]
    fn a_vertex_follows_two_bones_by_a_weight_of_a_hundred() {
        let model = model(&sample());
        assert_eq!(model.vertices.len(), 4);
        assert_eq!(
            model.vertices[1],
            Vertex {
                position: [1.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [1.0, 0.0],
                skinning: Skinning::Bdef2 {
                    bones: [1, 2],
                    weight: 0.5,
                },
                edge_scale: 0.0,
                ..Vertex::default()
            }
        );
        let skinning: Vec<_> = model.vertices.iter().map(|v| v.skinning).collect();
        let bdef2 = |bones, weight| Skinning::Bdef2 { bones, weight };
        assert_eq!(
            skinning,
            [
                bdef2([1, 2], 1.0),
                bdef2([1, 2], 0.5),
                bdef2([2, 3], 0.0),
                bdef2([0, 6], 0.7),
            ]
        );
        assert_eq!(model.vertices[3].position, [0.0, 2.0, 0.5]);
        assert_eq!(model.vertices[3].uv, [0.0, 1.0]);
        // Only the second vertex turns its edge off.
        let edges: Vec<_> = model.vertices.iter().map(|v| v.edge_scale).collect();
        assert_eq!(edges, [1.0, 0.0, 1.0, 1.0]);
        assert_eq!(model.indices, [0, 1, 2, 0, 2, 3, 1, 3, 2]);
    }

    #[test]
    fn a_vertex_bone_of_ffff_is_no_bone() {
        // A vertex wholly on its first bone, its second written as 0xFFFF.
        let mut pmd = sample();
        pmd.vertices[0].bones = [1, 0xFFFF];
        pmd.vertices[0].weight = 100;
        let model = model(&pmd);
        assert_eq!(
            model.vertices[0].skinning,
            Skinning::Bdef2 {
                bones: [1, -1],
                weight: 1.0
            }
        );
        // 0xFFFF as the bone a vertex follows is still refused.
        pmd.vertices[0].bones = [0xFFFF, 1];
        pmd.vertices[0].weight = 100;
        assert!(refusal(&pmd).contains("vertex 0"), "{}", refusal(&pmd));
    }

    #[test]
    fn a_weight_over_a_hundred_is_the_whole_of_the_first_bone() {
        let mut pmd = sample();
        pmd.vertices[0].weight = 200;
        assert_eq!(
            model(&pmd).vertices[0].skinning,
            Skinning::Bdef2 {
                bones: [1, 2],
                weight: 1.0,
            }
        );
    }

    #[test]
    fn a_material_keeps_its_colours_and_how_many_indices_it_draws() {
        let model = model(&sample());
        assert_eq!(model.materials.len(), 3);
        assert_eq!(
            model.materials[0],
            Material {
                name: "material 0".to_owned(),
                diffuse: [1.0, 0.5, 0.25, 1.0],
                specular: [0.5, 0.5, 0.5],
                specular_power: 5.0,
                ambient: [0.25, 0.25, 0.25],
                no_cull: false,
                ground_shadow: true,
                cast_shadow: true,
                receive_shadow: true,
                edge: true,
                edge_color: [0.0, 0.0, 0.0, 1.0],
                edge_size: 1.0,
                texture: 0,
                sphere_texture: 1,
                sphere_mode: SphereMode::Multiply,
                toon: Toon::Shared(0),
                index_count: 3,
                ..Material::default()
            }
        );
        assert!(model.materials.iter().all(|m| m.index_count == 3));
    }

    #[test]
    fn a_material_that_is_not_opaque_is_drawn_on_both_faces() {
        let model = model(&sample());
        let materials = &model.materials;
        assert_eq!(materials[1].diffuse[3], 0.5);
        let no_cull: Vec<_> = materials.iter().map(|m| m.no_cull).collect();
        assert_eq!(no_cull, [false, true, true]);
        // An alpha of 0.98 also means no self-shadow.
        let shadows: Vec<_> = materials
            .iter()
            .map(|m| (m.cast_shadow, m.receive_shadow))
            .collect();
        assert_eq!(shadows, [(true, true), (true, true), (false, false)]);
        // The edge flag is also the ground shadow's.
        let edges: Vec<_> = materials
            .iter()
            .map(|m| (m.edge, m.ground_shadow))
            .collect();
        assert_eq!(edges, [(true, true), (false, false), (false, false)]);
    }

    #[test]
    fn a_materials_file_field_is_split_into_texture_and_sphere() {
        let model = model(&sample());
        assert_eq!(
            model.textures,
            ["body.bmp", "shine.sph", "glow.spa", "skin.bmp"]
        );
        let files: Vec<_> = model
            .materials
            .iter()
            .map(|m| (m.texture, m.sphere_texture, m.sphere_mode))
            .collect();
        assert_eq!(
            files,
            [
                (0, 1, SphereMode::Multiply),
                (-1, 2, SphereMode::Add),
                // The same file as the first material's, and no sphere.
                (0, -1, SphereMode::None),
            ]
        );
    }

    #[test]
    fn a_toon_is_a_shared_one_a_file_of_the_toon_list_or_none() {
        let model = model(&sample());
        let toons: Vec<_> = model.materials.iter().map(|m| m.toon).collect();
        assert_eq!(
            toons,
            [
                // `toon01.bmp`, the first of the list.
                Toon::Shared(0),
                // `skin.bmp`, the third of the list.
                Toon::Texture(3),
                // 0xFF.
                Toon::Texture(-1),
            ]
        );
    }

    #[test]
    fn a_toon_named_like_a_shared_one_is_the_models_own_when_its_file_is_there() {
        let bytes = sample().write().bytes;
        let model = read(&bytes, &|name| name == "toon01.bmp").unwrap();
        assert_eq!(model.materials[0].toon, Toon::Texture(2));
        assert_eq!(model.textures[2], "toon01.bmp");
    }

    #[test]
    fn a_file_without_a_toon_list_uses_the_shared_toons() {
        let mut pmd = sample();
        pmd.end = End::English;
        let model = model(&pmd);
        let toons: Vec<_> = model.materials.iter().map(|m| m.toon).collect();
        assert_eq!(toons, [Toon::Shared(0), Toon::Shared(2), Toon::Texture(-1)]);
        assert_eq!(model.textures, ["body.bmp", "shine.sph", "glow.spa"]);
    }

    #[test]
    fn bones_keep_their_names_parents_tails_and_positions() {
        let model = model(&sample());
        let bones = &model.bones;
        assert_eq!(bones.len(), 11);
        assert_eq!(bones[2].name, "左ひざ");
        assert_eq!(bones[2].name_en, "knee_L");
        assert_eq!(bones[5].name, "左足ＩＫ先");
        assert_eq!(bones[10].name_en, "eyes");
        assert_eq!(bones[2].position, [1.0, 3.0, 0.25]);
        let parents: Vec<_> = bones.iter().map(|bone| bone.parent).collect();
        assert_eq!(parents, [-1, 0, 1, 2, -1, 4, 0, 6, 6, 0, 0]);
        let tails: Vec<_> = bones
            .iter()
            .map(|bone| match bone.tail {
                Tail::Bone(tail) => tail,
                Tail::Offset(_) => panic!("a PMD bone's tail is a bone"),
            })
            .collect();
        assert_eq!(tails, [1, 2, 3, -1, 5, -1, 7, -1, -1, -1, -1]);
    }

    #[test]
    fn the_kind_of_a_bone_says_whether_it_moves_and_is_shown() {
        let model = model(&sample());
        let with = |flag: u16| -> Vec<usize> {
            (0..model.bones.len())
                .filter(|bone| model.bones[*bone].flags & flag != 0)
                .collect()
        };
        assert_eq!(with(Bone::ROTATABLE).len(), 11);
        // The centre, which turns and moves, and the IK bone.
        assert_eq!(with(Bone::MOVABLE), [0, 4]);
        // All but the hidden tip of the IK bone.
        assert_eq!(with(Bone::VISIBLE), [0, 1, 2, 3, 4, 6, 7, 8, 9, 10]);
        assert_eq!(with(Bone::IK), [4]);
        assert_eq!(with(Bone::APPEND_ROTATE), [8, 9]);
    }

    #[test]
    fn a_bone_under_anothers_rotation_appends_it() {
        let model = model(&sample());
        // Kind 5 names the bone in the field after its kind, and takes
        // all of its rotation.
        assert_eq!(model.bones[9].append, Some((10, 1.0)));
        // Kind 9 names the bone in its tail field, and its share, in
        // hundredths, in the field after its kind.
        let (bone, share) = model.bones[8].append.unwrap();
        assert_eq!(bone, 7);
        assert!((share - 0.25).abs() < 1e-6, "{share}");
        assert_eq!(model.bones[8].tail, Tail::Bone(-1));
        let appending = model.bones.iter().filter(|bone| bone.append.is_some());
        assert_eq!(appending.count(), 2);
    }

    #[test]
    fn an_ik_chain_is_kept_on_its_bone_with_a_knee_that_bends_one_way() {
        let model = model(&sample());
        assert_eq!(
            model.bones[4].ik,
            Some(Ik {
                target: 3,
                iterations: 40,
                // Four times the file's 0.25.
                limit_angle: 1.0,
                links: vec![
                    IkLink {
                        bone: 2,
                        limits: Some((
                            [-std::f32::consts::PI, 0.0, 0.0],
                            [-0.5_f32.to_radians(), 0.0, 0.0],
                        )),
                    },
                    IkLink {
                        bone: 1,
                        limits: None,
                    },
                ],
            })
        );
        let chains = model.bones.iter().filter(|bone| bone.ik.is_some());
        assert_eq!(chains.count(), 1);
    }

    #[test]
    fn a_morph_names_real_vertices_through_the_base() {
        let model = model(&sample());
        // The base itself is not a morph of the model.
        assert_eq!(model.morphs.len(), 2);
        assert_eq!(
            model.morphs[0],
            Morph {
                name: "あ".to_owned(),
                name_en: "a".to_owned(),
                panel: 3,
                // The base lists vertices 1, 3 and 2: its entries 0 and 2
                // are vertices 1 and 2.
                offsets: MorphOffsets::Vertex(vec![(1, [0.0, 0.5, 0.0]), (2, [0.25, 0.0, 0.0])]),
            }
        );
        assert_eq!(
            model.morphs[1],
            Morph {
                name: "まばたき".to_owned(),
                name_en: "blink".to_owned(),
                panel: 2,
                offsets: MorphOffsets::Vertex(vec![(3, [0.0, -0.5, 0.0])]),
            }
        );
    }

    #[test]
    fn a_rigid_body_is_placed_in_the_model_from_its_bone() {
        let model = model(&sample());
        assert_eq!(model.rigid_bodies.len(), 3);
        assert_eq!(
            model.rigid_bodies[1],
            RigidBody {
                name: "ひざ".to_owned(),
                bone: 2,
                group: 3,
                mask: 0x00FF,
                shape: BodyShape::Box,
                size: [0.5, 1.0, 0.25],
                // The knee is at (1, 3, 0.25), and the body at
                // (0.25, −1, 0.5) from it.
                position: [1.25, 2.0, 0.75],
                rotation: [0.0, 0.5, 0.0],
                mass: 2.0,
                linear_damping: 0.5,
                angular_damping: 0.75,
                restitution: 0.25,
                friction: 0.125,
                mode: BodyMode::Dynamic,
                ..RigidBody::default()
            }
        );
        let placed: Vec<_> = model
            .rigid_bodies
            .iter()
            .map(|body| (body.bone, body.position))
            .collect();
        assert_eq!(
            placed,
            [
                (0, [0.0, 8.5, 0.0]),
                (2, [1.25, 2.0, 0.75]),
                // A body of no bone is placed from the first bone.
                (-1, [1.0, 9.0, 1.0]),
            ]
        );
        let kinds: Vec<_> = model
            .rigid_bodies
            .iter()
            .map(|body| (body.shape, body.mode, body.group, body.mask))
            .collect();
        assert_eq!(
            kinds,
            [
                (BodyShape::Sphere, BodyMode::Static, 1, 0xFFFD),
                (BodyShape::Box, BodyMode::Dynamic, 3, 0x00FF),
                (BodyShape::Capsule, BodyMode::DynamicWithBone, 15, 0x7FFF),
            ]
        );
    }

    #[test]
    fn a_joint_stays_where_the_file_puts_it() {
        let model = model(&sample());
        assert_eq!(
            model.joints,
            [Joint {
                name: "腰とひざ".to_owned(),
                kind: 0,
                a: 0,
                b: 1,
                position: [1.0, 2.0, 3.0],
                rotation: [0.0, 0.25, 0.0],
                linear_lower: [-1.0, -2.0, -3.0],
                linear_upper: [1.0, 2.0, 3.0],
                angular_lower: [-0.5, -0.25, -0.125],
                angular_upper: [0.5, 0.25, 0.125],
                linear_spring: [10.0, 20.0, 30.0],
                angular_spring: [40.0, 50.0, 60.0],
                ..Joint::default()
            }]
        );
    }

    #[test]
    fn a_file_that_ends_after_its_display_lists_is_read() {
        let whole = model(&sample());
        let mut pmd = sample();
        pmd.end = End::DisplayLists;
        let model = model(&pmd);
        assert_eq!(model.vertices, whole.vertices);
        assert_eq!(model.indices, whole.indices);
        assert_eq!(model.morphs.len(), 2);
        assert_eq!(model.bones[4].ik, whole.bones[4].ik);
        assert_eq!(model.name_en, "");
        assert_eq!(model.bones[2].name_en, "");
        assert_eq!(model.morphs[0].name_en, "");
        assert_eq!(model.materials[1].toon, Toon::Shared(2));
        assert!(model.rigid_bodies.is_empty());
        assert!(model.joints.is_empty());
    }

    #[test]
    fn a_file_that_ends_after_its_toon_list_has_no_physics() {
        let whole = model(&sample());
        let mut pmd = sample();
        pmd.end = End::Toons;
        let model = model(&pmd);
        assert_eq!(model.materials, whole.materials);
        assert_eq!(model.bones, whole.bones);
        assert_eq!(model.morphs, whole.morphs);
        assert!(model.rigid_bodies.is_empty());
        assert!(model.joints.is_empty());
    }

    #[test]
    fn a_file_that_says_it_has_no_english_names_is_read_without_them() {
        let whole = model(&sample());
        let mut pmd = sample();
        pmd.english = None;
        let model = model(&pmd);
        assert_eq!(model.name_en, "");
        assert!(model.bones.iter().all(|bone| bone.name_en.is_empty()));
        assert!(model.morphs.iter().all(|morph| morph.name_en.is_empty()));
        // What follows is read all the same.
        assert_eq!(model.materials, whole.materials);
        assert_eq!(model.rigid_bodies, whole.rigid_bodies);
        assert_eq!(model.joints, whole.joints);

        // And so is a file that ends on saying so.
        pmd.end = End::English;
        assert_eq!(self::model(&pmd).bones.len(), 11);
    }

    #[test]
    fn a_file_cut_short_is_refused_unless_it_ends_where_an_older_file_does() {
        let written = sample().write();
        let bytes = &written.bytes;
        // The display lists are the last part every file has, so a file
        // cut after its morphs is not a model.
        assert!(read(&bytes[..written.morphs_end], &|_| false).is_err());
        // A file may end after its display lists, its English names, or
        // its toon list, and up to three bytes that are not a count of
        // rigid bodies may follow the last two.
        let mut whole = vec![written.display_lists_end, bytes.len()];
        for end in [written.english_end, written.toons_end] {
            whole.extend(end..end + 4);
        }
        assert!(written.morphs_end < written.display_lists_end);
        assert!(written.display_lists_end < written.english_end);
        assert!(written.english_end + 1000 == written.toons_end);
        assert!(written.toons_end + 4 < bytes.len());
        for length in 0..=bytes.len() {
            assert_eq!(
                read(&bytes[..length], &|_| false).is_ok(),
                whole.contains(&length),
                "a file of the first {length} bytes of {}",
                bytes.len()
            );
        }
    }

    #[test]
    fn a_count_with_no_records_after_it_is_refused() {
        let written = sample().write();
        // Vertices, indices, materials, bones, IK chains and their links,
        // morphs and their offsets, the three display lists, rigid
        // bodies, and joints.
        assert_eq!(written.counts.len(), 5 + 1 + 1 + 3 + 3 + 2);
        for (at, width) in &written.counts {
            let mut bytes = written.bytes[..at + width].to_vec();
            bytes[*at..].fill(0xFF);
            assert!(read(&bytes, &|_| false).is_err(), "the count at byte {at}");
            // The same count with the rest of the file after it, which
            // is still too little for a count of two bytes or more: it
            // is refused as a count, before any of its records is read.
            if *width == 1 {
                continue;
            }
            let mut bytes = written.bytes.clone();
            bytes[*at..at + width].fill(0xFF);
            let refused = read(&bytes, &|_| false).unwrap_err();
            assert!(
                refused.0.contains("bytes left"),
                "the count at byte {at}, in the whole file: {refused}"
            );
        }
    }

    #[test]
    fn what_is_not_a_pmd_is_refused() {
        let mut bytes = sample().write().bytes;
        bytes[..3].copy_from_slice(b"PMX");
        let refused = read(&bytes, &|_| false).unwrap_err();
        assert!(refused.0.contains("not a PMD file"), "{refused}");
        assert!(read(b"", &|_| false).is_err());
        assert!(read(b"Pmd", &|_| false).is_err());
    }

    /// `change`d, the sample model is refused for a reason with `why` in
    /// it.
    fn refused(change: impl FnOnce(&mut Pmd), why: &str) {
        let mut pmd = sample();
        change(&mut pmd);
        let refusal = refusal(&pmd);
        assert!(refusal.contains(why), "`{refusal}` is not about `{why}`");
    }

    #[test]
    fn a_bone_the_model_lacks_is_refused_wherever_it_is_named() {
        refused(
            |pmd| pmd.vertices[2].bones[1] = 11,
            "vertex 2 follows bone 11",
        );
        refused(
            |pmd| pmd.vertices[0].bones[0] = NONE,
            "vertex 0 follows bone",
        );
        refused(|pmd| pmd.bones[1].parent = 11, "bone 1 names bone 11");
        // The bone a bone of kind 5 turns with.
        refused(|pmd| pmd.bones[9].other = 11, "bone 9 names bone 11");
        // The bone a bone of kind 9 turns with.
        refused(|pmd| pmd.bones[8].tail = 11, "bone 8 names bone 11");
        refused(|pmd| pmd.iks[0].bone = 11, "an IK chain of bone 11");
        refused(|pmd| pmd.iks[0].target = 11, "bone 4 names bone 11");
        refused(|pmd| pmd.iks[0].target = NONE, "bone 4 names bone");
        refused(|pmd| pmd.iks[0].links[1] = 11, "bone 4 names bone 11");
        refused(|pmd| pmd.bodies[1].bone = 11, "rigid body 1 follows a bone");
    }

    #[test]
    fn a_vertex_the_model_lacks_is_refused_wherever_it_is_named() {
        refused(|pmd| pmd.indices[4] = 4, "a triangle names vertex 4");
        refused(
            |pmd| pmd.morphs[0].offsets[1].0 = 4,
            "the base morph names vertex 4",
        );
        // The base lists three vertices.
        refused(
            |pmd| pmd.morphs[2].offsets[0].0 = 3,
            "morph 2 names base entry 3",
        );
    }

    #[test]
    fn indices_that_are_not_whole_triangles_are_refused() {
        refused(|pmd| pmd.indices.push(0), "10 triangle indices");
        refused(
            |pmd| pmd.materials[0].index_count = 4,
            "material 0 draws 4 indices",
        );
        // Nine indices are there to draw.
        refused(
            |pmd| pmd.materials[2].index_count = 6,
            "the materials draw 12 indices, of 9",
        );
    }

    #[test]
    fn physics_the_format_does_not_have_is_refused() {
        refused(|pmd| pmd.bodies[0].shape = 3, "rigid body 0 has shape 3");
        refused(|pmd| pmd.bodies[2].mode = 3, "rigid body 2 has mode 3");
        refused(|pmd| pmd.joints[0].b = 3, "joint 0 ties rigid body 3");
        refused(
            |pmd| pmd.joints[0].a = u32::MAX,
            "joint 0 ties rigid body -1",
        );
    }
}
