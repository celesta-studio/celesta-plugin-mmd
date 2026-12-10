//! A PMX model as a Celesta scene: one geometry and one draw per material,
//! in the file's order, drawn with the plugin's material (`mmd.wgsl`).
//!
//! MMD's space is left-handed with units of about 8 cm; Celesta's is
//! right-handed metres. Positions and directions have their Z negated
//! here and positions are scaled, and triangles have their winding
//! turned, which the mirroring would otherwise reverse.

use crate::motion::CameraView;
use crate::pmx::{self, Skinning, SphereMode, Toon};
use crate::shadow;
use crate::textures::{self, Pixels};
use celesta_plugin::Bounds;
use celesta_plugin::scene::{ColorOutput, ShadowProjection};
use celesta_plugin::{
    AlphaMode, Camera, ColorSpace, CustomMaterial, DirectionalLight, DrawInfo, DrawState,
    EmptyTexel, Filter, Geometry, Lights, Material, MaterialKind, MorphTarget, Notice, NoticeLevel,
    OutlinePass, Projection, Sampler, SceneDeformer, SceneFrame, SceneModel, SceneShader,
    SceneTexture, ShaderTexture, Skin, TextureSource, Wrap,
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

/// The side, in texels, of the shadow map of a model drawn alone.
const SHADOW_MAP_SIZE: u32 = 4096;

const SHADER: &str = include_str!("mmd.wgsl");

const SDEF: &str = include_str!("sdef.wgsl");

/// The most bytes of morph targets a model's geometries are given: each
/// target is an offset for every vertex of its geometry, so a file may
/// ask for far more than it holds. Morphs past this are left out, with a
/// notice.
const MORPH_BUDGET: usize = 256 << 20;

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
    /// Each material as the model has it, which material morphs change.
    pub materials: Vec<Shading>,
    /// For each geometry, the model's morph each of its targets is.
    pub targets: Vec<Vec<usize>>,
    /// The model's material morphs: the morph, and what it does.
    pub material_morphs: Vec<(usize, Vec<pmx::MaterialOffset>)>,
}

/// What material morphs do to the colours a material's texture, sphere
/// map, and toon ramp give: for each, what multiplies the colour and what
/// is added to it. The fourth of each is how much of the changed colour
/// shows, as MikuMikuEffect's `full.fx` mixes it in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tints {
    pub texture: ([f32; 4], [f32; 4]),
    pub sphere: ([f32; 4], [f32; 4]),
    pub toon: ([f32; 4], [f32; 4]),
}

impl Default for Tints {
    fn default() -> Self {
        let none = ([1.0; 4], [0.0; 4]);
        Self {
            texture: none,
            sphere: none,
            toon: none,
        }
    }
}

/// What the plugin's material is drawn with: `mmd.wgsl`'s `Params`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shading {
    pub diffuse: [f32; 4],
    pub ambient: [f32; 3],
    pub specular: [f32; 3],
    pub specular_power: f32,
    pub edge_color: [f32; 4],
    pub edge_size: f32,
    pub tints: Tints,
    /// 0 none, 1 multiply, 2 add, 3 a sub-texture.
    sphere_mode: f32,
    toon: bool,
    /// Whether the material has triangles to draw.
    drawn: bool,
}

impl Shading {
    /// `mmd.wgsl`'s `Params`, as bytes.
    fn params(&self) -> Vec<u8> {
        let [r, g, b, a] = self.diffuse;
        let [ar, ag, ab] = self.ambient;
        let [sr, sg, sb] = self.specular;
        let toon = if self.toon { 1.0 } else { 0.0 };
        [
            r,
            g,
            b,
            a,
            ar,
            ag,
            ab,
            self.sphere_mode,
            sr,
            sg,
            sb,
            self.specular_power,
            toon,
            self.edge_size,
            0.0,
            0.0,
            self.edge_color[0],
            self.edge_color[1],
            self.edge_color[2],
            self.edge_color[3],
        ]
        .into_iter()
        .chain(
            [self.tints.texture, self.tints.sphere, self.tints.toon]
                .into_iter()
                .flat_map(|(factor, sum)| factor.into_iter().chain(sum)),
        )
        .flat_map(|value: f32| value.to_le_bytes())
        .collect()
    }

