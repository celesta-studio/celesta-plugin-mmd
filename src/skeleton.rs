//! A model's bones posed: local transforms, appended transforms (付与),
//! and inverse kinematics, in the order MikuMikuDance deforms them.
//!
//! Everything here is in MMD's own space and units, with the file's
//! quaternions and limits as they are; `scene.rs` takes the result to
//! Celesta's space. The order of work follows saba's `PMXModel`; the
//! appended transforms (`update_append` and `update_local`) are ported
//! from its `PMXNode`, and the IK solver (`solve`, `solve_once`,
//! `solve_plane`, and `decompose`) from its `MMDIkSolver`; all reproduce
//! MikuMikuDance's. saba is Copyright (c) 2016-2017 benikabocha, under the
//! MIT licence (`LICENSE-saba`).

use crate::pmx;
use glam::{EulerRot, Mat3, Mat4, Quat, Vec3};

/// What a motion, a pose, or a bone morph gives one bone: an offset from
/// its rest place, and a turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BonePose {
    pub translation: Vec3,
    pub rotation: Quat,
}

impl Default for BonePose {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        }
    }
}

struct IkLink {
    bone: usize,
    /// The least and greatest Euler angles, when the link is limited.
    limits: Option<(Vec3, Vec3)>,
}

struct Ik {
    target: usize,
    iterations: u32,
    limit_angle: f32,
    links: Vec<IkLink>,
}

struct Bone {
    /// Where the bone is at rest, in the model.
    position: Vec3,
    parent: Option<usize>,
    children: Vec<usize>,
    after_physics: bool,
    /// The bone it takes a share of rotation or translation from.
    append: Option<Append>,
    ik: Option<Ik>,
}

struct Append {
    bone: usize,
    ratio: f32,
    rotate: bool,
    translate: bool,
    local: bool,
}

/// A model's bones at rest, and how they deform.
pub struct Skeleton {
    bones: Vec<Bone>,
    /// By deform layer, then by index.
    order: Vec<usize>,
}

/// A pose part way: the bones deformed before the physics, which
/// `Skeleton::finish` completes.
pub struct Posed(Vec<State>);

impl Posed {
    /// Every bone's transform as it stands.
    pub fn globals(&self) -> Vec<Mat4> {
        self.0.iter().map(|state| state.global).collect()
    }
}

/// One bone while a pose is worked out.
#[derive(Clone, Copy)]
struct State {
    pose: BonePose,
    /// What inverse kinematics turns the bone by, before its own turn.
    ik_rotation: Quat,
    append_rotation: Quat,
    append_translation: Vec3,
    local: Mat4,
    global: Mat4,
}

/// The most times an IK chain is iterated, whatever the model says.
const MAX_IK_ITERATIONS: u32 = 256;

/// The most links of an IK chain that are solved. MikuMikuDance's models
/// have a handful; a file that claims thousands would make every frame
/// cost links × iterations × the bones below them.
const MAX_IK_LINKS: usize = 64;

