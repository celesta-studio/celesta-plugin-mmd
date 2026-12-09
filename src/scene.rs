//! A PMX model as a Celesta scene: one geometry and one draw per material,
//! in the file's order, drawn with the plugin's material (`mmd.wgsl`).
//!
//! MMD's space is left-handed with units of about 8 cm; Celesta's is
//! right-handed metres. Positions and directions have their Z negated
//! here and positions are scaled, and triangles have their winding
//! turned, which the mirroring would otherwise reverse.

use crate::pmx::{self, Skinning, SphereMode, Toon};
use crate::textures::{self, Pixels};
use celesta_plugin::scene::ColorOutput;
use celesta_plugin::{
    AlphaMode, Camera, ColorSpace, CustomMaterial, DirectionalLight, DrawInfo, DrawState,
    EmptyTexel, Filter, Geometry, Lights, Material, MaterialKind, Notice, NoticeLevel, Projection,
    Sampler, SceneFrame, SceneModel, SceneShader, SceneTexture, ShaderTexture, Skin, TextureSource,
    Wrap,
};
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// Metres in one MMD unit.
pub const UNIT: f32 = 0.08;

/// The layer a model is drawn in, in pixels.
const CANVAS: [f32; 2] = [1920.0, 1080.0];

/// The camera's vertical field of view, as MikuMikuDance's own: 30°.
const FOV: f32 = 30.0 * std::f32::consts::PI / 180.0;

const SHADER: &str = include_str!("mmd.wgsl");

/// MikuMikuDance's shared toon ramps, `toon01` to `toon10`
/// (`toons/README.md`).
const SHARED_TOONS: [&[u8]; 10] = [
    include_bytes!("toons/toon01.png"),
    include_bytes!("toons/toon02.png"),
    include_bytes!("toons/toon03.png"),
    include_bytes!("toons/toon04.png"),
    include_bytes!("toons/toon05.png"),
    include_bytes!("toons/toon06.png"),
    include_bytes!("toons/toon07.png"),
    include_bytes!("toons/toon08.png"),
    include_bytes!("toons/toon09.png"),
    include_bytes!("toons/toon10.png"),
];

/// A point of MMD's space in Celesta's.
fn point(position: [f32; 3]) -> [f32; 3] {
    [position[0] * UNIT, position[1] * UNIT, -position[2] * UNIT]
}

/// A direction of MMD's space in Celesta's.
fn direction(direction: [f32; 3]) -> [f32; 3] {
    [direction[0], direction[1], -direction[2]]
}

/// What a model is drawn with, and what to tell its user.
pub struct Scene {
    pub model: SceneModel,
    pub notices: Vec<Notice>,
    /// The box that holds the model at rest, least corner then greatest.
    pub bounds: ([f32; 3], [f32; 3]),
    /// Which draws are drawn: those of materials with triangles and an
    /// alpha above 0.
    pub visible: Vec<bool>,
}

fn warning(message: String) -> Notice {
    Notice {
        level: NoticeLevel::Warning,
        message,
    }
}

/// The joints and weights Celesta's four-joint blend takes for `skinning`.
fn blend(skinning: &Skinning) -> ([u16; 4], [f32; 4]) {
    let joint = |bone: i32| bone.max(0) as u16;
    match *skinning {
        Skinning::Bdef1 { bone } => ([joint(bone), 0, 0, 0], [1.0, 0.0, 0.0, 0.0]),
        Skinning::Bdef2 { bones, weight } | Skinning::Sdef { bones, weight, .. } => (
            [joint(bones[0]), joint(bones[1]), 0, 0],
            [weight, 1.0 - weight, 0.0, 0.0],
        ),
        Skinning::Bdef4 { bones, weights } | Skinning::Qdef { bones, weights } => {
            (bones.map(joint), weights)
        }
    }
}

