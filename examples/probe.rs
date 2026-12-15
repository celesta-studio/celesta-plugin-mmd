//! Lists the materials with triangles in a box of the model:
//! `cargo run --example probe -- model.pmx x0 x1 y0 y1`.
use celesta_plugin_mmd::pmx;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a model's path");
    let numbers: Vec<f32> = args.map(|value| value.parse().expect("a number")).collect();
    let (x0, x1, y0, y1) = (numbers[0], numbers[1], numbers[2], numbers[3]);
    let model = pmx::read(&std::fs::read(&path).expect("reading the model")).expect("a model");
    let mut first = 0_usize;
    for (index, material) in model.materials.iter().enumerate() {
        let count = material.index_count as usize;
        let mut inside = 0;
        let (mut near, mut far) = (f32::MAX, f32::MIN);
        let mut alpha_uv = Vec::new();
        for triangle in model.indices[first..first + count].chunks(3) {
            let corners: Vec<&pmx::Vertex> = triangle
                .iter()
                .map(|vertex| &model.vertices[*vertex as usize])
                .collect();
            let centre: [f32; 3] = std::array::from_fn(|axis| {
                corners
                    .iter()
                    .map(|corner| corner.position[axis])
                    .sum::<f32>()
                    / 3.0
            });
            if centre[0] >= x0 && centre[0] <= x1 && centre[1] >= y0 && centre[1] <= y1 {
                inside += 1;
                near = near.min(centre[2]);
                far = far.max(centre[2]);
                if alpha_uv.len() < 3 {
                    alpha_uv.push(corners[0].uv);
                }
            }
        }
        if inside > 0 {
            println!(
                "material {index} {}: {inside} triangles, z {near:.3}..{far:.3}, uv {alpha_uv:?}",
                material.name
            );
        }
        first += count;
    }
}