impl Skeleton {
    pub fn new(model: &pmx::Model) -> Self {
        let index = |bone: i32| {
            usize::try_from(bone)
                .ok()
                .filter(|bone| *bone < model.bones.len())
        };
        let mut bones: Vec<Bone> = model
            .bones
            .iter()
            .enumerate()
            .map(|(own, bone)| {
                let has = |flag: u16| bone.flags & flag != 0;
                Bone {
                    position: Vec3::from(bone.position),
                    // A bone that names itself or a later ancestor loop
                    // is cut loose below.
                    parent: index(bone.parent).filter(|parent| *parent != own),
                    children: Vec::new(),
                    after_physics: has(pmx::Bone::AFTER_PHYSICS),
                    append: bone.append.and_then(|(from, ratio)| {
                        let from = index(from).filter(|from| *from != own)?;
                        Some(Append {
                            bone: from,
                            ratio,
                            rotate: has(pmx::Bone::APPEND_ROTATE),
                            translate: has(pmx::Bone::APPEND_TRANSLATE),
                            local: has(pmx::Bone::APPEND_LOCAL),
                        })
                    }),
                    ik: bone.ik.as_ref().and_then(|ik| {
                        Some(Ik {
                            target: index(ik.target)?,
                            iterations: (ik.iterations.max(0) as u32).min(MAX_IK_ITERATIONS),
                            // A file may hold anything: a limit that is
                            // not a number, or negative, is no limit or
                            // its size.
                            limit_angle: if ik.limit_angle.is_finite() {
                                ik.limit_angle.abs()
                            } else {
                                std::f32::consts::PI
                            },
                            links: ik
                                .links
                                .iter()
                                .take(MAX_IK_LINKS)
                                .filter_map(|link| {
                                    Some(IkLink {
                                        bone: index(link.bone)?,
                                        // In order, and only when every
                                        // number is one.
                                        limits: link
                                            .limits
                                            .map(|(low, high)| (Vec3::from(low), Vec3::from(high)))
                                            .filter(|(low, high)| {
                                                low.is_finite() && high.is_finite()
                                            })
                                            .map(|(low, high)| (low.min(high), low.max(high))),
                                    })
                                })
                                .collect(),
                        })
                    }),
                }
            })
            .collect();
        // A parent chain that comes back to its bone would never end: such
        // a bone has no parent. Each bone is walked from once: 0 not seen,
        // 1 on the chain being walked, 2 known to reach a root.
        let mut seen = vec![0_u8; bones.len()];
        for start in 0..bones.len() {
            let mut chain = Vec::new();
            let mut at = Some(start);
            while let Some(bone) = at {
                match seen[bone] {
                    0 => {
                        seen[bone] = 1;
                        chain.push(bone);
                        at = bones[bone].parent;
                    }
                    // Back on this chain: cut the loop here.
                    1 => {
                        bones[*chain.last().expect("the bone that led back")].parent = None;
                        break;
                    }
                    _ => break,
                }
            }
            for bone in chain {
                seen[bone] = 2;
            }
        }
        for bone in 0..bones.len() {
            if let Some(parent) = bones[bone].parent {
                bones[parent].children.push(bone);
            }
        }
        let mut order: Vec<usize> = (0..bones.len()).collect();
        order.sort_by_key(|&bone| (model.bones[bone].deform_layer, bone));
        Self { bones, order }
    }

    pub fn len(&self) -> usize {
        self.bones.len()
    }

    /// `bone`'s parent.
    pub fn parent(&self, bone: usize) -> Option<usize> {
        self.bones[bone].parent
    }

    /// Where `bone` is at rest, in the model.
    pub fn rest(&self, bone: usize) -> Vec3 {
        self.bones[bone].position
    }

    /// Every bone, each after its parent.
    pub fn parents_first(&self) -> Vec<usize> {
        let mut order = Vec::with_capacity(self.bones.len());
        let mut pending: Vec<usize> = (0..self.bones.len())
            .rev()
            .filter(|bone| self.bones[*bone].parent.is_none())
            .collect();
        while let Some(bone) = pending.pop() {
            order.push(bone);
            pending.extend(self.bones[bone].children.iter().rev());
        }
        order
    }

    pub fn is_empty(&self) -> bool {
        self.bones.is_empty()
    }

    /// Every bone's transform in the model, for `poses` (one per bone):
    /// the bones not marked "after physics", then those that are.
    pub fn evaluate(&self, poses: &[BonePose]) -> Vec<Mat4> {
        self.evaluate_with(poses, &[])
    }

    /// As `evaluate`, with the IK of each bone that `ik_off` marks left
    /// unsolved: its links keep the turns `poses` give them.
    pub fn evaluate_with(&self, poses: &[BonePose], ik_off: &[bool]) -> Vec<Mat4> {
        let mut posed = self.pose(poses, ik_off);
        let globals = posed.globals();
        self.finish(&mut posed, globals, ik_off)
    }

