//! Prints what a VMD holds: `cargo run --example vmd -- motion.vmd`.
use celesta_plugin_mmd::motion::Motion;

fn main() {
    let path = std::env::args().nth(1).expect("a motion's path");
    let motion =
        Motion::read(&std::fs::read(&path).expect("reading the motion")).expect("a motion");
    println!("last frame {}", motion.last_frame);
    for frame in [0.0, 30.0, 60.0, 120.0, 300.0] {
        println!("  camera at {frame}: {:?}", motion.camera(frame));
    }
    println!("  light at 0: {:?}", motion.light(0.0));
}
