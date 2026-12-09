//! Fixed steps with checkpoints, so that the world at any step is the
//! same whatever steps were asked for before, in this process or another.
//!
//! Bullet keeps more between steps than the bodies' states: contact
//! points with the impulses it warm-starts from, the broadphase's pairs
//! and its tree. None of that can be read and set exactly. So every
//! `CHECKPOINT_STEPS` steps, in every run, the world is thrown away and
//! built again from its description with the bodies' states set: a run
//! that never stops and a run resumed from a checkpoint are then the
//! same computation.

use super::world::{BodyState, Contacts, STATE_FLOATS, World};
use std::collections::BTreeMap;

/// How many steps lie between two rebuilds of the world, and so between
/// two checkpoints.
pub const CHECKPOINT_STEPS: u32 = 30;

/// Every body's state at a step that is a multiple of `CHECKPOINT_STEPS`,
/// as it was read from the world the steps before it ran in.
#[derive(Clone, Debug, PartialEq)]
pub struct Checkpoint {
    pub step: u32,
    pub bodies: Vec<BodyState>,
    /// The contact points then.
    pub contacts: Contacts,
}

impl Checkpoint {
    /// The step, the body count, and the contacts' length as
    /// little-endian `u32`s, then every body's floats, little-endian, and
    /// the contacts' bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let floats = self.bodies.len() * STATE_FLOATS;
        let mut bytes = Vec::with_capacity(12 + floats * 4 + self.contacts.0.len());
        bytes.extend_from_slice(&self.step.to_le_bytes());
        bytes.extend_from_slice(&(self.bodies.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(self.contacts.0.len() as u32).to_le_bytes());
        for value in self.bodies.iter().flat_map(|body| body.0) {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&self.contacts.0);
        bytes
    }

    /// `None` for bytes `to_bytes` did not write.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (head, rest) = bytes.split_at_checked(12)?;
        let number = |at: usize| Some(u32::from_le_bytes(head[at..at + 4].try_into().ok()?));
        let (step, bodies, contacts) = (number(0)?, number(4)? as usize, number(8)? as usize);
        let body_bytes = bodies.checked_mul(STATE_FLOATS * 4)?;
        if rest.len() != body_bytes.checked_add(contacts)? {
            return None;
        }
        let (bodies, contacts) = rest.split_at(body_bytes);
        let bodies = bodies
            .as_chunks::<{ STATE_FLOATS * 4 }>()
            .0
            .iter()
            .map(|body| {
                let mut state = [0.0; STATE_FLOATS];
                for (value, bytes) in state.iter_mut().zip(body.as_chunks::<4>().0) {
                    *value = f32::from_le_bytes(*bytes);
                }
                BodyState(state)
            })
            .collect();
        Some(Self {
            step,
            bodies,
            contacts: Contacts(contacts.to_vec()),
        })
    }
}

/// A world stepped from its rest state, `seconds` at a time.
///
/// `build` makes the world at rest, the same bodies and joints in the
/// same order every time. `drive` moves its kinematic bodies before a
/// step, given the step about to be taken (from 0); it reads nothing but
/// the step.
pub struct Stepper<B, D> {
    build: B,
    drive: D,
    seconds: f32,
    world: World,
    /// How many steps `world` has taken from rest.
    step: u32,
    checkpoints: BTreeMap<u32, Checkpoint>,
}

impl<B: Fn() -> World, D: Fn(&mut World, u32)> Stepper<B, D> {
    pub fn new(build: B, drive: D, seconds: f32) -> Self {
        let world = build();
        Self {
            build,
            drive,
            seconds,
            world,
            step: 0,
            checkpoints: BTreeMap::new(),
        }
    }

    /// A stepper that knows `checkpoint`, as one that ran to it would.
    pub fn resumed(build: B, drive: D, seconds: f32, checkpoint: Checkpoint) -> Self {
        let mut stepper = Self::new(build, drive, seconds);
        stepper.checkpoints.insert(checkpoint.step, checkpoint);
        stepper
    }

    /// The checkpoints made so far, by step.
    pub fn checkpoints(&self) -> &BTreeMap<u32, Checkpoint> {
        &self.checkpoints
    }

    /// How many steps the world has taken.
    pub fn step(&self) -> u32 {
        self.step
    }

    /// The world after `step` steps: stepped on from where it is, or
    /// first set back to the last checkpoint at or before `step` when it
    /// is past it.
    pub fn run_to(&mut self, step: u32) -> &World {
        let from = self
            .checkpoints
            .range(..=step)
            .next_back()
            .map(|(at, _)| *at)
            .unwrap_or(0);
        // Back, or forward past a checkpoint nearer the step than the
        // world is: start from the checkpoint.
        if step < self.step || from > self.step {
            self.world = (self.build)();
            if let Some(checkpoint) = self.checkpoints.get(&from) {
                if self
                    .world
                    .restore(&checkpoint.bodies, &checkpoint.contacts)
                    .is_err()
                {
                    self.world = (self.build)();
                }
            }
            self.step = from;
        }
        while self.step < step {
            (self.drive)(&mut self.world, self.step);
            self.world.step(self.seconds);
            self.step += 1;
            if self.step.is_multiple_of(CHECKPOINT_STEPS) {
                // The boundary: the same rebuild whether the run goes on
                // from here or another starts here.
                let (bodies, contacts) = (self.world.state(), self.world.contacts());
                self.world = (self.build)();
                // A world whose numbers have left the finite (a model's
                // physics can blow up) starts again from its first pose
                // here, in every run alike.
                if self.world.restore(&bodies, &contacts).is_err() {
                    self.world = (self.build)();
                }
                self.checkpoints.insert(
                    self.step,
                    Checkpoint {
                        step: self.step,
                        bodies,
                        contacts,
                    },
                );
            }
        }
        &self.world
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checkpoint_round_trips_through_bytes() {
        let mut state = [0.0; STATE_FLOATS];
        for (index, value) in state.iter_mut().enumerate() {
            *value = index as f32 * 0.37 - 3.0;
        }
        state[5] = f32::MIN_POSITIVE;
        let checkpoint = Checkpoint {
            step: 90,
            bodies: vec![BodyState(state), BodyState([1.5; STATE_FLOATS])],
            contacts: Contacts(vec![7, 0, 255, 3]),
        };
        let bytes = checkpoint.to_bytes();
        assert_eq!(Checkpoint::from_bytes(&bytes), Some(checkpoint));
        assert_eq!(Checkpoint::from_bytes(&bytes[..bytes.len() - 1]), None);
        assert_eq!(Checkpoint::from_bytes(&[0; 7]), None);
        // A count the bytes do not hold.
        let mut lying = bytes.clone();
        lying[8] = 9;
        assert_eq!(Checkpoint::from_bytes(&lying), None);
    }
}
