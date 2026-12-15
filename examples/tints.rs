//! Prints the material morphs of a model that tint a texture, a sphere
//! map, or a toon ramp, or change an edge:
//! `cargo run --example tints -- model.pmx`.
use celesta_plugin_mmd::pmx;

fn main() {
    let path = std::env::args().nth(1).expect("a model's path");
    let model = pmx::read(&std::fs::read(&path).expect("reading the model")).expect("a model");
    for morph in &model.morphs {
        let pmx::MorphOffsets::Material(offsets) = &morph.offsets else {
            continue;
        };
        for offset in offsets {
            let none = if offset.add { 0.0 } else { 1.0 };
            let changed = |values: &[f32]| values.iter().any(|value| *value != none);
            let what: Vec<&str> = [
                ("texture", changed(&offset.texture)),
                ("sphere", changed(&offset.sphere)),
                ("toon", changed(&offset.toon)),
                ("edge colour", changed(&offset.edge_color)),
                ("edge size", offset.edge_size != none),
            ]
            .into_iter()
            .filter_map(|(what, changed)| changed.then_some(what))
            .collect();
            if !what.is_empty() {
                println!(
                    "{}: material {} {} {}",
                    morph.name,
                    offset.material,
                    if offset.add { "adds to" } else { "multiplies" },
                    what.join(", ")
                );
            }
        }
    }
}