/// `model`, whose textures are found under `folder`.
pub fn build(model: &pmx::Model, folder: &Path) -> Scene {
    let mut notices = Vec::new();
    if model.soft_bodies {
        notices.push(warning(
            "the model has soft bodies, which are not simulated".to_owned(),
        ));
    }

    // Each texture the materials use, decoded once. One that is missing or
    // cannot be read leaves its slot empty, with a notice.
    let mut textures: Vec<SceneTexture> = Vec::new();
    let mut loaded: HashMap<(i32, bool), Option<usize>> = HashMap::new();
    // A shared toon is "texture" −1 − its number.
    let mut texture = |index: i32, clamp: bool, notices: &mut Vec<Notice>| -> Option<usize> {
        let shared = usize::try_from(-1 - i64::from(index)).ok();
        if index == -1 || shared.is_some_and(|toon| toon > SHARED_TOONS.len()) {
            return None;
        }
        *loaded.entry((index, clamp)).or_insert_with(|| {
            let pixels: Result<Pixels, String> = match shared {
                Some(toon) => textures::decode_bytes(SHARED_TOONS[toon - 1])
                    .map_err(|error| format!("toon{toon:02}: {error}")),
                None => {
                    let name = &model.textures[index as usize];
                    textures::resolve(folder, name)
                        .ok_or_else(|| format!("{name}: not found beside the model"))
                        .and_then(|path| textures::decode(&path))
                }
            };
            match pixels {
                Ok(pixels) => {
                    let wrap = if clamp {
                        Wrap::ClampToEdge
                    } else {
                        Wrap::Repeat
                    };
                    textures.push(SceneTexture {
                        source: TextureSource::Rgba {
                            width: pixels.width,
                            height: pixels.height,
                            pixels: Arc::new(pixels.rgba),
                        },
                        // Read as they are painted: the model returns
                        // encoded colour.
                        color_space: ColorSpace::Srgb,
                        sampler: Sampler {
                            wrap_s: wrap,
                            wrap_t: wrap,
                            mag_filter: Filter::Linear,
                            min_filter: Filter::Linear,
                            mipmaps: !clamp,
                        },
                    });
                    Some(textures.len() - 1)
                }
                Err(error) => {
                    notices.push(warning(format!("texture {error}")));
                    None
                }
            }
        })
    };

    let mut geometries = Vec::new();
    let mut materials = Vec::new();
    let mut draws = Vec::new();
    let mut visible = Vec::new();
    let mut least = [f32::INFINITY; 3];
    let mut greatest = [f32::NEG_INFINITY; 3];
    let mut first = 0_usize;
    for material in &model.materials {
        let count = material.index_count as usize;
        let indices = &model.indices[first..first + count];
        first += count;

        // The vertices this material's triangles use, in the order they
        // are first used.
        let mut remap: HashMap<u32, u32> = HashMap::new();
        let mut geometry = Geometry {
            joints: Some(Vec::new()),
            weights: Some(Vec::new()),
            attributes: vec![Vec::new()],
            ..Geometry::default()
        };
        for triangle in indices.as_chunks::<3>().0 {
            // The winding turned, for the mirrored Z.
            for &vertex in [triangle[0], triangle[2], triangle[1]].iter() {
                let next = remap.len() as u32;
                let index = *remap.entry(vertex).or_insert_with(|| {
                    let from = &model.vertices[vertex as usize];
                    let position = point(from.position);
                    for axis in 0..3 {
                        least[axis] = least[axis].min(position[axis]);
                        greatest[axis] = greatest[axis].max(position[axis]);
                    }
                    geometry.positions.push(position);
                    geometry.normals.push(direction(from.normal));
                    geometry.uvs.push(from.uv);
                    let (joints, weights) = blend(&from.skinning);
                    geometry.joints.as_mut().expect("made above").push(joints);
                    geometry.weights.as_mut().expect("made above").push(weights);
                    geometry.attributes[0].push(from.additional_uvs[0]);
                    next
                });
                geometry.indices.push(index);
            }
        }

        let toon = match material.toon {
            Toon::Texture(index) => texture(index, true, &mut notices),
            // `toon01` is number 0.
            Toon::Shared(number) => texture(-2 - i32::from(number), true, &mut notices),
        };
        let sphere = match material.sphere_mode {
            SphereMode::None => None,
            _ => texture(material.sphere_texture, false, &mut notices),
        };
        let base = texture(material.texture, false, &mut notices);
        let mode = match (material.sphere_mode, sphere) {
            (_, None) | (SphereMode::None, _) => 0.0,
            (SphereMode::Multiply, _) => 1.0,
            (SphereMode::Add, _) => 2.0,
            (SphereMode::SubTexture, _) => 3.0,
        };
        let [r, g, b, a] = material.diffuse;
        let [ar, ag, ab] = material.ambient;
        let [sr, sg, sb] = material.specular;
        let params: [f32; 16] = [
            r,
            g,
            b,
            a,
            ar,
            ag,
            ab,
            mode,
            sr,
            sg,
            sb,
            material.specular_power,
            if toon.is_some() { 1.0 } else { 0.0 },
            0.0,
            0.0,
            0.0,
        ];
        materials.push(Material {
            // Every MMD material blends and writes depth, and is drawn in
            // the file's order (`frame` gives every draw one sort point).
            alpha_mode: AlphaMode::Blend {
                depth_write: true,
                queue_offset: 0,
            },
            double_sided: material.no_cull,
            cast_shadow: false,
            receive_shadow: false,
            kind: MaterialKind::Custom(CustomMaterial {
                shader: 0,
                params: params
                    .iter()
                    .flat_map(|value| value.to_le_bytes())
                    .collect(),
                textures: vec![base, sphere, toon],
                outline: None,
                requires_tangents: false,
            }),
        });
        visible.push(count > 0 && a > 0.0);
        draws.push(DrawInfo {
            geometry: geometries.len(),
            material: materials.len() - 1,
            skin: Some(0),
        });
        geometries.push(geometry);
    }
    if !least.iter().chain(&greatest).all(|value| value.is_finite()) {
        (least, greatest) = ([-1.0, 0.0, -1.0], [1.0, 1.6, 1.0]);
    }

    let white = |name: &str| ShaderTexture {
        name: Some(name.to_owned()),
        empty: EmptyTexel::White,
    };
    let scene = SceneModel {
        canvas: CANVAS,
        textures,
        geometries,
        skins: vec![Skin {
            joints: model.bones.len().max(1) as u32,
        }],
        shaders: vec![SceneShader {
            name: Some("mmd".to_owned()),
            wgsl: SHADER.to_owned(),
            textures: vec![white("texture"), white("sphere"), white("toon")],
            attributes: 1,
        }],
        materials,
        draws,
        color_output: ColorOutput::Encoded,
        deformers: Vec::new(),
    };
    Scene {
        model: scene,
        notices,
        bounds: (least, greatest),
        visible,
    }
}