    /// The material with the material morphs `offsets` at `weight` each:
    /// the multiplied ones first, then the added.
    fn morphed<'a>(&self, offsets: impl Iterator<Item = (&'a pmx::MaterialOffset, f32)>) -> Self {
        let mut multiply = ([1.0_f32; 4], [1.0_f32; 3], [1.0_f32; 3], 1.0_f32);
        let mut add = ([0.0_f32; 4], [0.0_f32; 3], [0.0_f32; 3], 0.0_f32);
        // The edge's colour and size, then the three tints: each a factor
        // and a sum.
        let mut edge = ([1.0_f32; 4], [0.0_f32; 4], 1.0_f32, 0.0_f32);
        let mut tints = Tints::default();
        for (offset, weight) in offsets {
            let fours = [
                (&mut edge.0, &mut edge.1, offset.edge_color),
                (&mut tints.texture.0, &mut tints.texture.1, offset.texture),
                (&mut tints.sphere.0, &mut tints.sphere.1, offset.sphere),
                (&mut tints.toon.0, &mut tints.toon.1, offset.toon),
            ];
            for (factor, sum, values) in fours {
                for (index, value) in values.into_iter().enumerate() {
                    if !value.is_finite() {
                        continue;
                    }
                    if offset.add {
                        sum[index] += value * weight;
                    } else {
                        factor[index] *= 1.0 + (value - 1.0) * weight;
                    }
                }
            }
            if offset.edge_size.is_finite() {
                if offset.add {
                    edge.3 += offset.edge_size * weight;
                } else {
                    edge.2 *= 1.0 + (offset.edge_size - 1.0) * weight;
                }
            }
            if offset.add {
                for (sum, value) in add.0.iter_mut().zip(offset.diffuse) {
                    *sum += value * weight;
                }
                for (sum, value) in add.1.iter_mut().zip(offset.ambient) {
                    *sum += value * weight;
                }
                for (sum, value) in add.2.iter_mut().zip(offset.specular) {
                    *sum += value * weight;
                }
                add.3 += offset.specular_power * weight;
            } else {
                // A factor of 1 at no weight, of the morph's value at all.
                let factor = |value: f32| 1.0 + (value - 1.0) * weight;
                for (product, value) in multiply.0.iter_mut().zip(offset.diffuse) {
                    *product *= factor(value);
                }
                for (product, value) in multiply.1.iter_mut().zip(offset.ambient) {
                    *product *= factor(value);
                }
                for (product, value) in multiply.2.iter_mut().zip(offset.specular) {
                    *product *= factor(value);
                }
                multiply.3 *= factor(offset.specular_power);
            }
        }
        let finite = |value: f32, kept: f32| if value.is_finite() { value } else { kept };
        Self {
            diffuse: std::array::from_fn(|i| {
                finite(self.diffuse[i] * multiply.0[i] + add.0[i], self.diffuse[i])
            }),
            ambient: std::array::from_fn(|i| {
                finite(self.ambient[i] * multiply.1[i] + add.1[i], self.ambient[i])
            }),
            specular: std::array::from_fn(|i| {
                finite(
                    self.specular[i] * multiply.2[i] + add.2[i],
                    self.specular[i],
                )
            }),
            specular_power: finite(
                self.specular_power * multiply.3 + add.3,
                self.specular_power,
            ),
            edge_color: std::array::from_fn(|i| {
                finite(
                    self.edge_color[i] * edge.0[i] + edge.1[i],
                    self.edge_color[i],
                )
            }),
            edge_size: finite(self.edge_size * edge.2 + edge.3, self.edge_size),
            tints,
            ..*self
        }
    }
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

