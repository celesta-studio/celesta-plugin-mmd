//! Prints what a model holds: `cargo run --example inspect -- model.pmx`.
use celesta_plugin_mmd::{pmd, pmx};

fn main() {
    let path = std::env::args().nth(1).expect("a model's path");
    let bytes = std::fs::read(&path).expect("reading the model");
    let model = if bytes.starts_with(b"Pmd") {
        pmd::read(&bytes, &|_| false)
    } else {
        pmx::read(&bytes)
    }
    .expect("a model");
    let sdef = model
        .vertices
        .iter()
        .filter(|vertex| matches!(vertex.skinning, pmx::Skinning::Sdef { .. }))
        .count();
    println!(
        "{} (PMX {}): {} vertices ({} SDEF), {} triangles, {} materials, {} textures, {} bones, {} morphs, {} rigid bodies, {} joints",
        model.name,
        model.version,
        model.vertices.len(),
        sdef,
        model.indices.len() / 3,
        model.materials.len(),
        model.textures.len(),
        model.bones.len(),
        model.morphs.len(),
        model.rigid_bodies.len(),
        model.joints.len()
    );
    let texture = |index: i32| {
        usize::try_from(index)
            .ok()
            .and_then(|index| model.textures.get(index))
            .map_or("-", String::as_str)
    };
    for (index, material) in model.materials.iter().enumerate() {
        println!(
            "material {index} {}: diffuse {:?} ambient {:?} specular {:?} power {} texture {} sphere {} ({:?}) toon {:?} edge {} {:?} size {} cull {} triangles {}",
            material.name,
            material.diffuse,
            material.ambient,
            material.specular,
            material.specular_power,
            texture(material.texture),
            texture(material.sphere_texture),
            material.sphere_mode,
            material.toon,
            material.edge,
            material.edge_color,
            material.edge_size,
            !material.no_cull,
            material.index_count / 3
        );
    }
    for (index, body) in model.rigid_bodies.iter().enumerate() {
        let numbers = body
            .size
            .iter()
            .chain(&body.position)
            .chain(&body.rotation)
            .chain([&body.mass]);
        if numbers.clone().any(|value| !value.is_finite()) {
            println!(
                "  rigid body {index} ({}): size {:?} position {:?} rotation {:?} mass {}",
                body.name, body.size, body.position, body.rotation, body.mass
            );
        }
    }
}
