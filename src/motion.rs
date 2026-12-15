//! VMD motions and VPD poses: what MikuMikuDance animates a model with.
//!
//! Both name bones in Shift_JIS. A VMD's names are 15 bytes, cut wherever
//! that falls (inside a character too), so a model's bone is matched by
//! its name's Shift_JIS bytes cut to the same length.

use crate::skeleton::BonePose;
use glam::{Quat, Vec3};
use std::collections::HashMap;

/// The frames MikuMikuDance plays a second.
pub const FRAMES_PER_SECOND: f64 = 30.0;

/// The bytes of a name in a VMD's bone keyframe.
const BONE_NAME: usize = 15;

/// The bytes of an IK bone's name where a motion switches its IK.
const IK_NAME: usize = 20;

/// `name` in Shift_JIS.
pub fn shift_jis(name: &str) -> Vec<u8> {
    encoding_rs::SHIFT_JIS.encode(name).0.into_owned()
}

/// A model bone's name as a VMD writes it: its Shift_JIS bytes, at most
/// 15 of them.
pub fn vmd_name(name: &str) -> Vec<u8> {
    let mut bytes = shift_jis(name);
    bytes.truncate(BONE_NAME);
    bytes
}

/// A fixed-length name field up to its first zero byte.
fn field(bytes: &[u8]) -> &[u8] {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    &bytes[..end]
}

/// How a value eases from one keyframe to the next: the two inner control
/// points of a cubic Bézier curve from (0, 0) to (1, 1).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ease {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
}

