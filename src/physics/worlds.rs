//! Worlds the physics spikes and tests run on, built from numbers alone:
//! no model is read. Each has `build`, which makes it at rest, and
//! `drive`, which moves its kinematic bodies for a step.
//!
//! They are shaped like what MMD models carry: chains of capsules on
//! spring joints under a moving head (hair), a ring of chains tied to
//! their neighbours around moving legs (a skirt), and bodies resting on
//! each other (contacts at every step).

use super::world::{BodyDesc, BodyId, Shape, SpringDesc, Transform, World};
use std::f32::consts::TAU;

/// The collision groups of the worlds' bodies.
const ANCHOR: u16 = 1;
const CHAIN: u16 = 2;

fn body(shape: Shape, position: [f32; 3], kinematic: bool, group: u16, mask: u16) -> BodyDesc {
    BodyDesc {
        shape,
        mass: 0.3,
        transform: Transform::at(position),
        group,
        mask,
        linear_damping: 0.5,
        angular_damping: 0.5,
        restitution: 0.0,
        friction: 0.5,
        kinematic,
    }
}

fn spring(a: BodyId, b: BodyId, at: [f32; 3], angle: f32, stiffness: f32) -> SpringDesc {
    SpringDesc {
        a,
        b,
        frame: Transform::at(at),
        linear_lower: [0.0; 3],
        linear_upper: [0.0; 3],
        angular_lower: [-angle; 3],
        angular_upper: [angle; 3],
        linear_stiffness: [0.0; 3],
        angular_stiffness: [stiffness; 3],
    }
}

/// A rotation of `angle` radians about X.
fn about_x(angle: f32) -> [f32; 4] {
    let (sin, cos) = (angle / 2.0).sin_cos();
    [sin, 0.0, 0.0, cos]
}

/// `chains` chains of `links` capsules each, hanging from points on a
/// circle of `radius` about (0, `top`, 0), the first of each tied to
/// `anchor`. With `tied`, neighbours in the ring are tied link by link.
/// The chains collide with anchors and not with each other.
fn chains(
    world: &mut World,
    anchor: BodyId,
    chains: usize,
    links: usize,
    radius: f32,
    top: f32,
    tied: bool,
) {
    let mut ring: Vec<Vec<(BodyId, [f32; 3])>> = Vec::with_capacity(chains);
    for chain in 0..chains {
        let angle = chain as f32 / chains as f32 * TAU;
        let (x, z) = (radius * angle.cos(), radius * angle.sin());
        let mut above = anchor;
        let mut made = Vec::with_capacity(links);
        for link in 0..links {
            // A link is 1 long: its centre half a unit below its top.
            let y = top - 0.5 - link as f32;
            let capsule = Shape::Capsule {
                radius: 0.2,
                height: 0.6,
            };
            let id = world
                .add_body(&body(capsule, [x, y, z], false, CHAIN, ANCHOR))
                .expect("a link");
            world
                .add_spring(&spring(above, id, [x, y + 0.5, z], 0.4, 40.0))
                .expect("a joint");
            made.push((id, [x, y, z]));
            above = id;
        }
        ring.push(made);
    }
    if tied {
        for chain in 0..chains {
            let next = (chain + 1) % chains;
            for (&(a, at_a), &(b, at_b)) in ring[chain].iter().zip(&ring[next]) {
                let middle = [
                    (at_a[0] + at_b[0]) / 2.0,
                    (at_a[1] + at_b[1]) / 2.0,
                    (at_a[2] + at_b[2]) / 2.0,
                ];
                let mut tie = spring(a, b, middle, 0.6, 10.0);
                // Neighbours may part a little.
                tie.linear_lower = [-0.1; 3];
                tie.linear_upper = [0.1; 3];
                tie.linear_stiffness = [20.0; 3];
                world.add_spring(&tie).expect("a tie");
            }
        }
    }
}

