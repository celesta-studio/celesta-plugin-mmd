//! Spike 1: a run resumed from a checkpoint is the run that never
//! stopped, bit for bit, in this process and in another.

use celesta_plugin_mmd::physics::{BodyId, BodyState, CHECKPOINT_STEPS, Stepper, World, worlds};
use std::process::Command;

const SECONDS: f32 = 1.0 / 60.0;
const WORLDS: [&str; 3] = ["hair", "skirt", "pile"];

fn stepper(name: &'static str) -> Stepper<impl Fn() -> World, impl Fn(&mut World, u32)> {
    Stepper::new(
        move || worlds::build(name),
        move |world: &mut World, step| worlds::drive(name, world, step, SECONDS),
        SECONDS,
    )
}

/// The bodies' states as bytes: floats compared by their bits, so that
/// −0 is not 0 and a NaN is not overlooked.
fn bytes(states: &[BodyState]) -> Vec<u8> {
    states.iter().flat_map(|state| state.bytes()).collect()
}

fn states_at(name: &'static str, step: u32) -> Vec<u8> {
    bytes(&stepper(name).run_to(step).state())
}

#[test]
fn resumed_runs_equal_the_uninterrupted_run() {
    for name in WORLDS {
        // Straight through, keeping the states at two steps and every
        // checkpoint.
        let mut straight = stepper(name);
        let middle = bytes(&straight.run_to(1_500).state());
        let end = bytes(&straight.run_to(3_000).state());
        assert_ne!(middle, end, "{name} does not move");
        for from in [30, 900, 1_470, 2_970] {
            let checkpoint = straight.checkpoints()[&from].clone();
            let mut resumed = Stepper::resumed(
                move || worlds::build(name),
                move |world: &mut World, step| worlds::drive(name, world, step, SECONDS),
                SECONDS,
                checkpoint,
            );
            if from <= 1_500 {
                let at = bytes(&resumed.run_to(1_500).state());
                assert!(at == middle, "{name} from {from} differs at step 1500");
            }
            let at = bytes(&resumed.run_to(3_000).state());
            assert!(at == end, "{name} from {from} differs at step 3000");
        }
    }
}

#[test]
fn a_checkpoint_survives_a_restart() {
    let program = env!("CARGO_BIN_EXE_spike-resume");
    let folder = std::env::temp_dir().join(format!("celesta-mmd-resume-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for name in WORLDS {
        let file = folder.join(format!("{name}.checkpoint"));
        let run = |mode: &str, step: u32| {
            let output = Command::new(program)
                .args([mode, name, &step.to_string()])
                .arg(&file)
                .output()
                .expect("running spike-resume");
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8(output.stdout).unwrap()
        };
        // One process writes the checkpoint at step 600, another runs on
        // from it; this one runs straight through.
        run("write", 600);
        let resumed = run("resume", 1_234);
        let straight: String = states_at(name, 1_234)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert!(resumed.trim() == straight, "{name} differs after a restart");
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn steps_requested_out_of_order_are_the_same_frames() {
    for name in WORLDS {
        let mut stepper = stepper(name);
        let late = bytes(&stepper.run_to(2_000).state());
        let early = bytes(&stepper.run_to(500).state());
        assert!(early == states_at(name, 500), "{name} at 500 after 2000");
        let again = bytes(&stepper.run_to(2_000).state());
        assert!(again == late, "{name} at 2000 again");
        // A step that is a checkpoint's, reached by stepping and by
        // starting there.
        let at = bytes(&stepper.run_to(1_500).state());
        assert!(at == states_at(name, 1_500), "{name} at a checkpoint");
    }
}

#[test]
fn a_kinematic_move_across_a_boundary_is_exact() {
    // The head of `hair` moves at every step: the steps on both sides of
    // a boundary, straight through and resumed at the boundary.
    let mut straight = stepper("hair");
    let boundary = 20 * CHECKPOINT_STEPS;
    let after: Vec<Vec<u8>> = (boundary + 1..=boundary + 3)
        .map(|step| bytes(&straight.run_to(step).state()))
        .collect();
    let checkpoint = straight.checkpoints()[&boundary].clone();
    let mut resumed = Stepper::resumed(
        || worlds::build("hair"),
        |world: &mut World, step| worlds::drive("hair", world, step, SECONDS),
        SECONDS,
        checkpoint,
    );
    for (step, expected) in (boundary + 1..).zip(&after) {
        let at = bytes(&resumed.run_to(step).state());
        assert!(&at == expected, "step {step} differs");
    }
    // And the head did move across it.
    let head = |stepper: &mut Stepper<_, _>, step| stepper.run_to(step).transform(BodyId(0));
    assert_ne!(
        head(&mut straight, boundary - 1),
        head(&mut straight, boundary + 1)
    );
}

/// The largest move of any body in one step, over steps `from + 1..=to`.
fn largest_move(name: &'static str, from: u32, to: u32) -> (f32, Vec<BodyState>) {
    let mut stepper = stepper(name);
    let mut before = stepper.run_to(from).state();
    let mut largest = 0.0_f32;
    for step in from + 1..=to {
        let now = stepper.run_to(step).state();
        for (was, is) in before.iter().zip(&now) {
            let (was, is) = (was.transform().position, is.transform().position);
            for axis in 0..3 {
                largest = largest.max((is[axis] - was[axis]).abs());
            }
        }
        before = now;
    }
    (largest, before)
}

#[test]
fn bodies_at_rest_stay_at_rest_across_boundaries() {
    // A box and a capsule lying on the floor. A rebuild that kept only
    // the bodies' states would forget the points they rest on, and they
    // would sink in the step after every boundary (0.014 of a unit, when
    // it was tried: `docs/spikes.md`). The checkpoint carries the contact
    // points, so they do not move at all.
    let (largest, bodies) = largest_move("rest", 600, 1_800);
    assert!(largest < 1e-4, "a resting body moved {largest} in one step");
    // They are still lying on the floor, whose top is at 0.5.
    let (cube, capsule) = (
        bodies[1].transform().position,
        bodies[2].transform().position,
    );
    assert!((cube[1] - 1.0).abs() < 0.01, "the box is at {cube:?}");
    assert!(
        (capsule[1] - 0.8).abs() < 0.01,
        "the capsule is at {capsule:?}"
    );
}

#[test]
fn nothing_falls_through_the_floor() {
    // Two columns of five boxes: a stack may lean and topple, with the
    // rebuilds or without them, but no box ends up under the floor.
    let (_, bodies) = largest_move("pile", 2_990, 3_000);
    for (index, body) in bodies.iter().enumerate().skip(1) {
        let y = body.transform().position[1];
        assert!(y > 0.9, "box {index} is at height {y}");
    }
}