impl Ease {
    /// How far along the value is when the time is `x` of the way.
    fn at(&self, x: f32) -> f32 {
        if self.x1 == self.y1 && self.x2 == self.y2 {
            return x;
        }
        let curve = |a: f32, b: f32, t: f32| {
            let s = 1.0 - t;
            3.0 * s * s * t * a + 3.0 * s * t * t * b + t * t * t
        };
        // The curve's `x` rises with `t`: halve the interval that holds it.
        let (mut low, mut high) = (0.0_f32, 1.0_f32);
        for _ in 0..24 {
            let middle = (low + high) / 2.0;
            if curve(self.x1, self.x2, middle) < x {
                low = middle;
            } else {
                high = middle;
            }
        }
        curve(self.y1, self.y2, (low + high) / 2.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct BoneKey {
    frame: u32,
    translation: Vec3,
    rotation: Quat,
    /// For X, Y, Z, and the rotation, into this key from the one before.
    eases: [Ease; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct MorphKey {
    frame: u32,
    weight: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CameraKey {
    frame: u32,
    view: CameraView,
    /// For the target's X, Y, and Z, the rotation, the distance, and the
    /// field of view, into this key from the one before.
    eases: [Ease; 6],
}

/// MikuMikuDance's camera: it looks at `target` from `distance` away
/// (negative is before the model), turned by `rotation`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraView {
    pub target: Vec3,
    /// Angles about X, Y, and Z, in radians.
    pub rotation: Vec3,
    pub distance: f32,
    /// The vertical field of view, in degrees.
    pub fov: f32,
    /// `false` for an orthographic view.
    pub perspective: bool,
}

impl CameraView {
    /// Where the camera is, what it looks at, and which way is up, in
    /// MMD's space.
    pub fn placed(&self) -> (Vec3, Vec3, Vec3) {
        // MikuMikuDance turns its camera the other way about each axis
        // than it turns a bone: about Y, then X, then Z.
        let turn = Quat::from_euler(
            glam::EulerRot::YXZ,
            -self.rotation.y,
            -self.rotation.x,
            -self.rotation.z,
        );
        let eye = self.target + turn * Vec3::new(0.0, 0.0, self.distance);
        (eye, self.target, turn * Vec3::Y)
    }
}

/// The light a VMD keys: its colour, and the way it travels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightKey {
    frame: u32,
    pub color: Vec3,
    pub direction: Vec3,
}

/// A VMD motion: keyframes by bone and by morph name, in frame order,
/// and a camera's and a light's when the file is one of those.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Motion {
    bones: HashMap<Vec<u8>, Vec<BoneKey>>,
    morphs: HashMap<Vec<u8>, Vec<MorphKey>>,
    cameras: Vec<CameraKey>,
    lights: Vec<LightKey>,
    /// By IK bone name: the frames from which its IK is on or off.
    iks: HashMap<Vec<u8>, Vec<(u32, bool)>>,
    /// The frames from which the model is shown or hidden.
    shows: Vec<(u32, bool)>,
    /// The last frame that has a keyframe.
    pub last_frame: u32,
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        if self.0.len() < count {
            return Err("the motion ends before its data does".to_owned());
        }
        let (taken, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(taken)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    /// A count of records of `size` bytes that the rest of the file holds.
    fn count(&mut self, size: usize) -> Result<usize, String> {
        let count = self.u32()? as usize;
        if count
            .checked_mul(size)
            .is_none_or(|bytes| bytes > self.0.len())
        {
            return Err(format!(
                "{count} keyframes in a motion with {} bytes left",
                self.0.len()
            ));
        }
        Ok(count)
    }
}

impl Motion {
    /// Reads a VMD file's bone, morph, camera, and light keyframes. Its
    /// self-shadow and visibility sections are not read.
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let mut reader = Reader(bytes);
        let header = reader.take(30)?;
        if !header.starts_with(b"Vocaloid Motion Data") {
            return Err("not a VMD file".to_owned());
        }
        // The model's name: 10 bytes in the first version, then 20.
        let old = !header.starts_with(b"Vocaloid Motion Data 0002");
        reader.take(if old { 10 } else { 20 })?;

        let mut motion = Self::default();
        for _ in 0..reader.count(111)? {
            let name = field(reader.take(BONE_NAME)?).to_vec();
            let frame = reader.u32()?;
            let translation = Vec3::new(reader.f32()?, reader.f32()?, reader.f32()?);
            let rotation =
                Quat::from_xyzw(reader.f32()?, reader.f32()?, reader.f32()?, reader.f32()?);
            let curve = reader.take(64)?;
            // The first sixteen bytes are x1 of X, Y, Z, R; y1 of them; x2;
            // y2.
            let eases = std::array::from_fn(|value| {
                let point = |index: usize| f32::from(curve[index * 4 + value].min(127)) / 127.0;
                Ease {
                    x1: point(0),
                    y1: point(1),
                    x2: point(2),
                    y2: point(3),
                }
            });
            let finite =
                translation.is_finite() && rotation.is_finite() && rotation.length_squared() > 0.0;
            if !finite {
                continue;
            }
            motion.last_frame = motion.last_frame.max(frame);
            motion.bones.entry(name).or_default().push(BoneKey {
                frame,
                translation,
                rotation: rotation.normalize(),
                eases,
            });
        }
        // A motion may end after its bones.
        if !reader.0.is_empty() {
            for _ in 0..reader.count(23)? {
                let name = field(reader.take(BONE_NAME)?).to_vec();
                let (frame, weight) = (reader.u32()?, reader.f32()?);
                if !weight.is_finite() {
                    continue;
                }
                motion.last_frame = motion.last_frame.max(frame);
                motion
                    .morphs
                    .entry(name)
                    .or_default()
                    .push(MorphKey { frame, weight });
            }
        }
        // Then the camera's and the light's, in files that have them. After
        // a model's keyframes some tools leave a tail that does not read:
        // MikuMikuDance gives a model its bones and morphs all the same.
        let model_frame = motion.last_frame;
        let mut staging = || -> Result<(), String> {
            if !reader.0.is_empty() {
                for _ in 0..reader.count(61)? {
                    let frame = reader.u32()?;
                    let distance = reader.f32()?;
                    let target = Vec3::new(reader.f32()?, reader.f32()?, reader.f32()?);
                    let rotation = Vec3::new(reader.f32()?, reader.f32()?, reader.f32()?);
                    let curve = reader.take(24)?;
                    // Six curves of x1, x2, y1, y2.
                    let eases = std::array::from_fn(|value| {
                        let point =
                            |index: usize| f32::from(curve[value * 4 + index].min(127)) / 127.0;
                        Ease {
                            x1: point(0),
                            x2: point(1),
                            y1: point(2),
                            y2: point(3),
                        }
                    });
                    let fov = reader.u32()? as f32;
                    // 0 is a perspective view.
                    let perspective = reader.take(1)?[0] == 0;
                    if !(target.is_finite() && rotation.is_finite() && distance.is_finite()) {
                        continue;
                    }
                    motion.last_frame = motion.last_frame.max(frame);
                    motion.cameras.push(CameraKey {
                        frame,
                        view: CameraView {
                            target,
                            rotation,
                            distance,
                            fov: fov.clamp(1.0, 125.0),
                            perspective,
                        },
                        eases,
                    });
                }
            }
            if !reader.0.is_empty() {
                for _ in 0..reader.count(28)? {
                    let frame = reader.u32()?;
                    let color = Vec3::new(reader.f32()?, reader.f32()?, reader.f32()?);
                    let direction = Vec3::new(reader.f32()?, reader.f32()?, reader.f32()?);
                    if !(color.is_finite() && direction.is_finite()) {
                        continue;
                    }
                    motion.last_frame = motion.last_frame.max(frame);
                    motion.lights.push(LightKey {
                        frame,
                        color,
                        direction,
                    });
                }
            }
            Ok(())
        };
        let staged = staging();
        if let Err(error) = &staged {
            if motion.bones.is_empty() && motion.morphs.is_empty() {
                return Err(error.clone());
            }
            motion.cameras.clear();
            motion.lights.clear();
            motion.last_frame = model_frame;
        }
        // What follows is read where it can be: a file that ends oddly
        // here is still the motion it was before these were written.
        let staged_frame = motion.last_frame;
        let mut switches = || -> Result<(), String> {
            // The self-shadow's keyframes, which are not read.
            if !reader.0.is_empty() {
                let count = reader.count(9)?;
                reader.take(count * 9)?;
            }
            // Then what shows a model and switches its IK: a frame, whether
            // the model is shown, and each IK bone with whether it is on.
            if !reader.0.is_empty() {
                for _ in 0..reader.count(9)? {
                    let frame = reader.u32()?;
                    let shown = reader.take(1)?[0] != 0;
                    motion.last_frame = motion.last_frame.max(frame);
                    motion.shows.push((frame, shown));
                    for _ in 0..reader.count(IK_NAME + 1)? {
                        // As a bone's keyframes cut its name.
                        let mut name = field(reader.take(IK_NAME)?).to_vec();
                        name.truncate(BONE_NAME);
                        let on = reader.take(1)?[0] != 0;
                        motion.iks.entry(name).or_default().push((frame, on));
                    }
                }
            }
            Ok(())
        };
        // Where the camera's and the light's do not read, the reader is no
        // longer where a section starts: nothing after them is read.
        if staged.is_err() || switches().is_err() {
            motion.iks.clear();
            motion.shows.clear();
            motion.last_frame = staged_frame;
        }
        motion.shows.sort_by_key(|key| key.0);
        for keys in motion.iks.values_mut() {
            keys.sort_by_key(|key| key.0);
        }
        motion.cameras.sort_by_key(|key| key.frame);
        motion.lights.sort_by_key(|key| key.frame);
        for keys in motion.bones.values_mut() {
            keys.sort_by_key(|key| key.frame);
        }
        for keys in motion.morphs.values_mut() {
            keys.sort_by_key(|key| key.frame);
        }
        Ok(motion)
    }

    /// What the motion gives the bone a VMD calls `name` (`vmd_name`) at
    /// `frame`, which may lie between frames. `None` for a bone it has no
    /// keyframes for.
    pub fn bone(&self, name: &[u8], frame: f64) -> Option<BonePose> {
        let keys = self.bones.get(name)?;
        let next = keys.partition_point(|key| f64::from(key.frame) <= frame);
        let pose = |key: &BoneKey| BonePose {
            translation: key.translation,
            rotation: key.rotation,
        };
        Some(
            match (
                next.checked_sub(1).map(|before| &keys[before]),
                keys.get(next),
            ) {
                (Some(before), Some(after)) => {
                    let span = f64::from(after.frame - before.frame);
                    let along = ((frame - f64::from(before.frame)) / span) as f32;
                    let eased: [f32; 4] = std::array::from_fn(|value| after.eases[value].at(along));
                    BonePose {
                        translation: Vec3::new(
                            before.translation.x
                                + (after.translation.x - before.translation.x) * eased[0],
                            before.translation.y
                                + (after.translation.y - before.translation.y) * eased[1],
                            before.translation.z
                                + (after.translation.z - before.translation.z) * eased[2],
                        ),
                        rotation: before.rotation.slerp(after.rotation, eased[3]),
                    }
                }
                (Some(only), None) | (None, Some(only)) => pose(only),
                (None, None) => return None,
            },
        )
    }

    /// The camera at `frame`, in a motion that keys one.
    pub fn camera(&self, frame: f64) -> Option<CameraView> {
        let keys = &self.cameras;
        let next = keys.partition_point(|key| f64::from(key.frame) <= frame);
        Some(
            match (
                next.checked_sub(1).map(|before| &keys[before]),
                keys.get(next),
            ) {
                (Some(before), Some(after)) => {
                    // Keys on neighbouring frames are a cut, not a move.
                    if after.frame - before.frame <= 1 {
                        return Some(before.view);
                    }
                    let span = f64::from(after.frame - before.frame);
                    let along = ((frame - f64::from(before.frame)) / span) as f32;
                    let eased: [f32; 6] = std::array::from_fn(|value| after.eases[value].at(along));
                    let (a, b) = (before.view, after.view);
                    let mix = |from: f32, to: f32, by: f32| from + (to - from) * by;
                    CameraView {
                        target: Vec3::new(
                            mix(a.target.x, b.target.x, eased[0]),
                            mix(a.target.y, b.target.y, eased[1]),
                            mix(a.target.z, b.target.z, eased[2]),
                        ),
                        rotation: a.rotation + (b.rotation - a.rotation) * eased[3],
                        distance: mix(a.distance, b.distance, eased[4]),
                        fov: mix(a.fov, b.fov, eased[5]),
                        perspective: a.perspective,
                    }
                }
                (Some(only), None) | (None, Some(only)) => only.view,
                (None, None) => return None,
            },
        )
    }

    /// The light at `frame`, in a motion that keys one: its colour and the
    /// way it travels.
    pub fn light(&self, frame: f64) -> Option<(Vec3, Vec3)> {
        let keys = &self.lights;
        let next = keys.partition_point(|key| f64::from(key.frame) <= frame);
        Some(
            match (
                next.checked_sub(1).map(|before| &keys[before]),
                keys.get(next),
            ) {
                (Some(before), Some(after)) => {
                    let span = f64::from(after.frame - before.frame);
                    let along = ((frame - f64::from(before.frame)) / span) as f32;
                    (
                        before.color.lerp(after.color, along),
                        before.direction.lerp(after.direction, along),
                    )
                }
                (Some(only), None) | (None, Some(only)) => (only.color, only.direction),
                (None, None) => return None,
            },
        )
    }

    /// The weight the motion gives the morph a VMD calls `name` at
    /// `frame`.
    pub fn morph(&self, name: &[u8], frame: f64) -> Option<f32> {
        let keys = self.morphs.get(name)?;
        let next = keys.partition_point(|key| f64::from(key.frame) <= frame);
        Some(
            match (
                next.checked_sub(1).map(|before| &keys[before]),
                keys.get(next),
            ) {
                (Some(before), Some(after)) => {
                    let span = f64::from(after.frame - before.frame);
                    let along = ((frame - f64::from(before.frame)) / span) as f32;
                    before.weight + (after.weight - before.weight) * along
                }
                (Some(only), None) | (None, Some(only)) => only.weight,
                (None, None) => return None,
            },
        )
    }

    /// Whether the IK of the bone a VMD calls `name` is on at `frame`;
    /// `None` in a motion that does not switch it.
    pub fn ik(&self, name: &[u8], frame: f64) -> Option<bool> {
        stepped(self.iks.get(name)?, frame)
    }

    /// Whether the model is shown at `frame`; `None` in a motion that
    /// does not say.
    pub fn shown(&self, frame: f64) -> Option<bool> {
        stepped(&self.shows, frame)
    }
}

/// What `keys`, in frame order, say at `frame`: each from its own frame
/// on, and the first before it.
fn stepped(keys: &[(u32, bool)], frame: f64) -> Option<bool> {
    let next = keys.partition_point(|key| f64::from(key.0) <= frame);
    keys.get(next.saturating_sub(1)).map(|key| key.1)
}

/// A VPD pose: what it gives each bone it names, by the bone's name.
pub fn read_pose(bytes: &[u8]) -> Result<HashMap<String, BonePose>, String> {
    let (text, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
    if !text.trim_start().starts_with("Vocaloid Pose Data file") {
        return Err("not a VPD file".to_owned());
    }
    // `Bone3{name`, then a line of three numbers and a line of four, each
    // ended by `;` and maybe a comment.
    let numbers = |line: &str| -> Option<Vec<f32>> {
        line.split(';')
            .next()?
            .split(',')
            .map(|number| number.trim().parse().ok())
            .collect()
    };
    let mut poses = HashMap::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let line = line.trim();
        let Some((head, name)) = line.split_once('{') else {
            continue;
        };
        if !head.starts_with("Bone") {
            continue;
        }
        let translation = lines
            .next()
            .and_then(numbers)
            .filter(|values| values.len() == 3);
        let rotation = lines
            .next()
            .and_then(numbers)
            .filter(|values| values.len() == 4);
        let (Some(t), Some(r)) = (translation, rotation) else {
            return Err(format!("bone `{name}` has no translation and rotation"));
        };
        let rotation = Quat::from_xyzw(r[0], r[1], r[2], r[3]);
        let translation = Vec3::new(t[0], t[1], t[2]);
        if !(translation.is_finite() && rotation.is_finite() && rotation.length_squared() > 0.0) {
            return Err(format!("bone `{name}` is not finite"));
        }
        poses.insert(
            name.trim().to_owned(),
            BonePose {
                translation,
                rotation: rotation.normalize(),
            },
        );
    }
    Ok(poses)
}

/// Motions the tests write themselves.
#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;

    /// A VMD's bytes: bone keys (name, frame, translation, radians about
    /// Z) eased linearly, and morph keys (name, frame, weight).
    pub(crate) fn vmd(
        bones: &[(&str, u32, [f32; 3], f32)],
        morphs: &[(&str, u32, f32)],
    ) -> Vec<u8> {
        let field = |name: &str| {
            let mut field = vmd_name(name);
            field.resize(15, 0);
            field
        };
        let mut bytes = b"Vocaloid Motion Data 0002".to_vec();
        bytes.resize(50, 0);
        bytes.extend((bones.len() as u32).to_le_bytes());
        for (name, frame, translation, angle) in bones {
            bytes.extend(field(name));
            bytes.extend(frame.to_le_bytes());
            for value in translation {
                bytes.extend(value.to_le_bytes());
            }
            for value in Quat::from_rotation_z(*angle).to_array() {
                bytes.extend(value.to_le_bytes());
            }
            // Every control point on the diagonal.
            bytes.extend([20; 64]);
        }
        bytes.extend((morphs.len() as u32).to_le_bytes());
        for (name, frame, weight) in morphs {
            bytes.extend(field(name));
            bytes.extend(frame.to_le_bytes());
            bytes.extend(weight.to_le_bytes());
        }
        bytes
    }

    /// A switch's keyframe: its frame, whether the model is shown, and
    /// each IK bone with whether its IK is on.
    pub(crate) type Switch<'a> = (u32, bool, &'a [(&'a str, bool)]);

    /// `bytes` (a VMD's, from `vmd`) with no camera, light, or self-shadow
    /// keyframes, then the keyframes that show a model and switch its IK.
    pub(crate) fn switched(mut bytes: Vec<u8>, keys: &[Switch]) -> Vec<u8> {
        bytes.extend([0; 12]);
        bytes.extend((keys.len() as u32).to_le_bytes());
        for (frame, shown, iks) in keys {
            bytes.extend(frame.to_le_bytes());
            bytes.push(u8::from(*shown));
            bytes.extend((iks.len() as u32).to_le_bytes());
            for (name, on) in *iks {
                let mut field = shift_jis(name);
                field.resize(20, 0);
                bytes.extend(field);
                bytes.push(u8::from(*on));
            }
        }
        bytes
    }

    pub(crate) fn motion(
        bones: &[(&str, u32, [f32; 3], f32)],
        morphs: &[(&str, u32, f32)],
    ) -> Motion {
        Motion::read(&vmd(bones, morphs)).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A VMD with `keys` for one bone: frame, translation, rotation about
    /// Z in radians, and the same curve for every value.
    fn vmd(name: &str, keys: &[(u32, [f32; 3], f32, [u8; 4])]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut header = b"Vocaloid Motion Data 0002".to_vec();
        header.resize(30, 0);
        bytes.extend(header);
        bytes.extend([0; 20]);
        bytes.extend((keys.len() as u32).to_le_bytes());
        for (frame, translation, angle, curve) in keys {
            let mut field = vmd_name(name);
            field.resize(15, 0);
            bytes.extend(field);
            bytes.extend(frame.to_le_bytes());
            for value in translation {
                bytes.extend(value.to_le_bytes());
            }
            for value in Quat::from_rotation_z(*angle).to_array() {
                bytes.extend(value.to_le_bytes());
            }
            let mut interpolation = [0_u8; 64];
            for value in 0..4 {
                for point in 0..4 {
                    interpolation[point * 4 + value] = curve[point];
                }
            }
            bytes.extend(interpolation);
        }
        bytes.extend(0_u32.to_le_bytes());
        bytes
    }

    const LINEAR: [u8; 4] = [20, 20, 107, 107];

    #[test]
    fn keyframes_are_interpolated() {
        let bytes = vmd(
            "センター",
            &[
                (0, [0.0; 3], 0.0, LINEAR),
                (10, [10.0, 0.0, -4.0], 1.0, LINEAR),
            ],
        );
        let motion = Motion::read(&bytes).unwrap();
        assert_eq!(motion.last_frame, 10);
        let name = vmd_name("センター");
        let at = |frame: f64| motion.bone(&name, frame).unwrap();
        assert_eq!(at(0.0).translation, Vec3::ZERO);
        assert!(
            at(5.0)
                .translation
                .abs_diff_eq(Vec3::new(5.0, 0.0, -2.0), 1e-5)
        );
        assert!(
            at(2.5)
                .rotation
                .abs_diff_eq(Quat::from_rotation_z(0.25), 1e-5)
        );
        // Held before the first key and after the last.
        assert_eq!(at(-3.0).translation, Vec3::ZERO);
        assert_eq!(at(99.0).translation, Vec3::new(10.0, 0.0, -4.0));
        assert!(motion.bone(&vmd_name("頭"), 0.0).is_none());
    }

    #[test]
    fn a_curve_eases_the_way_between_keys() {
        // Slow at first, fast at the end.
        let bytes = vmd(
            "頭",
            &[
                (0, [0.0; 3], 0.0, LINEAR),
                (10, [10.0, 0.0, 0.0], 0.0, [127, 0, 127, 0]),
            ],
        );
        let motion = Motion::read(&bytes).unwrap();
        let x = |frame: f64| motion.bone(&vmd_name("頭"), frame).unwrap().translation.x;
        assert!(x(5.0) < 2.0, "{}", x(5.0));
        assert!(x(9.0) > x(5.0) && x(9.0) < 10.0);
        assert_eq!(x(10.0), 10.0);
    }

    #[test]
    fn long_names_match_by_their_first_fifteen_bytes() {
        // Eight full-width characters are sixteen bytes: the VMD cuts the
        // last in half.
        let name = "左足ＩＫ親先先先";
        assert_eq!(shift_jis(name).len(), 16);
        let motion = Motion::read(&vmd(name, &[(0, [1.0, 2.0, 3.0], 0.0, LINEAR)])).unwrap();
        assert!(motion.bone(&vmd_name(name), 0.0).is_some());
    }

    #[test]
    fn a_motion_switches_ik_and_shows_the_model_by_steps() {
        let bytes = fixtures::switched(
            fixtures::vmd(&[("頭", 0, [0.0; 3], 0.0)], &[]),
            &[
                (10, true, &[("左足ＩＫ", false), ("右足ＩＫ", true)]),
                (20, false, &[("左足ＩＫ", true), ("右足ＩＫ", true)]),
            ],
        );
        let motion = Motion::read(&bytes).unwrap();
        let left = vmd_name("左足ＩＫ");
        // The first keyframe's before it, then each from its frame on.
        assert_eq!(motion.ik(&left, 0.0), Some(false));
        assert_eq!(motion.ik(&left, 19.9), Some(false));
        assert_eq!(motion.ik(&left, 20.0), Some(true));
        assert_eq!(motion.ik(&vmd_name("右足ＩＫ"), 15.0), Some(true));
        assert_eq!(motion.ik(&vmd_name("左つま先ＩＫ"), 15.0), None);
        assert_eq!(motion.shown(15.0), Some(true));
        assert_eq!(motion.shown(25.0), Some(false));
        assert_eq!(motion.last_frame, 20);
        // A motion without these keyframes says nothing.
        let plain = fixtures::motion(&[("頭", 0, [0.0; 3], 0.0)], &[]);
        assert_eq!(plain.ik(&left, 0.0), None);
        assert_eq!(plain.shown(0.0), None);
        // Nor does one whose keyframes of this kind are cut short: the
        // rest of it is read.
        let cut = Motion::read(&bytes[..bytes.len() - 5]).unwrap();
        assert_eq!(cut.ik(&left, 0.0), None);
        assert_eq!(cut.shown(15.0), None);
        assert!(cut.bone(&vmd_name("頭"), 0.0).is_some());
    }

    #[test]
    fn what_follows_a_tail_that_does_not_read_is_not_read() {
        // A camera count the file does not hold, then bytes that would
        // read as "the model is hidden from frame 0" from where the
        // count left off.
        let mut bytes = fixtures::vmd(&[("頭", 0, [0.0; 3], 0.0)], &[]);
        bytes.extend(u32::MAX.to_le_bytes());
        bytes.extend(0_u32.to_le_bytes());
        bytes.extend(1_u32.to_le_bytes());
        bytes.extend(0_u32.to_le_bytes());
        bytes.push(0);
        bytes.extend(0_u32.to_le_bytes());
        let motion = Motion::read(&bytes).unwrap();
        assert!(motion.bone(&vmd_name("頭"), 0.0).is_some());
        assert_eq!(motion.shown(0.0), None);
    }

    #[test]
    fn a_models_motion_is_read_whatever_follows_its_morphs() {
        // Some tools write a camera's count that the file does not hold
        // after a model's keyframes.
        let mut bytes = fixtures::vmd(&[("頭", 3, [1.0, 0.0, 0.0], 0.0)], &[("あ", 5, 1.0)]);
        bytes.extend(1473_u32.to_le_bytes());
        bytes.extend([7; 65]);
        let motion = Motion::read(&bytes).unwrap();
        assert!(motion.bone(&vmd_name("頭"), 0.0).is_some());
        assert_eq!(motion.morph(&vmd_name("あ"), 9.0), Some(1.0));
        assert_eq!(motion.last_frame, 5);
        // With no model's keyframes before it, the file is refused.
        let mut camera = fixtures::vmd(&[], &[]);
        camera.extend(1473_u32.to_le_bytes());
        camera.extend([7; 65]);
        assert!(Motion::read(&camera).is_err());
    }

    #[test]
    fn bad_motions_are_refused() {
        assert!(Motion::read(b"not a motion").is_err());
        let mut bytes = vmd("頭", &[(0, [0.0; 3], 0.0, LINEAR)]);
        // A count the file does not hold.
        bytes[50..54].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Motion::read(&bytes).is_err());
    }

    #[test]
    fn a_pose_is_read() {
        let text = "Vocaloid Pose Data file\r\n\r\nmiku.osm;\t\t// 親ファイル名\r\n2;\t\t\t\t// 総ポーズボーン数\r\n\r\nBone0{右腕\r\n  0.000000,0.000000,0.000000;\t\t\t\t// trans x,y,z\r\n  0.000000,0.000000,0.382683,0.923880;\t\t// Quaternion x,y,z,w\r\n}\r\n\r\nBone1{センター\r\n  1.0,-2.5,0.0;\r\n  0,0,0,1;\r\n}\r\n";
        let poses = read_pose(&shift_jis(text)).unwrap();
        assert_eq!(poses.len(), 2);
        assert_eq!(poses["センター"].translation, Vec3::new(1.0, -2.5, 0.0));
        let arm = poses["右腕"].rotation;
        assert!(arm.abs_diff_eq(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4), 1e-5));
        assert!(read_pose(b"something else").is_err());
    }
}
