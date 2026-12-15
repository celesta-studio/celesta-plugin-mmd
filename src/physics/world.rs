//! A Bullet world of rigid bodies and spring joints, set up as
//! MikuMikuDance's compatible players set theirs up, in MMD's units.
//!
//! Everything given to Bullet is checked here first: Bullet asserts, or
//! silently computes nonsense, on a size, mass, or number it does not
//! expect.

use super::ffi;
use std::fmt;

/// How many floats a body's state is.
pub const STATE_FLOATS: usize = ffi::STATE_FLOATS;

/// A position and a rotation (a quaternion: x, y, z, w).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
}

impl Transform {
    pub const IDENTITY: Self = Self {
        position: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
    };

    /// At `position`, not turned.
    pub fn at(position: [f32; 3]) -> Self {
        Self {
            position,
            ..Self::IDENTITY
        }
    }

    fn floats(&self) -> [f32; 7] {
        let [x, y, z] = self.position;
        let [qx, qy, qz, qw] = self.rotation;
        [x, y, z, qx, qy, qz, qw]
    }

    /// Why Bullet cannot take it, if it cannot.
    fn invalid(&self) -> Option<&'static str> {
        let finite = self.floats().iter().all(|value| value.is_finite());
        let length: f32 = self.rotation.iter().map(|value| value * value).sum();
        if !finite {
            Some("a transform that is not finite")
        } else if (length - 1.0).abs() > 1e-3 {
            Some("a rotation that is not a unit quaternion")
        } else {
            None
        }
    }
}

/// A body's collision shape, about its own origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Sphere {
        radius: f32,
    },
    Box {
        half: [f32; 3],
    },
    /// Along the body's Y: `height` is the cylinder's, without the caps.
    Capsule {
        radius: f32,
        height: f32,
    },
}

/// A rigid body to add.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyDesc {
    pub shape: Shape,
    /// Above 0 for a dynamic body; not read for a kinematic one.
    pub mass: f32,
    pub transform: Transform,
    /// Bullet's collision filter: the body is in `group` and collides with
    /// the groups of `mask`.
    pub group: u16,
    pub mask: u16,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub restitution: f32,
    pub friction: f32,
    /// Moved by `set_kinematic_transform` and not by the world.
    pub kinematic: bool,
}

/// The body added `0`-th, first, and so on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BodyId(pub u32);

/// A six-degree-of-freedom spring joint to add, between two bodies where
/// they are now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringDesc {
    pub a: BodyId,
    pub b: BodyId,
    /// The joint's frame in the world.
    pub frame: Transform,
    pub linear_lower: [f32; 3],
    pub linear_upper: [f32; 3],
    pub angular_lower: [f32; 3],
    pub angular_upper: [f32; 3],
    /// An axis with 0 has no spring.
    pub linear_stiffness: [f32; 3],
    pub angular_stiffness: [f32; 3],
}

/// Everything of a body that the next step reads: where it is and how it
/// moves, as the floats Bullet holds them in. Setting a body's state to
/// one read from another world of the same bodies continues that world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyState(pub [f32; STATE_FLOATS]);

impl BodyState {
    /// At `transform`, not moving.
    pub fn resting(transform: &Transform) -> Self {
        let mut floats = [0.0; STATE_FLOATS];
        let at = transform.floats();
        floats[..7].copy_from_slice(&at);
        floats[7..14].copy_from_slice(&at);
        Self(floats)
    }

    pub fn transform(&self) -> Transform {
        let f = &self.0;
        Transform {
            position: [f[0], f[1], f[2]],
            rotation: [f[3], f[4], f[5], f[6]],
        }
    }

    /// The state's floats as bytes, in the machine's order: what two runs
    /// are compared by.
    pub fn bytes(&self) -> [u8; STATE_FLOATS * 4] {
        let mut bytes = [0; STATE_FLOATS * 4];
        for (chunk, value) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(&self.0) {
            *chunk = value.to_ne_bytes();
        }
        bytes
    }
}

/// A world's contact points, with the impulses the solver last applied at
/// each, which the next step starts from: Bullet's own records, as bytes
/// only a world built by the same program reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contacts(pub Vec<u8>);

/// Why a body or joint was not added.
#[derive(Clone, Debug, PartialEq)]
pub struct PhysicsError(pub String);

impl fmt::Display for PhysicsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PhysicsError {}

fn refuse<T>(what: impl Into<String>) -> Result<T, PhysicsError> {
    Err(PhysicsError(what.into()))
}

fn finite(values: &[f32]) -> bool {
    values.iter().all(|value| value.is_finite())
}

/// A Bullet world under MMD's gravity, (0, −98, 0).
pub struct World {
    raw: *mut ffi::CmmdWorld,
    bodies: u32,
}

