//! A model's rigid bodies and joints as a physics world, and how its
//! bones and bodies follow each other: a static body is carried by its
//! bone, and a dynamic body carries its bone.
//!
//! In MMD's own space and units, as the skeleton is.

use crate::physics::{BodyDesc, BodyId, BodyState, Contacts, Shape, SpringDesc, Transform, World};
use crate::pmx::{self, BodyMode, BodyShape};
use crate::skeleton::Skeleton;
use glam::{EulerRot, Mat4, Quat, Vec3};

/// A position and Euler angles as a PMX file gives them. MikuMikuDance
/// turns about Y, then X, then Z.
fn placed(position: [f32; 3], rotation: [f32; 3]) -> Mat4 {
    // Models are found with angles that are not numbers, which
    // MikuMikuDance reads as no turn.
    let rotation = rotation.map(|angle| if angle.is_finite() { angle } else { 0.0 });
    let turn = Quat::from_euler(EulerRot::YXZ, rotation[1], rotation[0], rotation[2]);
    Mat4::from_rotation_translation(turn, Vec3::from(position))
}

fn transform(matrix: &Mat4) -> Transform {
    let (_, rotation, translation) = matrix.to_scale_rotation_translation();
    Transform {
        position: translation.to_array(),
        rotation: rotation.normalize().to_array(),
    }
}

fn matrix(transform: &Transform) -> Mat4 {
    Mat4::from_rotation_translation(
        Quat::from_array(transform.rotation),
        Vec3::from(transform.position),
    )
}

struct Body {
    desc: BodyDesc,
    /// The bone it follows or carries.
    bone: Option<usize>,
    mode: BodyMode,
    /// The body in its bone's space, at rest, and back.
    from_bone: Mat4,
    to_bone: Mat4,
}

/// A model's physics: what its world is built from.
pub struct Rig {
    bodies: Vec<Body>,
    springs: Vec<SpringDesc>,
    /// For each bone, the dynamic body that carries it.
    carried: Vec<Option<usize>>,
    /// What could not be simulated, for the model's notices.
    pub skipped: Vec<String>,
}

impl Rig {
    pub fn new(model: &pmx::Model, skeleton: &Skeleton) -> Self {
        let mut skipped = Vec::new();
        // A body a world refuses is left out, and its joints with it.
        let mut probe = World::new();
        let mut kept: Vec<Option<BodyId>> = Vec::with_capacity(model.rigid_bodies.len());
        let mut bodies = Vec::new();
        for (index, body) in model.rigid_bodies.iter().enumerate() {
            let bone = usize::try_from(body.bone)
                .ok()
                .filter(|bone| *bone < skeleton.len());
            let rest = placed(body.position, body.rotation);
            let bone_rest = bone.map_or(Mat4::IDENTITY, |bone| {
                Mat4::from_translation(skeleton.rest(bone))
            });
            // A dynamic body without mass cannot fall: it follows its bone.
            let weightless = !(body.mass.is_finite() && body.mass > 0.0);
            let mode = if weightless {
                BodyMode::Static
            } else {
                body.mode
            };
            let desc = BodyDesc {
                shape: match body.shape {
                    BodyShape::Sphere => Shape::Sphere {
                        radius: body.size[0],
                    },
                    BodyShape::Box => Shape::Box { half: body.size },
                    BodyShape::Capsule => Shape::Capsule {
                        radius: body.size[0],
                        height: body.size[1],
                    },
                },
                mass: body.mass,
                transform: transform(&rest),
                group: 1_u16 << (body.group & 15),
                mask: body.mask,
                linear_damping: body.linear_damping,
                angular_damping: body.angular_damping,
                restitution: body.restitution,
                friction: body.friction,
                kinematic: mode == BodyMode::Static,
            };
            match probe.add_body(&desc) {
                Ok(id) => {
                    kept.push(Some(id));
                    bodies.push(Body {
                        desc,
                        bone,
                        mode,
                        from_bone: bone_rest.inverse() * rest,
                        to_bone: rest.inverse() * bone_rest,
                    });
                }
                Err(error) => {
                    kept.push(None);
                    skipped.push(format!("rigid body {index} ({}): {error}", body.name));
                }
            }
        }
        let mut springs = Vec::new();
        for (index, joint) in model.joints.iter().enumerate() {
            let body = |body: i32| {
                usize::try_from(body)
                    .ok()
                    .and_then(|body| kept.get(body).copied().flatten())
            };
            let (Some(a), Some(b)) = (body(joint.a), body(joint.b)) else {
                skipped.push(format!(
                    "joint {index} ({}): a body it ties is missing",
                    joint.name
                ));
                continue;
            };
            let spring = SpringDesc {
                a,
                b,
                frame: transform(&placed(joint.position, joint.rotation)),
                linear_lower: joint.linear_lower,
                linear_upper: joint.linear_upper,
                angular_lower: joint.angular_lower,
                angular_upper: joint.angular_upper,
                linear_stiffness: joint.linear_spring,
                angular_stiffness: joint.angular_spring,
            };
            match probe.add_spring(&spring) {
                Ok(()) => springs.push(spring),
                Err(error) => skipped.push(format!("joint {index} ({}): {error}", joint.name)),
            }
        }
        let mut carried = vec![None; skeleton.len()];
        for (index, body) in bodies.iter().enumerate() {
            if let (Some(bone), false) = (body.bone, body.mode == BodyMode::Static)
                && carried[bone].is_none()
            {
                carried[bone] = Some(index);
            }
        }
        Self {
            bodies,
            springs,
            carried,
            skipped,
        }
    }

