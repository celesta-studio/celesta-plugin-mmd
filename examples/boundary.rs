//! How far bodies move in one step, with the world rebuilt every
//! `CHECKPOINT_STEPS` steps and never: the largest move in the step right
//! after a boundary, and in any other step, from step 600 to 3000.
use celesta_plugin_mmd::physics::{BodyState, CHECKPOINT_STEPS, Stepper, World, worlds};

fn moved(before: &[BodyState], now: &[BodyState]) -> f32 {
    let mut largest = 0.0_f32;
    for (was, is) in before.iter().zip(now) {
        let (was, is) = (was.transform().position, is.transform().position);
        for axis in 0..3 {
            largest = largest.max((is[axis] - was[axis]).abs());
        }
    }
    largest
}

fn main() {
    for name in ["rest", "pile", "hair", "skirt"] {
        for seconds in [1.0_f32 / 60.0, 1.0 / 120.0] {
            let steps = (50.0 / seconds) as u32;
            let settle = (10.0 / seconds) as u32;
            // Rebuilt at every boundary.
            let mut stepper = Stepper::new(
                || worlds::build(name),
                |world: &mut World, step| worlds::drive(name, world, step, seconds),
                seconds,
            );
            // Never rebuilt.
            let mut plain = worlds::build(name);
            let (mut at_boundary, mut elsewhere, mut plain_largest, mut apart) =
                (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
            let mut before = stepper.run_to(0).state();
            let mut plain_before = plain.state();
            for step in 1..=steps {
                let now = stepper.run_to(step).state();
                worlds::drive(name, &mut plain, step - 1, seconds);
                plain.step(seconds);
                let plain_now = plain.state();
                if step > settle {
                    let change = moved(&before, &now);
                    if (step - 1).is_multiple_of(CHECKPOINT_STEPS) {
                        at_boundary = at_boundary.max(change);
                    } else {
                        elsewhere = elsewhere.max(change);
                    }
                    plain_largest = plain_largest.max(moved(&plain_before, &plain_now));
                    apart = apart.max(moved(&now, &plain_now));
                }
                before = now;
                plain_before = plain_now;
            }
            println!(
                "{name:5} 1/{:<3.0} largest move in a step: after a boundary {at_boundary:.5}, other steps {elsewhere:.5}, never rebuilt {plain_largest:.5}; the two runs are up to {apart:.4} apart",
                1.0 / seconds
            );
        }
    }
}