// SAFETY: the world owns everything it points to and shares nothing; it
// is used from one thread at a time.
unsafe impl Send for World {}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl World {
    pub fn new() -> Self {
        // SAFETY: allocates a world, freed in `drop`.
        let raw = unsafe { ffi::cmmd_world_new() };
        assert!(!raw.is_null(), "Bullet made no world");
        Self { raw, bodies: 0 }
    }

    /// How many bodies were added.
    pub fn bodies(&self) -> u32 {
        self.bodies
    }

    pub fn add_body(&mut self, body: &BodyDesc) -> Result<BodyId, PhysicsError> {
        let (shape, size) = match body.shape {
            Shape::Sphere { radius } => (0, [radius, 0.0, 0.0]),
            Shape::Box { half } => (1, half),
            Shape::Capsule { radius, height } => (2, [radius, height, 0.0]),
        };
        let used = match body.shape {
            Shape::Sphere { .. } => &size[..1],
            Shape::Box { .. } => &size[..],
            Shape::Capsule { .. } => &size[..2],
        };
        // A capsule's height may be 0: it is then a sphere.
        let positive = match body.shape {
            Shape::Capsule { radius, height } => radius > 0.0 && height >= 0.0,
            _ => used.iter().all(|value| *value > 0.0),
        };
        if !finite(used) || !positive {
            return refuse(format!("a body's shape {:?} has no size", body.shape));
        }
        if !body.kinematic && !(body.mass.is_finite() && body.mass > 0.0) {
            return refuse(format!("a dynamic body's mass is {}", body.mass));
        }
        if let Some(what) = body.transform.invalid() {
            return refuse(format!("a body has {what}"));
        }
        let numbers = [
            body.linear_damping,
            body.angular_damping,
            body.restitution,
            body.friction,
        ];
        if !finite(&numbers) || numbers.iter().any(|value| *value < 0.0) {
            return refuse("a body's damping, restitution, or friction is negative or not finite");
        }
        let transform = body.transform.floats();
        // SAFETY: the world is alive; the arrays are three and seven
        // floats, which the call reads before it returns.
        unsafe {
            ffi::cmmd_world_add_body(
                self.raw,
                shape,
                size.as_ptr(),
                body.mass,
                transform.as_ptr(),
                i32::from(body.group),
                i32::from(body.mask),
                body.linear_damping,
                body.angular_damping,
                body.restitution,
                body.friction,
                i32::from(body.kinematic),
            );
        }
        self.bodies += 1;
        Ok(BodyId(self.bodies - 1))
    }

    pub fn add_spring(&mut self, joint: &SpringDesc) -> Result<(), PhysicsError> {
        if joint.a.0 >= self.bodies || joint.b.0 >= self.bodies {
            return refuse(format!(
                "a joint between bodies {} and {}, of {}",
                joint.a.0, joint.b.0, self.bodies
            ));
        }
        if joint.a == joint.b {
            return refuse(format!("a joint from body {} to itself", joint.a.0));
        }
        if let Some(what) = joint.frame.invalid() {
            return refuse(format!("a joint has {what}"));
        }
        let limits: Vec<f32> = [
            joint.linear_lower,
            joint.linear_upper,
            joint.angular_lower,
            joint.angular_upper,
        ]
        .concat();
        let stiffness = [joint.linear_stiffness, joint.angular_stiffness].concat();
        if !finite(&limits) || !finite(&stiffness) {
            return refuse("a joint's limits or stiffness are not finite");
        }
        let frame = joint.frame.floats();
        // SAFETY: both bodies exist; the arrays are 7, 12, and 6 floats.
        unsafe {
            ffi::cmmd_world_add_spring(
                self.raw,
                joint.a.0 as i32,
                joint.b.0 as i32,
                frame.as_ptr(),
                limits.as_ptr(),
                stiffness.as_ptr(),
            );
        }
        Ok(())
    }

    /// Puts a kinematic body where its bone is. The next step takes its
    /// velocity from where it was at the step before.
    pub fn set_kinematic_transform(&mut self, body: BodyId, transform: &Transform) {
        assert!(body.0 < self.bodies, "body {} of {}", body.0, self.bodies);
        // A transform Bullet cannot take leaves the body where it is.
        if transform.invalid().is_some() {
            return;
        }
        let transform = transform.floats();
        // SAFETY: the body exists; seven floats.
        unsafe { ffi::cmmd_world_set_kinematic(self.raw, body.0 as i32, transform.as_ptr()) }
    }

    /// Exactly one step of `seconds`.
    pub fn step(&mut self, seconds: f32) {
        assert!(
            seconds.is_finite() && seconds > 0.0,
            "a step of {seconds} s"
        );
        // SAFETY: the world is alive.
        unsafe { ffi::cmmd_world_step(self.raw, seconds) }
    }