/// A world by name: `hair`, `skirt`, `pile`, `rest`, or `heavy`.
pub fn build(name: &str) -> World {
    let mut world = World::new();
    match name {
        // 8 chains of 12 under a head.
        "hair" => {
            let head = Shape::Sphere { radius: 1.0 };
            let head = world
                .add_body(&body(head, [0.0, 20.0, 0.0], true, ANCHOR, 0xffff))
                .expect("a head");
            chains(&mut world, head, 8, 12, 1.0, 20.0, false);
        }
        // A ring of 16 chains of 6 tied to their neighbours, about two
        // legs.
        "skirt" => {
            let hips = Shape::Box {
                half: [1.5, 0.3, 1.5],
            };
            let hips = world
                .add_body(&body(hips, [0.0, 10.0, 0.0], true, ANCHOR, 0xffff))
                .expect("hips");
            for side in [-0.6, 0.6] {
                let leg = Shape::Capsule {
                    radius: 0.5,
                    height: 5.0,
                };
                world
                    .add_body(&body(leg, [side, 6.5, 0.0], true, ANCHOR, 0xffff))
                    .expect("a leg");
            }
            chains(&mut world, hips, 16, 6, 1.6, 10.0, true);
        }
        // Two columns of five boxes on a floor.
        "pile" => {
            let floor = Shape::Box {
                half: [10.0, 0.5, 10.0],
            };
            world
                .add_body(&body(floor, [0.0; 3], true, ANCHOR, 0xffff))
                .expect("a floor");
            for column in [-1.5, 1.5] {
                for level in 0..5 {
                    let cube = Shape::Box { half: [0.5; 3] };
                    let y = 1.0 + level as f32 * 1.0;
                    world
                        .add_body(&body(cube, [column, y, 0.0], false, CHAIN, 0xffff))
                        .expect("a box");
                }
            }
        }
        // A box and a capsule lying on a floor, apart: contacts that
        // hold, without a stack to topple.
        "rest" => {
            let floor = Shape::Box {
                half: [10.0, 0.5, 10.0],
            };
            world
                .add_body(&body(floor, [0.0; 3], true, ANCHOR, 0xffff))
                .expect("a floor");
            let cube = Shape::Box { half: [0.5; 3] };
            world
                .add_body(&body(cube, [-2.0, 1.0, 0.0], false, CHAIN, 0xffff))
                .expect("a box");
            let capsule = Shape::Capsule {
                radius: 0.3,
                height: 1.0,
            };
            let mut lying = body(capsule, [2.0, 0.8, 0.0], false, CHAIN, 0xffff);
            // Turned a quarter about Z: along the floor.
            lying.transform.rotation = [0.0, 0.0, 0.5_f32.sqrt(), 0.5_f32.sqrt()];
            world.add_body(&lying).expect("a capsule");
        }
        // 300 bodies on about 600 joints: a physics-heavy model.
        "heavy" => {
            let head = Shape::Sphere { radius: 2.0 };
            let head = world
                .add_body(&body(head, [0.0, 30.0, 0.0], true, ANCHOR, 0xffff))
                .expect("a head");
            chains(&mut world, head, 23, 13, 2.0, 30.0, true);
        }
        other => panic!("no world named {other}"),
    }
    world
}

/// Moves `name`'s kinematic bodies for the step about to be taken, the
/// `step`-th of `seconds` each. A function of the step alone.
pub fn drive(name: &str, world: &mut World, step: u32, seconds: f32) {
    let time = step as f32 * seconds;
    match name {
        // The head nods once a second and sways.
        "hair" | "heavy" => {
            let top = if name == "hair" { 20.0 } else { 30.0 };
            let transform = Transform {
                position: [(time * TAU * 0.5).sin() * 0.5, top, 0.0],
                rotation: about_x((time * TAU).sin() * 0.3),
            };
            world.set_kinematic_transform(BodyId(0), &transform);
        }
        // The hips sway and the legs walk.
        "skirt" => {
            let sway = (time * TAU * 0.8).sin() * 0.3;
            world.set_kinematic_transform(BodyId(0), &Transform::at([sway, 10.0, 0.0]));
            for (leg, side) in [(1, -0.6_f32), (2, 0.6)] {
                let stride = (time * TAU * 0.8 + side.signum() * TAU / 4.0).sin();
                let transform = Transform {
                    position: [sway + side, 6.5, stride * 0.8],
                    rotation: about_x(stride * 0.3),
                };
                world.set_kinematic_transform(BodyId(leg), &transform);
            }
        }
        // The floor stays.
        "pile" | "rest" => {}
        other => panic!("no world named {other}"),
    }
}
