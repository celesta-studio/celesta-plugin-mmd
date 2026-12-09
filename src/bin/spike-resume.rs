//! Spike 1's other process: writes a world's checkpoint to a file, or
//! runs on from one read from a file and prints the bodies' states.
//!
//!   spike-resume write <world> <step> <file>     a checkpoint at <step>
//!   spike-resume resume <world> <step> <file>    the states at <step>, as hex
//!
//! `tests/resume.rs` compares what it prints with a run of its own.

use celesta_plugin_mmd::physics::{CHECKPOINT_STEPS, Checkpoint, Stepper, worlds};

const SECONDS: f32 = 1.0 / 60.0;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [mode, name, step, file] = arguments.as_slice() else {
        eprintln!("usage: spike-resume write|resume <world> <step> <file>");
        std::process::exit(2);
    };
    let step: u32 = step.parse().expect("a step");
    let build = || worlds::build(name);
    let drive = |world: &mut _, step| worlds::drive(name, world, step, SECONDS);
    match mode.as_str() {
        "write" => {
            assert!(
                step.is_multiple_of(CHECKPOINT_STEPS),
                "not a checkpoint's step"
            );
            let mut stepper = Stepper::new(build, drive, SECONDS);
            stepper.run_to(step);
            let checkpoint = &stepper.checkpoints()[&step];
            std::fs::write(file, checkpoint.to_bytes()).expect("writing the checkpoint");
        }
        "resume" => {
            let bytes = std::fs::read(file).expect("reading the checkpoint");
            let checkpoint = Checkpoint::from_bytes(&bytes).expect("a checkpoint");
            let mut stepper = Stepper::resumed(build, drive, SECONDS, checkpoint);
            let states = stepper.run_to(step).state();
            let hex: String = states
                .iter()
                .flat_map(|state| state.bytes())
                .map(|byte| format!("{byte:02x}"))
                .collect();
            println!("{hex}");
        }
        other => panic!("no mode {other}"),
    }
}
