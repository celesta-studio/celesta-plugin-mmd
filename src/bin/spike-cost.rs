//! Spike 3: what a physics step costs.
//!
//!   cargo run --release --bin spike-cost
//!
//! For each world and step size it runs 3,000 steps through the
//! checkpointed stepper and prints the time of a step (its median and its
//! 99th percentile, without the rebuilds), the time of a rebuild at a
//! boundary, and a checkpoint's size. Timings depend on the machine and
//! on what else it is doing: they bound a work budget, no more.

use celesta_plugin_mmd::physics::{CHECKPOINT_STEPS, Stepper, World, worlds};
use std::time::{Duration, Instant};

fn percentile(sorted: &[Duration], share: f64) -> Duration {
    sorted[((sorted.len() - 1) as f64 * share).round() as usize]
}

fn micros(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1e6
}

fn main() {
    println!(
        "{:<6} {:>6} {:>7} {:>7} {:>12} {:>12} {:>13} {:>12}",
        "world", "step", "bodies", "steps", "median (µs)", "p99 (µs)", "rebuild (µs)", "checkpoint"
    );
    for name in ["rest", "pile", "hair", "skirt", "heavy"] {
        for rate in [60.0_f32, 120.0] {
            let seconds = 1.0 / rate;
            let mut stepper = Stepper::new(
                || worlds::build(name),
                |world: &mut World, step| worlds::drive(name, world, step, seconds),
                seconds,
            );
            let bodies = stepper.run_to(0).bodies();
            let steps = 3_000;
            let mut plain = Vec::with_capacity(steps as usize);
            let mut rebuilds = Vec::new();
            for step in 1..=steps {
                let started = Instant::now();
                stepper.run_to(step);
                let took = started.elapsed();
                // A step that ends on a boundary also rebuilds the world.
                if step % CHECKPOINT_STEPS == 0 {
                    rebuilds.push(took);
                } else {
                    plain.push(took);
                }
            }
            plain.sort();
            rebuilds.sort();
            let median = percentile(&plain, 0.5);
            let rebuild = percentile(&rebuilds, 0.5).saturating_sub(median);
            let checkpoint = stepper
                .checkpoints()
                .values()
                .map(|checkpoint| checkpoint.to_bytes().len())
                .max()
                .unwrap_or(0);
            println!(
                "{name:<6} {:>6} {bodies:>7} {steps:>7} {:>12.1} {:>12.1} {:>13.1} {:>10} B",
                format!("1/{rate}"),
                micros(median),
                micros(percentile(&plain, 0.99)),
                micros(rebuild),
                checkpoint
            );
        }
    }
}