    pub fn body_state(&self, body: BodyId) -> BodyState {
        assert!(body.0 < self.bodies, "body {} of {}", body.0, self.bodies);
        let mut state = [0.0; STATE_FLOATS];
        // SAFETY: the body exists; the array is `CMMD_STATE_FLOATS` long.
        unsafe { ffi::cmmd_world_get_state(self.raw, body.0 as i32, state.as_mut_ptr()) }
        BodyState(state)
    }

    pub fn transform(&self, body: BodyId) -> Transform {
        self.body_state(body).transform()
    }

    /// Every body's state, in the order they were added.
    pub fn state(&self) -> Vec<BodyState> {
        (0..self.bodies)
            .map(|body| self.body_state(BodyId(body)))
            .collect()
    }

    /// Every contact point, ordered by its two bodies.
    pub fn contacts(&self) -> Contacts {
        // SAFETY: nothing is written with no capacity.
        let bytes = unsafe { ffi::cmmd_world_contacts(self.raw, std::ptr::null_mut(), 0) };
        let mut contacts = vec![0; bytes as usize];
        // SAFETY: there is room for `bytes`; the world has not changed in
        // between.
        unsafe { ffi::cmmd_world_contacts(self.raw, contacts.as_mut_ptr(), bytes) };
        Contacts(contacts)
    }

    /// Sets every body's state and the contact points between them, to
    /// continue a world of the same bodies from where `state` and
    /// `contacts` were read. For a world just built: what Bullet keeps
    /// beside these (its pairs and their order) is as a new world's.
    pub fn restore(
        &mut self,
        state: &[BodyState],
        contacts: &Contacts,
    ) -> Result<(), PhysicsError> {
        if state.len() != self.bodies as usize {
            return refuse(format!(
                "a state of {} bodies for a world of {}",
                state.len(),
                self.bodies
            ));
        }
        if let Some(body) = state.iter().position(|state| !finite(&state.0)) {
            return refuse(format!("body {body}'s state is not finite"));
        }
        for (body, state) in state.iter().enumerate() {
            // SAFETY: the body exists; the array is `CMMD_STATE_FLOATS` long.
            unsafe { ffi::cmmd_world_set_state(self.raw, body as i32, state.0.as_ptr()) }
        }
        // SAFETY: the call reads `contacts.0.len()` bytes, and checks the
        // bodies they name.
        let set = unsafe {
            ffi::cmmd_world_set_contacts(self.raw, contacts.0.as_ptr(), contacts.0.len() as i32)
        };
        if set == 0 {
            return refuse("contacts of another world");
        }
        Ok(())
    }
}