const IDENTITY: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// A skinning matrix of MMD's space in Celesta's: what it does to a point,
/// done to the point's mirror image in metres.
pub fn skin(matrix: Mat4) -> [f32; 16] {
    let mirror = Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0));
    let mut scaled = matrix;
    scaled.w_axis = (matrix.w_axis.truncate() * UNIT).extend(1.0);
    (mirror * scaled * mirror).to_cols_array()
}

/// The model with each bone's skinning matrix `skins` (in Celesta's space,
/// one per bone), seen whole from the front under MikuMikuDance's own
/// light. The camera is fitted to the model at rest.
pub fn frame(scene: &Scene, time: f64, skins: Vec<[f32; 16]>) -> SceneFrame {
    let (least, greatest) = scene.bounds;
    let centre: [f32; 3] = std::array::from_fn(|axis| (least[axis] + greatest[axis]) / 2.0);
    let height = (greatest[1] - least[1]).max(0.1);
    let width = (greatest[0] - least[0]).max(0.1);
    // Far enough to hold the model's height, and its width at the
    // canvas's aspect, with a tenth to spare.
    let tangent = (FOV / 2.0).tan();
    let aspect = CANVAS[0] / CANVAS[1];
    let distance =
        (height / 2.0).max(width / 2.0 / aspect) * 1.1 / tangent + (greatest[2] - centre[2]);
    let mut view = IDENTITY;
    view[12] = -centre[0];
    view[13] = -centre[1];
    view[14] = -(centre[2] + distance);
    let joints = scene.model.skins[0].joints as usize;
    let mut skins = skins;
    skins.resize(joints, IDENTITY);
    SceneFrame {
        canvas: None,
        camera: Some(Camera {
            view,
            projection: Projection::Perspective {
                yfov: FOV,
                near: 0.05,
                far: 200.0,
            },
        }),
        lights: Some(Lights {
            directional: vec![DirectionalLight {
                // (−0.5, −1, 0.5) in MMD's space.
                direction: direction([-0.5, -1.0, 0.5]),
                color: [154.0 / 255.0; 3],
                intensity: 1.0,
            }],
            ambient: [[0.0; 3]; 9],
        }),
        shadow: None,
        bounds: None,
        time,
        draws: scene
            .visible
            .iter()
            .enumerate()
            .map(|(index, visible)| DrawState {
                index,
                visible: *visible,
                world: IDENTITY,
                morph_weights: Vec::new(),
                // One point for every draw: blended draws that tie on
                // depth go in the file's order.
                center: Some(centre),
                overrides: Default::default(),
                params: None,
            })
            .collect(),
        skins: vec![skins],
    }
}