    /// The bones not marked "after physics", deformed for `poses`: what
    /// the physics starts from. `finish` deforms the rest.
    pub fn pose(&self, poses: &[BonePose], ik_off: &[bool]) -> Posed {
        let mut states: Vec<State> = (0..self.bones.len())
            .map(|bone| State {
                pose: poses.get(bone).copied().unwrap_or_default(),
                ik_rotation: Quat::IDENTITY,
                append_rotation: Quat::IDENTITY,
                append_translation: Vec3::ZERO,
                local: Mat4::IDENTITY,
                global: Mat4::IDENTITY,
            })
            .collect();
        self.deform(&mut states, false, ik_off);
        Posed(states)
    }

    /// Every bone's transform: `globals` (the bones `pose` deformed, as
    /// the physics left them), then the bones marked "after physics"
    /// deformed on top of them.
    pub fn finish(&self, posed: &mut Posed, globals: Vec<Mat4>, ik_off: &[bool]) -> Vec<Mat4> {
        for (state, global) in posed.0.iter_mut().zip(globals) {
            state.global = global;
        }
        self.deform(&mut posed.0, true, ik_off);
        posed.globals()
    }

    /// What takes a vertex at rest to where bone `bone`'s transform
    /// `global` puts it.
    pub fn skinning(&self, bone: usize, global: Mat4) -> Mat4 {
        global * Mat4::from_translation(-self.bones[bone].position)
    }

    fn deform(&self, states: &mut [State], after_physics: bool, ik_off: &[bool]) {
        let mine = |bone: &usize| self.bones[*bone].after_physics == after_physics;
        // The bones this pass starts from: those whose parent is not
        // deformed in it, which it hangs on their parent as it stands.
        let starts = |bone: usize| {
            self.bones[bone]
                .parent
                .is_none_or(|parent| self.bones[parent].after_physics != after_physics)
        };
        for &bone in self.order.iter().filter(|bone| mine(bone)) {
            self.update_local(states, bone);
        }
        for &bone in self.order.iter().filter(|bone| mine(bone)) {
            if starts(bone) {
                self.update_pass(states, bone, after_physics);
            }
        }
        for &bone in self.order.iter().filter(|bone| mine(bone)) {
            if self.bones[bone].append.is_some() {
                self.update_append(states, bone);
                self.update_global(states, bone);
            }
            let off = ik_off.get(bone).copied().unwrap_or(false);
            if let (Some(ik), false) = (&self.bones[bone].ik, off) {
                self.solve(states, bone, ik);
                self.update_global(states, bone);
            }
        }
        for &bone in self.order.iter().filter(|bone| mine(bone)) {
            if starts(bone) {
                self.update_pass(states, bone, after_physics);
            }
        }
    }

    /// `update_global` for a pass: the bones before the physics take every
    /// bone below them along, as the physics starts from all of them; the
    /// bones after it take only bones of their own pass, so a bone the
    /// physics placed keeps that place.
    fn update_pass(&self, states: &mut [State], bone: usize, after_physics: bool) {
        if !after_physics {
            return self.update_global(states, bone);
        }
        let mut pending = vec![bone];
        while let Some(bone) = pending.pop() {
            let parent = self.bones[bone]
                .parent
                .map_or(Mat4::IDENTITY, |parent| states[parent].global);
            states[bone].global = parent * states[bone].local;
            pending.extend(
                self.bones[bone]
                    .children
                    .iter()
                    .filter(|child| self.bones[**child].after_physics),
            );
        }
    }

    fn update_local(&self, states: &mut [State], bone: usize) {
        let rest = &self.bones[bone];
        let state = &mut states[bone];
        let from_parent = rest.position
            - rest
                .parent
                .map_or(Vec3::ZERO, |parent| self.bones[parent].position);
        let appended = rest.append.as_ref();
        let mut translation = state.pose.translation;
        if appended.is_some_and(|append| append.translate) {
            translation += state.append_translation;
        }
        let mut rotation = state.ik_rotation * state.pose.rotation;
        if appended.is_some_and(|append| append.rotate) {
            rotation *= state.append_rotation;
        }
        state.local = Mat4::from_translation(from_parent + translation) * Mat4::from_quat(rotation);
    }