    /// Whether the model has anything to simulate.
    pub fn is_empty(&self) -> bool {
        !self.bodies.iter().any(|body| body.mode != BodyMode::Static)
    }

    /// The world with every body where the bones' transforms `globals`
    /// carry it, at rest: the joints are tied where the model has them at
    /// rest, and the bodies then set to the pose.
    pub fn build(&self, globals: &[Mat4]) -> World {
        let mut world = World::new();
        for body in &self.bodies {
            world
                .add_body(&body.desc)
                .expect("checked when the rig was made");
        }
        for spring in &self.springs {
            world
                .add_spring(spring)
                .expect("checked when the rig was made");
        }
        let states: Vec<BodyState> = self
            .bodies
            .iter()
            .map(|body| BodyState::resting(&self.follow(body, globals)))
            .collect();
        // `follow` gives finite states of these bodies, which a world
        // takes; were it ever to refuse, the bodies stay at rest.
        let _ = world.restore(&states, &Contacts::default());
        world
    }

    /// Where `body` is when it follows its bone at `globals`: where it
    /// is at rest, should a motion's numbers leave the bone nowhere.
    fn follow(&self, body: &Body, globals: &[Mat4]) -> Transform {
        let followed = body
            .bone
            .and_then(|bone| globals.get(bone))
            .map(|global| *global * body.from_bone)
            .filter(Mat4::is_finite)
            .map(|global| transform(&global));
        match followed {
            Some(Transform { position, rotation })
                if position
                    .iter()
                    .chain(&rotation)
                    .all(|value| value.is_finite()) =>
            {
                Transform { position, rotation }
            }
            _ => body.desc.transform,
        }
    }

    /// Moves the bodies that follow their bones to where `globals` has
    /// them, before a step.
    pub fn drive(&self, world: &mut World, globals: &[Mat4]) {
        for (index, body) in self.bodies.iter().enumerate() {
            if body.mode == BodyMode::Static && body.bone.is_some() {
                world.set_kinematic_transform(BodyId(index as u32), &self.follow(body, globals));
            }
        }
    }

    /// The bones' transforms at a frame, with the bones dynamic bodies
    /// carry taken from `world`.
    ///
    /// `stepped` is what the motion alone gives the bones at the time the
    /// world was last stepped to, and `now` at the frame's time. A carried
    /// bone keeps the place it had relative to its parent at the step, so
    /// that hair stays on a head that has moved since; a bone below it
    /// keeps its own place relative to it.
    pub fn carry(
        &self,
        skeleton: &Skeleton,
        world: &World,
        stepped: &[Mat4],
        now: &[Mat4],
    ) -> Vec<Mat4> {
        let mut at_step = stepped.to_vec();
        let mut at_frame = now.to_vec();
        for bone in skeleton.parents_first() {
            let parent = skeleton.parent(bone);
            let above = |globals: &[Mat4]| parent.map_or(Mat4::IDENTITY, |parent| globals[parent]);
            let (old_step, old_frame) = (above(stepped), above(now));
            let (new_step, new_frame) = (above(&at_step), above(&at_frame));
            // Where the motion alone puts the bone under its parent's new
            // place.
            let moved_step = new_step * old_step.inverse() * stepped[bone];
            match self.carried[bone] {
                Some(body) => {
                    let mut global =
                        matrix(&world.transform(BodyId(body as u32))) * self.bodies[body].to_bone;
                    if self.bodies[body].mode == BodyMode::DynamicWithBone {
                        // The body turns the bone; the bone keeps its place.
                        global.w_axis = moved_step.w_axis;
                    }
                    if !global.is_finite() {
                        global = moved_step;
                    }
                    at_step[bone] = global;
                    at_frame[bone] = new_frame * new_step.inverse() * global;
                }
                None => {
                    at_step[bone] = moved_step;
                    at_frame[bone] = new_frame * old_frame.inverse() * now[bone];
                }
            }
        }
        at_frame
    }
}
