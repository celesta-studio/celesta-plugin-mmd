//! Writes what the spike worlds do as JSON, for a viewer to play back:
//!
//!   cargo run --release --example preview > preview.json
//!
//! For `hair` and `skirt`, every body's position and long axis at 30
//! frames a second over 8 seconds, with the world rebuilt at every
//! checkpoint (as the plugin steps) and never rebuilt. For `rest`, the
//! height of the box at every step over 6 seconds, three ways: never
//! rebuilt, rebuilt with the contact points carried over, and rebuilt
//! with the bodies' states alone.
use celesta_plugin_mmd::physics::{
    BodyId, BodyState, CHECKPOINT_STEPS, Contacts, Stepper, World, worlds,
};

const SECONDS: f32 = 1.0 / 60.0;

/// A body as six numbers in hundredths: where it is, and where its Y axis
/// points.
fn body(state: &BodyState, out: &mut Vec<i32>) {
    let transform = state.transform();
    let [x, y, z, w] = transform.rotation;
    let axis = [
        2.0 * (x * y - w * z),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z + w * x),
    ];
    for value in transform.position.into_iter().chain(axis) {
        out.push((value * 100.0).round() as i32);
    }
}

fn frames(name: &'static str, rebuilt: bool, steps: u32) -> Vec<Vec<i32>> {
    let mut frames = Vec::new();
    let mut keep = |states: &[BodyState]| {
        let mut frame = Vec::new();
        for state in states {
            body(state, &mut frame);
        }
        frames.push(frame);
    };
    if rebuilt {
        let mut stepper = Stepper::new(
            || worlds::build(name),
            |world: &mut World, step| worlds::drive(name, world, step, SECONDS),
            SECONDS,
        );
        for step in (0..=steps).step_by(2) {
            keep(&stepper.run_to(step).state());
        }
    } else {
        let mut world = worlds::build(name);
        keep(&world.state());
        for step in 0..steps {
            worlds::drive(name, &mut world, step, SECONDS);
            world.step(SECONDS);
            if step % 2 == 1 {
                keep(&world.state());
            }
        }
    }
    frames
}

/// The height of `rest`'s box after each step.
fn heights(carry: Option<bool>, steps: u32) -> Vec<f32> {
    let mut world = worlds::build("rest");
    let mut heights = Vec::new();
    for step in 1..=steps {
        world.step(SECONDS);
        if let Some(contacts) = carry
            && step % CHECKPOINT_STEPS == 0
        {
            let (state, points) = (world.state(), world.contacts());
            world = worlds::build("rest");
            let points = if contacts {
                points
            } else {
                Contacts::default()
            };
            world.restore(&state, &points).unwrap();
        }
        heights.push(world.transform(BodyId(1)).position[1]);
    }
    heights
}

fn json(frames: &[Vec<i32>]) -> String {
    let frames: Vec<String> = frames
        .iter()
        .map(|frame| {
            let numbers: Vec<String> = frame.iter().map(i32::to_string).collect();
            format!("[{}]", numbers.join(","))
        })
        .collect();
    format!("[{}]", frames.join(","))
}

fn main() {
    let steps = 8 * 60;
    let mut worlds = Vec::new();
    for name in ["hair", "skirt"] {
        worlds.push(format!(
            "\"{name}\":{{\"rebuilt\":{},\"plain\":{}}}",
            json(&frames(name, true, steps)),
            json(&frames(name, false, steps))
        ));
    }
    let series = |heights: Vec<f32>| {
        let numbers: Vec<String> = heights.iter().map(|y| format!("{y:.5}")).collect();
        format!("[{}]", numbers.join(","))
    };
    println!(
        "{{{},\"rest\":{{\"plain\":{},\"carried\":{},\"dropped\":{}}}}}",
        worlds.join(","),
        series(heights(None, 360)),
        series(heights(Some(true), 360)),
        series(heights(Some(false), 360))
    );
}