    /// `bone`'s transform in the model from its parent's, and its
    /// descendants' after it.
    fn update_global(&self, states: &mut [State], bone: usize) {
        let mut pending = vec![bone];
        while let Some(bone) = pending.pop() {
            let parent = self.bones[bone]
                .parent
                .map_or(Mat4::IDENTITY, |parent| states[parent].global);
            states[bone].global = parent * states[bone].local;
            pending.extend(&self.bones[bone].children);
        }
    }

    fn update_append(&self, states: &mut [State], bone: usize) {
        let append = self.bones[bone]
            .append
            .as_ref()
            .expect("checked by the caller");
        let from = &states[append.bone];
        // What the other bone was itself given, when it is appended too.
        let inherits = !append.local && self.bones[append.bone].append.is_some();
        if append.rotate {
            let mut rotation = if inherits {
                from.append_rotation
            } else {
                from.pose.rotation
            };
            if self.bones[append.bone].ik.is_some() || from.ik_rotation != Quat::IDENTITY {
                rotation = from.ik_rotation * rotation;
            }
            states[bone].append_rotation = Quat::IDENTITY.slerp(rotation, append.ratio);
        }
        if append.translate {
            let from = &states[append.bone];
            let translation = if inherits {
                from.append_translation
            } else {
                from.pose.translation
            };
            states[bone].append_translation = translation * append.ratio;
        }
        self.update_local(states, bone);
    }

    /// Turns the links of `ik` so that its target bone reaches `bone`.
    fn solve(&self, states: &mut [State], bone: usize, ik: &Ik) {
        let mut previous = vec![Vec3::ZERO; ik.links.len()];
        let mut plane_angle = vec![0.0_f32; ik.links.len()];
        let mut kept = vec![Quat::IDENTITY; ik.links.len()];
        for link in &ik.links {
            states[link.bone].ik_rotation = Quat::IDENTITY;
            self.update_local(states, link.bone);
            self.update_global(states, link.bone);
        }
        let position = |states: &[State], bone: usize| states[bone].global.w_axis.truncate();
        let mut nearest = f32::MAX;
        for iteration in 0..ik.iterations {
            self.solve_once(states, bone, ik, iteration, &mut previous, &mut plane_angle);
            let distance = position(states, ik.target).distance(position(states, bone));
            if distance < nearest {
                nearest = distance;
                for (kept, link) in kept.iter_mut().zip(&ik.links) {
                    *kept = states[link.bone].ik_rotation;
                }
            } else {
                // No nearer: back to the nearest, and done.
                for (kept, link) in kept.iter().zip(&ik.links) {
                    states[link.bone].ik_rotation = *kept;
                    self.update_local(states, link.bone);
                    self.update_global(states, link.bone);
                }
                break;
            }
        }
    }