/// The deformer's three streams for a vertex: for an SDEF vertex its
/// centre (with 1 in `w`) and the two points its bones carry, in Celesta's
/// space; zeros for any other.
fn sdef_streams(skinning: &Skinning) -> [[f32; 4]; 3] {
    let Skinning::Sdef {
        weight, c, r0, r1, ..
    } = *skinning
    else {
        return [[0.0; 4]; 3];
    };
    let (c, r0, r1) = (Vec3::from(c), Vec3::from(r0), Vec3::from(r1));
    if !(c.is_finite() && r0.is_finite() && r1.is_finite() && weight.is_finite()) {
        return [[0.0; 4]; 3];
    }
    // As MikuMikuDance (and saba after it) reads C, R0, and R1.
    let between = r0 * weight + r1 * (1.0 - weight);
    let carried = |r: Vec3| point(((c + (c + r - between)) * 0.5).to_array());
    let [x, y, z] = point(c.to_array());
    let (p0, p1) = (carried(r0), carried(r1));
    [
        [x, y, z, 1.0],
        [p0[0], p0[1], p0[2], 0.0],
        [p1[0], p1[1], p1[2], 0.0],
    ]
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

    let mut geometries: Vec<Geometry> = Vec::new();
    let mut materials = Vec::new();
    let mut draws = Vec::new();
    let mut shadings = Vec::new();
    // For each geometry, which of its vertices each of the model's is.
    let mut remaps: Vec<HashMap<u32, u32>> = Vec::new();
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
        // Whether any vertex deforms spherically, and each vertex's
        // streams for the deformer when one does.
        let mut spherical = false;
        let mut streams: [Vec<[f32; 4]>; 3] = Default::default();
        let mut geometry = Geometry {
            joints: Some(Vec::new()),
            weights: Some(Vec::new()),
            attributes: vec![Vec::new(), Vec::new()],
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
                    geometry.attributes[1].push([from.edge_scale, 0.0, 0.0, 0.0]);
                    let sdef = sdef_streams(&from.skinning);
                    spherical |= sdef[0][3] == 1.0;
                    for (stream, value) in streams.iter_mut().zip(sdef) {
                        stream.push(value);
                    }
                    next
                });
                geometry.indices.push(index);
            }
        }

        if spherical {
            geometry.deformer = Some(0);
            geometry.deformer_streams = streams.into();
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
        let shading = Shading {
            diffuse: material.diffuse,
            ambient: material.ambient,
            specular: material.specular,
            specular_power: material.specular_power,
            edge_color: material.edge_color,
            edge_size: material.edge_size,
            tints: Tints::default(),
            sphere_mode: mode,
            toon: toon.is_some(),
            drawn: count > 0,
        };
        materials.push(Material {
            // Every MMD material blends and writes depth, and is drawn in
            // the file's order (`frame` gives every draw one sort point).
            alpha_mode: AlphaMode::Blend {
                depth_write: true,
                queue_offset: 0,
            },
            double_sided: material.no_cull,
            // As the model says, in a space whose shadows are on.
            cast_shadow: material.cast_shadow,
            receive_shadow: material.receive_shadow,
            kind: MaterialKind::Custom(CustomMaterial {
                shader: 0,
                params: shading.params(),
                textures: vec![base, sphere, toon],
                // The edge: the back faces pushed out, behind the surface.
                outline: (material.edge && material.edge_size > 0.0).then(OutlinePass::default),
                requires_tangents: false,
            }),
        });
        shadings.push(shading);
        draws.push(DrawInfo {
            geometry: geometries.len(),
            material: materials.len() - 1,
            skin: Some(0),
        });
        geometries.push(geometry);
        remaps.push(remap);
    }

    // Morphs that move vertices or texture coordinates become morph
    // targets of each geometry they touch; a geometry keeps only those.
    let mut targets: Vec<Vec<usize>> = vec![Vec::new(); geometries.len()];
    let mut material_morphs = Vec::new();
    let mut morph_bytes = 0_usize;
    let mut left_out = 0_usize;
    for (index, morph) in model.morphs.iter().enumerate() {
        if morph_bytes > MORPH_BUDGET && !matches!(morph.offsets, pmx::MorphOffsets::Material(_)) {
            left_out += 1;
            continue;
        }
        match &morph.offsets {
            pmx::MorphOffsets::Vertex(offsets) => {
                for (geometry, remap) in geometries.iter_mut().zip(&remaps) {
                    let mut positions: Option<Vec<[f32; 3]>> = None;
                    for (vertex, offset) in offsets {
                        if let Some(&local) = remap.get(vertex) {
                            let positions = positions
                                .get_or_insert_with(|| vec![[0.0; 3]; geometry.positions.len()]);
                            let moved = point(*offset);
                            for axis in 0..3 {
                                positions[local as usize][axis] += moved[axis];
                            }
                        }
                    }
                    if let Some(positions) = positions {
                        geometry.targets.push(MorphTarget {
                            positions,
                            ..MorphTarget::default()
                        });
                    }
                }
            }
            // The UV, or additional UV 1, which is attribute stream 0;
            // the other additional UVs are not drawn with.
            pmx::MorphOffsets::Uv { channel, offsets } if *channel <= 1 => {
                for (geometry, remap) in geometries.iter_mut().zip(&remaps) {
                    let count = geometry.positions.len();
                    let mut uvs: Option<Vec<[f32; 2]>> = None;
                    let mut stream: Option<Vec<[f32; 4]>> = None;
                    for (vertex, offset) in offsets {
                        let Some(&local) = remap.get(vertex) else {
                            continue;
                        };
                        if *channel == 0 {
                            let uvs = uvs.get_or_insert_with(|| vec![[0.0; 2]; count]);
                            uvs[local as usize][0] += offset[0];
                            uvs[local as usize][1] += offset[1];
                        } else {
                            let stream = stream.get_or_insert_with(|| vec![[0.0; 4]; count]);
                            for (sum, value) in stream[local as usize].iter_mut().zip(offset) {
                                *sum += value;
                            }
                        }
                    }
                    if uvs.is_some() || stream.is_some() {
                        geometry.targets.push(MorphTarget {
                            positions: vec![[0.0; 3]; count],
                            uvs: uvs.unwrap_or_default(),
                            attributes: stream.into_iter().collect(),
                            ..MorphTarget::default()
                        });
                    }
                }
            }
            pmx::MorphOffsets::Material(offsets) => {
                material_morphs.push((index, offsets.clone()));
            }
            _ => {}
        }
        // Whichever geometries just gained a target gained this morph's.
        for (geometry, targets) in geometries.iter().zip(&mut targets) {
            if geometry.targets.len() > targets.len() {
                targets.push(index);
                // As Celesta keeps a target: a position for every vertex,
                // and more for texture coordinates.
                morph_bytes = morph_bytes.saturating_add(geometry.positions.len() * 16);
            }
        }
    }
    if left_out > 0 {
        notices.push(warning(format!(
            "{left_out} morphs are left out: the model's morphs take more than {} MiB",
            MORPH_BUDGET >> 20
        )));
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
            attributes: 2,
        }],
        materials,
        draws,
        color_output: ColorOutput::Encoded,
        deformers: vec![SceneDeformer {
            name: Some("sdef".to_owned()),
            wgsl: SDEF.to_owned(),
            streams: 3,
        }],
    };
    Scene {
        model: scene,
        notices,
        bounds: (least, greatest),
        materials: shadings,
        targets,
        material_morphs,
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

/// A scene of nothing: what a camera or a light that belongs to no model
/// is opened as.
pub fn empty() -> Scene {
    Scene {
        model: SceneModel {
            canvas: CANVAS,
            textures: Vec::new(),
            geometries: Vec::new(),
            skins: Vec::new(),
            shaders: Vec::new(),
            materials: Vec::new(),
            draws: Vec::new(),
            color_output: ColorOutput::Encoded,
            deformers: Vec::new(),
        },
        notices: Vec::new(),
        bounds: ([-1.0, 0.0, -1.0], [1.0, 1.6, 1.0]),
        materials: Vec::new(),
        targets: Vec::new(),
        material_morphs: Vec::new(),
    }
}

/// MikuMikuDance's camera `view` as Celesta's.
pub fn camera(view: &CameraView) -> Camera {
    let (eye, target, up) = view.placed();
    let mirrored = |v: Vec3| Vec3::new(v.x, v.y, -v.z);
    let (eye, target) = (mirrored(eye) * UNIT, mirrored(target) * UNIT);
    // A camera on its target looks along MMD's +Z.
    let target = if eye.distance(target) < 1e-4 {
        eye + Vec3::new(0.0, 0.0, -1.0)
    } else {
        target
    };
    Camera {
        view: Mat4::look_at_rh(eye, target, mirrored(up)).to_cols_array(),
        projection: Projection::Perspective {
            yfov: view.fov.to_radians(),
            near: 0.05,
            far: 500.0,
        },
    }
}

/// A camera at `position` that looks at `target`, both in Celesta's space,
/// with `fov` its vertical field of view in radians.
pub fn placed(position: Vec3, target: Vec3, fov: f32, near: f32, far: f32) -> Camera {
    // A camera straight above or below its target has no "up" of its own.
    let along = (target - position).normalize_or_zero();
    let up = if along.cross(Vec3::Y).length_squared() < 1e-6 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    Camera {
        view: Mat4::look_at_rh(position, target, up).to_cols_array(),
        projection: Projection::Perspective {
            yfov: fov,
            near,
            far,
        },
    }
}

/// A camera before the model, level with `centre` (in Celesta's space),
/// that holds `height` metres around it from top to bottom.
pub fn framed(centre: Vec3, height: f32) -> Camera {
    let distance = height / 2.0 / (FOV / 2.0).tan();
    placed(centre + Vec3::Z * distance, centre, FOV, 0.05, 200.0)
}

/// What a frame is seen with and lit by.
pub struct Staging {
    /// A camera of the motion's; without one the model is seen whole from
    /// the front.
    pub camera: Option<Camera>,
    /// A light's colour and the way it travels, in MMD's space; without
    /// one, MikuMikuDance's own.
    pub light: Option<(Vec3, Vec3)>,
    /// Whether the frame answers with a camera at all, and with a light:
    /// a member of a shared 3D space brings only what it was given.
    pub sees: bool,
    pub lit: bool,
    /// The box that holds the posed model, least corner then greatest, in
    /// Celesta's space: what a space fits its shadow map around.
    pub bounds: Option<([f32; 3], [f32; 3])>,
    /// Whether a model drawn alone shadows itself.
    pub shadow: bool,
    /// The size a model drawn alone is drawn at, when the composition
    /// gives one: the layer's, else the model's 1920 by 1080.
    pub canvas: Option<[f32; 2]>,
}

/// The model with each bone's skinning matrix `skins` (in Celesta's space,
/// one per bone) and each of its morphs at `weights`.
pub fn frame(
    scene: &Scene,
    time: f64,
    skins: Vec<[f32; 16]>,
    weights: &[f32],
    staging: &Staging,
) -> SceneFrame {
    let weight = |morph: usize| weights.get(morph).copied().unwrap_or(0.0);
    let (least, greatest) = scene.bounds;
    let centre: [f32; 3] = std::array::from_fn(|axis| (least[axis] + greatest[axis]) / 2.0);
    let height = (greatest[1] - least[1]).max(0.1);
    let width = (greatest[0] - least[0]).max(0.1);
    // Far enough to hold the model's height, and its width at the
    // canvas's aspect, with a tenth to spare.
    let tangent = (FOV / 2.0).tan();
    let canvas = staging.canvas.unwrap_or(CANVAS);
    let aspect = canvas[0] / canvas[1];
    let distance =
        (height / 2.0).max(width / 2.0 / aspect) * 1.1 / tangent + (greatest[2] - centre[2]);
    let mut view = IDENTITY;
    view[12] = -centre[0];
    view[13] = -centre[1];
    view[14] = -(centre[2] + distance);
    // One skin of every bone, in a scene that has a model.
    let skins = match scene.model.skins.first() {
        Some(skin) => {
            let mut skins = skins;
            skins.resize(skin.joints as usize, IDENTITY);
            vec![skins]
        }
        None => Vec::new(),
    };
    let fitted = Camera {
        view,
        projection: Projection::Perspective {
            yfov: FOV,
            near: 0.05,
            far: 200.0,
        },
    };
    // MikuMikuDance's own light: 154/255 grey, along (−0.5, −1, 0.5).
    let (color, travels) = staging
        .light
        .unwrap_or((Vec3::splat(154.0 / 255.0), Vec3::new(-0.5, -1.0, 0.5)));
    let travels = if travels.length_squared() > 0.0 {
        travels
    } else {
        Vec3::new(-0.5, -1.0, 0.5)
    };
    SceneFrame {
        canvas: staging.canvas,
        camera: staging.sees.then(|| staging.camera.unwrap_or(fitted)),
        lights: staging.lit.then(|| Lights {
            directional: vec![DirectionalLight {
                direction: direction(travels.to_array()),
                // In linear light, as every frame's lights are; the
                // material takes it back to the painted values.
                color: color.to_array().map(|value: f32| {
                    let value = value.clamp(0.0, 1.0);
                    if value <= 0.04045 {
                        value / 12.92
                    } else {
                        ((value + 0.055) / 1.055).powf(2.4)
                    }
                }),
                intensity: 1.0,
            }],
            ambient: [[0.0; 3]; 9],
        }),
        // Around the posed model, or the model at rest.
        shadow: (staging.lit && staging.shadow).then(|| {
            let (min, max) = staging.bounds.unwrap_or(scene.bounds);
            let travels = Vec3::new(travels.x, travels.y, -travels.z);
            ShadowProjection {
                view_projection: shadow::projection(travels, min.into(), max.into())
                    .to_cols_array(),
                size: SHADOW_MAP_SIZE,
            }
        }),
        bounds: staging.bounds.map(|(min, max)| Bounds { min, max }),
        time,
        draws: scene
            .materials
            .iter()
            .enumerate()
            .map(|(index, shading)| {
                // The material morphs that name this material, or all.
                let morphs = scene.material_morphs.iter().flat_map(|(morph, offsets)| {
                    let weight = weight(*morph);
                    offsets
                        .iter()
                        .filter(move |offset| {
                            weight != 0.0
                                && (offset.material < 0 || offset.material as usize == index)
                        })
                        .map(move |offset| (offset, weight))
                });
                let morphed = shading.morphed(morphs);
                DrawState {
                    index,
                    visible: morphed.drawn && morphed.diffuse[3] > 0.0,
                    world: IDENTITY,
                    morph_weights: scene.targets[index]
                        .iter()
                        .map(|morph| weight(*morph))
                        .collect(),
                    // One point for every draw: blended draws that tie on
                    // depth go in the file's order.
                    center: Some(centre),
                    overrides: Default::default(),
                    params: (morphed != *shading).then(|| morphed.params()),
                }
            })
            .collect(),
        skins,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shading() -> Shading {
        Shading {
            diffuse: [0.5, 0.5, 0.5, 1.0],
            ambient: [0.25; 3],
            specular: [0.0; 3],
            specular_power: 5.0,
            edge_color: [0.0, 0.0, 0.0, 1.0],
            edge_size: 1.0,
            tints: Tints::default(),
            sphere_mode: 1.0,
            toon: true,
            drawn: true,
        }
    }

    /// A morph that multiplies leaves what it does not name at 1.
    fn multiplied() -> pmx::MaterialOffset {
        pmx::MaterialOffset {
            material: -1,
            add: false,
            diffuse: [1.0; 4],
            specular: [1.0; 3],
            specular_power: 1.0,
            ambient: [1.0; 3],
            edge_color: [1.0; 4],
            edge_size: 1.0,
            texture: [1.0; 4],
            sphere: [1.0; 4],
            toon: [1.0; 4],
        }
    }

    fn added() -> pmx::MaterialOffset {
        pmx::MaterialOffset {
            material: -1,
            add: true,
            ..Default::default()
        }
    }

    #[test]
    fn material_morphs_tint_the_texture_the_sphere_map_and_the_ramp() {
        let darker = pmx::MaterialOffset {
            texture: [0.5, 1.0, 1.0, 1.0],
            sphere: [1.0, 0.0, 1.0, 1.0],
            ..multiplied()
        };
        let redder = pmx::MaterialOffset {
            texture: [0.25, 0.0, 0.0, 0.0],
            toon: [0.0, 0.0, 1.0, 0.5],
            ..added()
        };
        let morphed = shading().morphed([(&darker, 0.5), (&redder, 1.0)].into_iter());
        assert_eq!(
            morphed.tints.texture,
            ([0.75, 1.0, 1.0, 1.0], [0.25, 0.0, 0.0, 0.0])
        );
        assert_eq!(morphed.tints.sphere, ([1.0, 0.5, 1.0, 1.0], [0.0; 4]));
        assert_eq!(morphed.tints.toon, ([1.0; 4], [0.0, 0.0, 1.0, 0.5]));
        // No morph: nothing is tinted.
        assert_eq!(shading().morphed(std::iter::empty()), shading());
    }

    #[test]
    fn material_morphs_change_the_edge() {
        let thinner = pmx::MaterialOffset {
            edge_size: 0.5,
            edge_color: [1.0, 1.0, 1.0, 0.0],
            ..multiplied()
        };
        let redder = pmx::MaterialOffset {
            edge_size: 0.25,
            edge_color: [1.0, 0.0, 0.0, 0.0],
            ..added()
        };
        let morphed = shading().morphed([(&thinner, 1.0), (&redder, 1.0)].into_iter());
        assert_eq!(morphed.edge_size, 0.75);
        assert_eq!(morphed.edge_color, [1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn the_tints_follow_the_edge_in_the_materials_params() {
        let mut tinted = shading();
        tinted.tints.toon.1 = [0.0, 0.0, 1.0, 0.5];
        let floats: Vec<f32> = tinted
            .params()
            .chunks(4)
            .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
            .collect();
        // Five vectors, then each tint's factor and its sum.
        assert_eq!(floats.len(), 44);
        assert_eq!(floats[20..28], [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(floats[36..44], [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.5]);
    }
}