impl Drop for World {
    fn drop(&mut self) {
        // SAFETY: made by `cmmd_world_new`, freed once.
        unsafe { ffi::cmmd_world_free(self.raw) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ball(position: [f32; 3]) -> BodyDesc {
        BodyDesc {
            shape: Shape::Sphere { radius: 0.5 },
            mass: 1.0,
            transform: Transform::at(position),
            group: 1,
            mask: 0xffff,
            linear_damping: 0.0,
            angular_damping: 0.0,
            restitution: 0.0,
            friction: 0.5,
            kinematic: false,
        }
    }

    fn free_spring(a: BodyId, b: BodyId, frame: Transform) -> SpringDesc {
        SpringDesc {
            a,
            b,
            frame,
            linear_lower: [0.0; 3],
            linear_upper: [0.0; 3],
            angular_lower: [-0.5; 3],
            angular_upper: [0.5; 3],
            linear_stiffness: [0.0; 3],
            angular_stiffness: [10.0; 3],
        }
    }

    #[test]
    fn a_body_falls_under_gravity() {
        let mut world = World::new();
        let body = world.add_body(&ball([0.0, 100.0, 0.0])).unwrap();
        for _ in 0..60 {
            world.step(1.0 / 60.0);
        }
        // ½ · 98 · 1² is 49, and a little more by the steps' sum.
        let fallen = 100.0 - world.transform(body).position[1];
        assert!((fallen - 49.0).abs() < 49.0 * 0.05, "fell {fallen}");
    }

    #[test]
    fn a_chain_hangs_from_a_kinematic_body() {
        let mut world = World::new();
        let anchor = world
            .add_body(&BodyDesc {
                kinematic: true,
                ..ball([0.0, 10.0, 0.0])
            })
            .unwrap();
        let mut above = anchor;
        let mut links = Vec::new();
        for link in 1..=3 {
            let y = 10.0 - 2.0 * link as f32;
            let body = world.add_body(&ball([0.0, y, 0.0])).unwrap();
            world
                .add_spring(&free_spring(
                    above,
                    body,
                    Transform::at([0.0, y + 1.0, 0.0]),
                ))
                .unwrap();
            links.push(body);
            above = body;
        }
        for _ in 0..240 {
            world.step(1.0 / 60.0);
        }
        // The anchor has not moved, and the chain has not fallen away.
        assert_eq!(world.transform(anchor).position, [0.0, 10.0, 0.0]);
        let last = world.transform(links[2]).position;
        assert!(
            last[1] > 2.0 && last[1] < 6.0,
            "the last link is at {last:?}"
        );
        assert!(last[0].abs() < 0.5 && last[2].abs() < 0.5, "{last:?}");
    }

    #[test]
    fn bad_descriptions_are_refused() {
        let mut world = World::new();
        let refused = |world: &mut World, body: BodyDesc| world.add_body(&body).unwrap_err().0;
        let zero = BodyDesc {
            shape: Shape::Sphere { radius: 0.0 },
            ..ball([0.0; 3])
        };
        assert!(refused(&mut world, zero).contains("no size"));
        let flat = BodyDesc {
            shape: Shape::Box {
                half: [1.0, f32::NAN, 1.0],
            },
            ..ball([0.0; 3])
        };
        assert!(refused(&mut world, flat).contains("no size"));
        let massless = BodyDesc {
            mass: 0.0,
            ..ball([0.0; 3])
        };
        assert!(refused(&mut world, massless).contains("mass is 0"));
        let nowhere = ball([f32::INFINITY, 0.0, 0.0]);
        assert!(refused(&mut world, nowhere).contains("not finite"));
        let unturned = BodyDesc {
            transform: Transform {
                position: [0.0; 3],
                rotation: [0.0; 4],
            },
            ..ball([0.0; 3])
        };
        assert!(refused(&mut world, unturned).contains("unit quaternion"));
        assert_eq!(world.bodies(), 0);
        // A kinematic body needs no mass.
        let held = BodyDesc {
            kinematic: true,
            mass: 0.0,
            ..ball([0.0; 3])
        };
        let a = world.add_body(&held).unwrap();
        let b = world.add_body(&ball([0.0, -2.0, 0.0])).unwrap();
        let joint = free_spring(a, b, Transform::IDENTITY);
        let error = world.add_spring(&free_spring(a, a, Transform::IDENTITY));
        assert!(error.unwrap_err().0.contains("to itself"));
        let error = world.add_spring(&free_spring(a, BodyId(9), Transform::IDENTITY));
        assert!(error.unwrap_err().0.contains("of 2"));
        let error = world.add_spring(&SpringDesc {
            angular_stiffness: [f32::NAN; 3],
            ..joint
        });
        assert!(error.unwrap_err().0.contains("not finite"));
        world.add_spring(&joint).unwrap();
    }

    #[test]
    fn collision_groups_are_respected() {
        // A ball dropped on a kinematic floor rests on it when their
        // groups meet, and falls through when they do not.
        let rest = |mask: u16| {
            let mut world = World::new();
            world
                .add_body(&BodyDesc {
                    shape: Shape::Box {
                        half: [10.0, 0.5, 10.0],
                    },
                    kinematic: true,
                    group: 2,
                    ..ball([0.0; 3])
                })
                .unwrap();
            let body = world
                .add_body(&BodyDesc {
                    mask,
                    ..ball([0.0, 3.0, 0.0])
                })
                .unwrap();
            for _ in 0..120 {
                world.step(1.0 / 60.0);
            }
            world.transform(body).position[1]
        };
        let resting = rest(0xffff);
        assert!((resting - 1.0).abs() < 0.2, "rests at {resting}");
        assert!(rest(!2) < -50.0);
    }

    #[test]
    fn a_restored_world_continues_as_the_one_it_was_read_from() {
        let build = || {
            let mut world = World::new();
            let anchor = world
                .add_body(&BodyDesc {
                    kinematic: true,
                    ..ball([0.0, 10.0, 0.0])
                })
                .unwrap();
            let body = world.add_body(&ball([0.0, 8.0, 0.0])).unwrap();
            world
                .add_spring(&free_spring(anchor, body, Transform::at([0.0, 9.0, 0.0])))
                .unwrap();
            world
        };
        let mut first = build();
        for step in 0..40 {
            first.set_kinematic_transform(
                BodyId(0),
                &Transform::at([step as f32 * 0.05, 10.0, 0.0]),
            );
            first.step(1.0 / 60.0);
        }
        let mut second = build();
        second.restore(&first.state(), &first.contacts()).unwrap();
        assert_eq!(second.state(), first.state());
    }
}