    fn solve_once(
        &self,
        states: &mut [State],
        bone: usize,
        ik: &Ik,
        iteration: u32,
        previous: &mut [Vec3],
        plane_angle: &mut [f32],
    ) {
        let position = |states: &[State], bone: usize| states[bone].global.w_axis.truncate();
        for (index, link) in ik.links.iter().enumerate() {
            if link.bone == ik.target {
                continue;
            }
            // A link that turns about one axis only, as a knee does.
            if let Some((low, high)) = link.limits {
                let free = |axis: usize| low[axis] != 0.0 || high[axis] != 0.0;
                let fixed = |axis: usize| low[axis] == 0.0 || high[axis] == 0.0;
                let single = (0..3)
                    .find(|&axis| free(axis) && (0..3).filter(|other| *other != axis).all(fixed));
                if let Some(axis) = single {
                    self.solve_plane(states, bone, ik, index, axis, iteration, plane_angle);
                    continue;
                }
            }
            let to_link = states[link.bone].global.inverse();
            let goal = to_link.transform_point3(position(states, bone));
            let reached = to_link.transform_point3(position(states, ik.target));
            let (Some(goal), Some(reached)) = (goal.try_normalize(), reached.try_normalize())
            else {
                continue;
            };
            let angle = reached.dot(goal).clamp(-1.0, 1.0).acos();
            if angle.to_degrees() < 1e-3 {
                continue;
            }
            let angle = angle.clamp(-ik.limit_angle, ik.limit_angle);
            let Some(axis) = reached.cross(goal).try_normalize() else {
                continue;
            };
            let turn = Quat::from_axis_angle(axis, angle);
            let state = states[link.bone];
            let mut rotation = state.ik_rotation * state.pose.rotation * turn;
            if let Some((low, high)) = link.limits {
                let angles = decompose(Mat3::from_quat(rotation), previous[index]);
                let limit = Vec3::splat(ik.limit_angle);
                let clamped = angles.clamp(low, high);
                let clamped = (clamped - previous[index]).clamp(-limit, limit) + previous[index];
                rotation = Quat::from_euler(EulerRot::XYZ, clamped.x, clamped.y, clamped.z);
                previous[index] = clamped;
            }
            states[link.bone].ik_rotation = rotation * state.pose.rotation.inverse();
            self.update_local(states, link.bone);
            self.update_global(states, link.bone);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn solve_plane(
        &self,
        states: &mut [State],
        bone: usize,
        ik: &Ik,
        index: usize,
        axis: usize,
        iteration: u32,
        plane_angle: &mut [f32],
    ) {
        let link = &ik.links[index];
        let (low, high) = link.limits.expect("a limited link");
        let about = [Vec3::X, Vec3::Y, Vec3::Z][axis];
        let position = |states: &[State], bone: usize| states[bone].global.w_axis.truncate();
        let to_link = states[link.bone].global.inverse();
        let goal = to_link.transform_point3(position(states, bone));
        let reached = to_link.transform_point3(position(states, ik.target));
        let (Some(goal), Some(reached)) = (goal.try_normalize(), reached.try_normalize()) else {
            return;
        };
        let angle = reached
            .dot(goal)
            .clamp(-1.0, 1.0)
            .acos()
            .clamp(-ik.limit_angle, ik.limit_angle);
        // Whichever way about the axis brings the target nearer.
        let nearer = |angle: f32| (Quat::from_axis_angle(about, angle) * reached).dot(goal);
        let mut turned = plane_angle[index];
        if nearer(angle) > nearer(-angle) {
            turned += angle;
        } else {
            turned -= angle;
        }
        if iteration == 0 && (turned < low[axis] || turned > high[axis]) {
            if -turned > low[axis] && -turned < high[axis] {
                turned = -turned;
            } else {
                let middle = (low[axis] + high[axis]) * 0.5;
                if (middle - turned).abs() > (middle + turned).abs() {
                    turned = -turned;
                }
            }
        }
        let turned = turned.clamp(low[axis], high[axis]);
        plane_angle[index] = turned;
        let own = states[link.bone].pose.rotation;
        states[link.bone].ik_rotation = Quat::from_axis_angle(about, turned) * own.inverse();
        self.update_local(states, link.bone);
        self.update_global(states, link.bone);
    }
}

/// The difference of two angles, between −π and π.
fn angle_between(a: f32, b: f32) -> f32 {
    let difference = (a - b).rem_euclid(std::f32::consts::TAU);
    if difference > std::f32::consts::PI {
        difference - std::f32::consts::TAU
    } else {
        difference
    }
}

/// The angles about X, Y, and Z whose turns, composed as
/// `Quat::from_euler(EulerRot::XYZ, …)` composes them, give `matrix`: of
/// the sets that do, the one nearest `before`.
fn decompose(matrix: Mat3, before: Vec3) -> Vec3 {
    use std::f32::consts::PI;
    // For X·Y·Z, the first row is (cy·cz, −cy·sz, sy).
    let sine_y = matrix.z_axis.x;
    let mut angles = Vec3::ZERO;
    if 1.0 - sine_y.abs() < 1e-6 {
        // Y at a right angle: X and Z turn about the same line.
        angles.y = sine_y.clamp(-1.0, 1.0).asin();
        if before.x.sin().abs() < before.z.sin().abs() {
            if before.x.cos() > 0.0 {
                angles.x = 0.0;
                angles.z = matrix.x_axis.y.clamp(-1.0, 1.0).asin();
            } else {
                angles.x = PI;
                angles.z = (-matrix.x_axis.y).clamp(-1.0, 1.0).asin();
            }
        } else if before.z.cos() > 0.0 {
            angles.z = 0.0;
            angles.x = matrix.y_axis.z.clamp(-1.0, 1.0).asin();
        } else {
            angles.z = PI;
            angles.x = (-matrix.y_axis.z).clamp(-1.0, 1.0).asin();
        }
    } else {
        angles.x = (-matrix.z_axis.y).atan2(matrix.z_axis.z);
        angles.y = sine_y.clamp(-1.0, 1.0).asin();
        angles.z = (-matrix.y_axis.x).atan2(matrix.x_axis.x);
    }
    let error = |angles: Vec3| {
        angle_between(angles.x, before.x).abs()
            + angle_between(angles.y, before.y).abs()
            + angle_between(angles.z, before.z).abs()
    };
    let mut best = angles;
    for x in [PI, -PI] {
        for y in [PI, -PI] {
            for z in [PI, -PI] {
                let other = Vec3::new(angles.x + x, y - angles.y, angles.z + z);
                if error(other) < error(best) {
                    best = other;
                }
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bone(position: [f32; 3], parent: i32) -> pmx::Bone {
        pmx::Bone {
            position,
            parent,
            ..pmx::Bone::default()
        }
    }

    fn model(bones: Vec<pmx::Bone>) -> pmx::Model {
        pmx::Model {
            bones,
            ..pmx::Model::default()
        }
    }

    fn place(matrix: &Mat4) -> Vec3 {
        matrix.w_axis.truncate()
    }

    #[test]
    fn at_rest_every_bone_is_where_the_file_puts_it() {
        let skeleton = Skeleton::new(&model(vec![
            bone([0.0, 1.0, 0.0], -1),
            bone([0.0, 2.0, 0.0], 0),
            bone([1.0, 2.0, 0.0], 1),
        ]));
        let globals = skeleton.evaluate(&[]);
        assert_eq!(place(&globals[2]), Vec3::new(1.0, 2.0, 0.0));
        // And a vertex at rest stays where it is.
        for (bone, global) in globals.iter().enumerate() {
            assert!(
                skeleton
                    .skinning(bone, *global)
                    .abs_diff_eq(Mat4::IDENTITY, 1e-6)
            );
        }
    }

    #[test]
    fn a_parents_turn_carries_its_children() {
        let skeleton = Skeleton::new(&model(vec![
            bone([0.0, 0.0, 0.0], -1),
            bone([1.0, 0.0, 0.0], 0),
        ]));
        let mut poses = vec![BonePose::default(); 2];
        poses[0].rotation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        poses[0].translation = Vec3::new(0.0, 0.0, 5.0);
        let globals = skeleton.evaluate(&poses);
        assert!(place(&globals[1]).abs_diff_eq(Vec3::new(0.0, 1.0, 5.0), 1e-5));
    }

    #[test]
    fn an_appended_bone_takes_a_share_of_the_others_turn() {
        let mut appended = bone([1.0, 0.0, 0.0], -1);
        appended.flags = pmx::Bone::APPEND_ROTATE | pmx::Bone::APPEND_TRANSLATE;
        appended.append = Some((0, 0.5));
        let skeleton = Skeleton::new(&model(vec![
            bone([0.0, 0.0, 0.0], -1),
            appended,
            bone([2.0, 0.0, 0.0], 1),
        ]));
        let mut poses = vec![BonePose::default(); 3];
        poses[0].rotation = Quat::from_rotation_z(std::f32::consts::PI / 2.0);
        poses[0].translation = Vec3::new(0.0, 4.0, 0.0);
        let globals = skeleton.evaluate(&poses);
        // Half the translation, and half the turn: its child, 1 along X,
        // is turned 45°.
        assert!(place(&globals[1]).abs_diff_eq(Vec3::new(1.0, 2.0, 0.0), 1e-5));
        let along = 0.5_f32.sqrt();
        assert!(place(&globals[2]).abs_diff_eq(Vec3::new(1.0 + along, 2.0 + along, 0.0), 1e-5));
    }

    /// A leg hanging down from the origin: thigh, knee (bending about X
    /// only, and a little before the line from hip to ankle, as a model
    /// facing −Z has it), ankle, and an IK bone at the ankle that the
    /// ankle reaches.
    fn leg() -> Skeleton {
        let knee = pmx::IkLink {
            bone: 1,
            limits: Some(([-3.1, 0.0, 0.0], [-0.01, 0.0, 0.0])),
        };
        let mut ik = bone([0.0, -2.0, 0.0], -1);
        ik.flags = pmx::Bone::IK;
        ik.ik = Some(pmx::Ik {
            target: 2,
            iterations: 40,
            limit_angle: 2.0,
            links: vec![
                knee,
                pmx::IkLink {
                    bone: 0,
                    limits: None,
                },
            ],
        });
        Skeleton::new(&model(vec![
            bone([0.0, 0.0, 0.0], -1),
            bone([0.0, -1.0, -0.1], 0),
            bone([0.0, -2.0, 0.0], 1),
            ik,
        ]))
    }

    #[test]
    fn ik_brings_the_ankle_to_its_bone() {
        let skeleton = leg();
        // The foot lifted and brought forward, within the leg's reach.
        for offset in [
            Vec3::new(0.0, 0.5, 0.0),
            Vec3::new(0.3, 0.4, -0.5),
            Vec3::new(-0.2, 0.2, 0.6),
        ] {
            let mut poses = vec![BonePose::default(); 4];
            poses[3].translation = offset;
            let globals = skeleton.evaluate(&poses);
            let (ankle, goal) = (place(&globals[2]), place(&globals[3]));
            assert!(
                ankle.distance(goal) < 0.02,
                "{offset}: the ankle is at {ankle}, not {goal}"
            );
            // The segments keep their lengths.
            let thigh = place(&globals[1]).distance(place(&globals[0]));
            assert!((thigh - 1.005).abs() < 1e-3, "{thigh}");
        }
    }

    /// A root, and a bone above it deformed after the physics.
    fn after_physics_child() -> Skeleton {
        let mut child = bone([0.0, 1.0, 0.0], 0);
        child.flags = pmx::Bone::AFTER_PHYSICS;
        Skeleton::new(&model(vec![bone([0.0, 0.0, 0.0], -1), child]))
    }

    #[test]
    fn a_bone_deformed_after_the_physics_keeps_its_place_on_its_parent() {
        let skeleton = after_physics_child();
        let globals = skeleton.evaluate(&[]);
        assert_eq!(place(&globals[1]), Vec3::new(0.0, 1.0, 0.0));
        let mut poses = vec![BonePose::default(); 2];
        poses[1].translation = Vec3::new(0.5, 0.0, 0.0);
        assert_eq!(
            place(&skeleton.evaluate(&poses)[1]),
            Vec3::new(0.5, 1.0, 0.0)
        );
    }

    #[test]
    fn a_bone_deformed_after_the_physics_follows_where_the_physics_left_its_parent() {
        let skeleton = after_physics_child();
        let mut posed = skeleton.pose(&[], &[]);
        // The physics moved the root two along X.
        let mut globals = posed.globals();
        globals[0] = Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0));
        let finished = skeleton.finish(&mut posed, globals, &[]);
        assert_eq!(place(&finished[0]), Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(place(&finished[1]), Vec3::new(2.0, 1.0, 0.0));
    }

    #[test]
    fn ik_that_is_off_leaves_the_leg_as_the_motion_has_it() {
        let skeleton = leg();
        let mut poses = vec![BonePose::default(); 4];
        poses[3].translation = Vec3::new(0.0, 0.5, 0.0);
        poses[0].rotation = Quat::from_rotation_x(0.25);
        // The IK bone is the fourth.
        let off = skeleton.evaluate_with(&poses, &[false, false, false, true]);
        let thigh_only = {
            let mut poses = poses.clone();
            poses[3].translation = Vec3::ZERO;
            skeleton.evaluate_with(&poses, &[false, false, false, true])
        };
        // The ankle is where the thigh's own turn puts it, wherever the
        // IK bone is.
        assert_eq!(place(&off[2]), place(&thigh_only[2]));
        assert!(place(&off[2]).distance(place(&off[3])) > 0.1);
        // On, as without saying.
        assert_eq!(
            skeleton.evaluate_with(&poses, &[]),
            skeleton.evaluate(&poses)
        );
        let on = skeleton.evaluate(&poses);
        assert!(place(&on[2]).distance(place(&on[3])) < 0.02);
    }

    #[test]
    fn a_knee_bends_about_its_own_axis_only() {
        let skeleton = leg();
        let mut poses = vec![BonePose::default(); 4];
        poses[3].translation = Vec3::new(0.0, 0.6, 0.0);
        let globals = skeleton.evaluate(&poses);
        // The knee's turn relative to the thigh has no Y or Z part.
        let relative = globals[0].inverse() * globals[1];
        let (_, rotation, _) = relative.to_scale_rotation_translation();
        let (x, y, z) = rotation.to_euler(EulerRot::XYZ);
        assert!(y.abs() < 1e-3 && z.abs() < 1e-3, "{x} {y} {z}");
        assert!(x < -0.01, "the knee bends backwards: {x}");
    }

    #[test]
    fn decompose_gives_back_the_angles() {
        for angles in [
            Vec3::new(0.3, -0.4, 1.0),
            Vec3::new(-1.2, 0.1, 0.0),
            Vec3::new(0.0, 0.0, 2.5),
        ] {
            let matrix = Mat3::from_quat(Quat::from_euler(
                EulerRot::XYZ,
                angles.x,
                angles.y,
                angles.z,
            ));
            let found = decompose(matrix, angles);
            assert!(found.abs_diff_eq(angles, 1e-4), "{found} for {angles}");
        }
    }

    #[test]
    fn ik_numbers_a_file_should_not_hold_do_not_stop_the_solver() {
        let mut ik = bone([0.0, -2.0, 0.0], -1);
        ik.flags = pmx::Bone::IK;
        ik.ik = Some(pmx::Ik {
            target: 2,
            iterations: i32::MAX,
            limit_angle: f32::NAN,
            links: vec![
                // Limits the wrong way round, and one that is no number.
                pmx::IkLink {
                    bone: 1,
                    limits: Some(([0.5, 0.2, 0.0], [-0.5, -0.2, 0.0])),
                },
                pmx::IkLink {
                    bone: 0,
                    limits: Some(([f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0])),
                },
            ],
        });
        let skeleton = Skeleton::new(&model(vec![
            bone([0.0, 0.0, 0.0], -1),
            bone([0.0, -1.0, -0.1], 0),
            bone([0.0, -2.0, 0.0], 1),
            ik,
        ]));
        let mut poses = vec![BonePose::default(); 4];
        poses[3].translation = Vec3::new(0.2, 0.5, -0.3);
        let globals = skeleton.evaluate(&poses);
        assert!(globals.iter().all(|global| global.is_finite()));
    }

    #[test]
    fn a_bone_that_is_its_own_ancestor_has_no_parent() {
        let skeleton = Skeleton::new(&model(vec![bone([0.0; 3], 1), bone([1.0, 0.0, 0.0], 0)]));
        // It ends, and something is a root.
        let globals = skeleton.evaluate(&[]);
        assert_eq!(globals.len(), 2);
    }
}
