//! What answers Celesta: opens a model and gives its frames.

use crate::layers::{self, Placed};
use crate::motion::{self, FRAMES_PER_SECOND, Motion};
use crate::physics::{Stepper, World};
use crate::rig::Rig;
use crate::skeleton::{BonePose, Skeleton};
use crate::tracks::{self, Tracks};
use crate::{pmd, pmx, scene, textures};
use celesta_plugin::{
    Camera, ContentFrame, ContentProvider, ModelId, Notice, NoticeLevel, Opened, PluginError,
    SpaceInputs,
};
use glam::{Quat, Vec3};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The seconds of one physics step.
const STEP: f64 = 1.0 / 60.0;

/// The last whole physics step at or before `seconds`. A frame's time is a
/// frame number over a frame rate, which `/ STEP` can land just below a
/// whole step (123/60 s gives 122.99…): a step is counted when the time
/// is within a millionth of one.
fn steps_at(seconds: f64) -> u32 {
    (seconds / STEP + 1e-6)
        .floor()
        .clamp(0.0, f64::from(u32::MAX / 2)) as u32
}

/// The steps the physics runs holding the first pose before the motion
/// starts, so that hair and skirts have settled when it does: two seconds.
const PREROLL: u32 = 120;

type Build = Box<dyn Fn() -> World + Send>;
type Drive = Box<dyn Fn(&mut World, u32) + Send>;

/// The plugin's id.
pub const PLUGIN: &str = "celesta-studio.mmd";

fn failed(message: String) -> PluginError {
    PluginError::Failed {
        plugin: PLUGIN.to_owned(),
        message,
    }
}

fn read(path: &Path) -> Result<Vec<u8>, PluginError> {
    std::fs::read(path).map_err(|error| failed(format!("{}: {error}", path.display())))
}

/// What moves a model's bones: the pose and the motions it was opened with.
struct Animated {
    skeleton: Skeleton,
    /// Each bone's name, and its name as a VMD writes it.
    names: Vec<(String, Vec<u8>)>,
    /// What a VPD pose gives each bone, by bone.
    pose: Vec<Option<BonePose>>,
    /// The motions, in the order of `clips`.
    motions: Vec<Motion>,
    /// Each motion's asset name: what a frame's data calls it.
    clips: Vec<String>,
    rig: Rig,
    /// The model's morphs, with their names as a VMD writes them.
    morphs: Vec<(pmx::Morph, Vec<u8>)>,
    /// How far the model's surface is from the bones it follows, in
    /// metres: the room a box of the posed bones needs to hold it.
    reach: f32,
}

/// The least room a box of the posed bones is given, in metres: for what
/// morphs and the physics move.
const LEAST_REACH: f32 = 0.35;

/// The farthest any vertex of `model` is from a bone it follows, in
/// metres, and at least `LEAST_REACH`. A vertex stays that near where its
/// bones' turns blend, so a box of the posed bones with this much room
/// holds the posed surface.
fn reach(model: &pmx::Model) -> f32 {
    let mut farthest = 0.0_f32;
    for vertex in &model.vertices {
        let named: &[i32] = match &vertex.skinning {
            pmx::Skinning::Bdef1 { bone } => std::slice::from_ref(bone),
            pmx::Skinning::Bdef2 { bones, .. } | pmx::Skinning::Sdef { bones, .. } => bones,
            pmx::Skinning::Bdef4 { bones, .. } | pmx::Skinning::Qdef { bones, .. } => bones,
        };
        let at = Vec3::from(vertex.position);
        for bone in named {
            let bone = usize::try_from(*bone)
                .ok()
                .and_then(|bone| model.bones.get(bone));
            if let Some(bone) = bone {
                let distance = at.distance(Vec3::from(bone.position));
                if distance.is_finite() {
                    farthest = farthest.max(distance);
                }
            }
        }
    }
    (farthest * scene::UNIT).max(LEAST_REACH)
}

impl Animated {
    /// What the pose, the motions, and the tracks that are `playing` give
    /// each bone `seconds` in, with the motions' bone morphs.
    fn poses(&self, playing: &Playing, seconds: f64) -> Vec<BonePose> {
        let seconds = seconds.max(0.0);
        let placed = &playing.placed;
        let mut poses: Vec<BonePose> = self
            .names
            .iter()
            .zip(&self.pose)
            .map(|((_, vmd), pose)| {
                layers::bone(&self.motions, placed, vmd, seconds, *pose).unwrap_or_default()
            })
            .collect();
        self.bone_morphs(&mut poses, &self.weights(placed, seconds, None));
        for (name, track) in &playing.tracks {
            if let Some(bone) = self.names.iter().position(|(bone, _)| bone == name) {
                track.apply(seconds, &mut poses[bone]);
            }
        }
        poses
    }

    /// For each bone, whether the motions have its IK off `seconds` in.
    fn ik_off(&self, playing: &Playing, seconds: f64) -> Vec<bool> {
        let seconds = seconds.max(0.0);
        self.names
            .iter()
            .map(|(_, vmd)| layers::ik(&self.motions, &playing.placed, vmd, seconds) == Some(false))
            .collect()
    }

    /// Every bone's transform under what is `playing`, `seconds` in.
    fn globals(&self, playing: &Playing, seconds: f64) -> Vec<glam::Mat4> {
        self.skeleton.evaluate_with(
            &self.poses(playing, seconds),
            &self.ik_off(playing, seconds),
        )
    }

    /// Each morph's weight `seconds` in: what the motions key, then what
    /// `set` gives, and a group morph's share added to each morph it
    /// groups.
    fn weights(&self, placed: &[Placed], seconds: f64, set: Option<&Set>) -> Vec<f32> {
        let seconds = seconds.max(0.0);
        let mut weights: Vec<f32> = self
            .morphs
            .iter()
            .map(|(morph, vmd)| {
                let keyed = layers::morph(&self.motions, placed, vmd, seconds).unwrap_or(0.0);
                set.map_or(keyed, |set| set.weight(&morph.name, keyed))
            })
            .collect();
        for (index, (morph, _)) in self.morphs.iter().enumerate() {
            if let pmx::MorphOffsets::Group(grouped) = &morph.offsets {
                let own = weights[index];
                for (other, share) in grouped {
                    let grouped = usize::try_from(*other).ok().filter(|other| *other != index);
                    if let Some(weight) = grouped.and_then(|other| weights.get_mut(other)) {
                        *weight += own * share;
                    }
                }
            }
        }
        weights
    }

    /// Adds what the bone morphs at `weights` give to `poses`.
    fn bone_morphs(&self, poses: &mut [BonePose], weights: &[f32]) {
        for ((morph, _), weight) in self.morphs.iter().zip(weights) {
            let pmx::MorphOffsets::Bone(offsets) = &morph.offsets else {
                continue;
            };
            if *weight == 0.0 {
                continue;
            }
            for offset in offsets {
                let Some(pose) = usize::try_from(offset.bone)
                    .ok()
                    .and_then(|bone| poses.get_mut(bone))
                else {
                    continue;
                };
                let turn = Quat::from_array(offset.rotation);
                if !(turn.is_finite() && turn.length_squared() > 0.0) {
                    continue;
                }
                pose.translation += Vec3::from(offset.translation) * *weight;
                pose.rotation =
                    (pose.rotation * Quat::IDENTITY.slerp(turn.normalize(), *weight)).normalize();
            }
        }
    }

    /// The time the world is at after `steps` steps: the first `PREROLL`
    /// hold the motion's start.
    fn time_of(steps: u32) -> f64 {
        f64::from(steps.saturating_sub(PREROLL)) * STEP
    }
}

/// What a frame's data sets morphs to by hand, over the motions'.
#[derive(Default)]
struct Set<'a> {
    /// By morph name; these win.
    morphs: Option<&'a serde_json::Map<String, Value>>,
    /// The mouth: by morph name, in place of the motions'.
    mouth: Option<&'a serde_json::Map<String, Value>>,
    /// How far the eyes are shut by a blink, and the morph that shuts
    /// them: the motions' own weight shows where it is more.
    blink: Option<(&'a str, f32)>,
}

impl<'a> Set<'a> {
    /// A frame's `morphs`, `mouth`, and `blink`; `None` when it has none.
    fn read(data: &'a Value) -> Option<Self> {
        let set = Self {
            morphs: data.get("morphs").and_then(Value::as_object),
            mouth: data.get("mouth").and_then(Value::as_object),
            blink: data.get("blink").and_then(|blink| {
                let weight = blink.get("weight")?.as_f64()? as f32;
                let morph = blink.get("morph")?.as_str()?;
                weight.is_finite().then_some((morph, weight))
            }),
        };
        (set.morphs.is_some() || set.mouth.is_some() || set.blink.is_some()).then_some(set)
    }

    /// The weight of the morph called `name`, which the motions give
    /// `keyed`.
    fn weight(&self, name: &str, keyed: f32) -> f32 {
        let number = |set: Option<&serde_json::Map<String, Value>>| {
            set.and_then(|set| set.get(name))
                .and_then(Value::as_f64)
                .map(|weight| weight as f32)
                .filter(|weight| weight.is_finite())
        };
        if let Some(weight) = number(self.morphs) {
            return weight;
        }
        if let Some(weight) = number(self.mouth) {
            return weight;
        }
        match self.blink {
            Some((morph, weight)) if morph == name => keyed.max(weight),
            _ => keyed,
        }
    }
}

/// What a frame's data plays on a model over time: sent whole, so the
/// physics steps read it at their own times.
#[derive(Debug, Default, PartialEq)]
struct Playing {
    placed: Vec<Placed>,
    tracks: Tracks,
}

/// The physics of `animated` under what is `placed`, a `Playing`; `None`
/// for a model with nothing to simulate.
fn simulated(animated: &Arc<Animated>, placed: &Arc<Playing>) -> Option<Stepper<Build, Drive>> {
    if animated.rig.is_empty() {
        return None;
    }
    // The world starts with every body where the first pose has its bone,
    // at rest.
    let build: Build = {
        let (animated, placed) = (Arc::clone(animated), Arc::clone(placed));
        Box::new(move || {
            let globals = animated.globals(&placed, 0.0);
            animated.rig.build(&globals)
        })
    };
    // Before a step, the bodies that follow bones go where the motions
    // have them at the step's end.
    let drive: Drive = {
        let (animated, placed) = (Arc::clone(animated), Arc::clone(placed));
        Box::new(move |world, step| {
            let seconds = Animated::time_of(step + 1);
            let globals = animated.globals(&placed, seconds);
            animated.rig.drive(world, &globals);
        })
    };
    Some(Stepper::new(build, drive, STEP as f32))
}

/// Three finite numbers of `value`.
fn triple(value: Option<&Value>) -> Option<Vec3> {
    let numbers = value?.as_array()?;
    let read = |index: usize| numbers.get(index)?.as_f64().map(|number| number as f32);
    let triple = Vec3::new(read(0)?, read(1)?, read(2)?);
    (numbers.len() == 3 && triple.is_finite()).then_some(triple)
}

/// A frame's `camera`: `None` without one; `Some(None)` for the whole
/// model from the front, as without one, but a camera all the same; else
/// the camera it places, or frames the model's head with.
fn view(data: Option<&Value>, animated: &Animated) -> Result<Option<Option<Camera>>, String> {
    let Some(data) = data else {
        return Ok(None);
    };
    if let Some(framing) = data.as_str() {
        // (What is in the middle, above the head bone; the height held.)
        let (above, height) = match framing {
            "full" => return Ok(Some(None)),
            "bust" => (-0.06, 0.7),
            "face" => (0.07, 0.34),
            other => return Err(format!("camera `{other}`: full, bust, or face")),
        };
        // A model without a head is seen whole.
        let head = animated.names.iter().position(|(name, _)| name == "頭");
        return Ok(Some(head.map(|head| {
            let at = animated.skeleton.rest(head) * scene::UNIT;
            scene::framed(Vec3::new(at.x, at.y + above, -at.z), height)
        })));
    }
    let position = triple(data.get("position")).ok_or("camera.position is three numbers")?;
    let target = triple(data.get("target")).ok_or("camera.target is three numbers")?;
    if position.distance(target) < 1e-6 {
        return Err("camera.target is where the camera is".to_owned());
    }
    let number = |key: &str, default: f32| match data.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_f64()
            .map(|value| value as f32)
            .filter(|value| value.is_finite() && *value > 0.0)
            .ok_or(format!("camera.{key} is a number above 0")),
    };
    let (fov, near, far) = (
        number("fov", 30.0)?,
        number("near", 0.05)?,
        number("far", 500.0)?,
    );
    if fov >= 180.0 {
        return Err("camera.fov is less than 180 degrees".to_owned());
    }
    if near >= far {
        return Err("camera.near is less than camera.far".to_owned());
    }
    Ok(Some(Some(scene::placed(
        position,
        target,
        fov.to_radians(),
        near,
        far,
    ))))
}

/// A frame's `canvas`, the size in pixels a model drawn alone is drawn at:
/// `None` without one.
fn canvas(data: Option<&Value>) -> Result<Option<[f32; 2]>, String> {
    let Some(data) = data else {
        return Ok(None);
    };
    let sides = data
        .as_array()
        .filter(|sides| sides.len() == 2)
        .and_then(|sides| {
            let side = |index: usize| sides[index].as_f64().map(|side| side as f32);
            Some([side(0)?, side(1)?])
        })
        .ok_or("canvas is a width and a height")?;
    let longest = celesta_plugin::scene::MAX_SCENE_CANVAS_SIDE;
    if !sides.iter().all(|side| (1.0..=longest).contains(side)) {
        return Err(format!("canvas sides are from 1 to {longest} pixels"));
    }
    Ok(Some(sides))
}

/// A frame's `light`: its colour, as painted values, and the way it
/// travels, in MikuMikuDance's space. `None` without one.
fn light(data: Option<&Value>) -> Result<Option<(Vec3, Vec3)>, String> {
    let Some(data) = data else {
        return Ok(None);
    };
    let travels = triple(data.get("direction"))
        .and_then(Vec3::try_normalize)
        .ok_or("light.direction is three numbers, not all 0")?;
    let color = match data.get("color") {
        None => Vec3::splat(154.0 / 255.0),
        Some(color) => triple(Some(color)).ok_or("light.color is three numbers")?,
    };
    // Celesta's space is MikuMikuDance's with Z the other way.
    Ok(Some((color, Vec3::new(travels.x, travels.y, -travels.z))))
}

/// The most runs a model keeps: as many layers may place one model's
/// motions differently without its physics starting over every frame.
const MAX_RUNS: usize = 4;

/// What frames played on a model, and the physics that has run under it,
/// stepped from the layer's start; `None` for a model with nothing to
/// simulate.
struct Run {
    playing: Arc<Playing>,
    physics: Option<Stepper<Build, Drive>>,
}

/// A model that was opened.
struct Loaded {
    scene: scene::Scene,
    animated: Arc<Animated>,
    /// What the last frames played, the latest first, each with the
    /// physics that has run under it: Celesta opens a model once for every
    /// layer with the same files, and layers that place its motions
    /// differently ask in turn.
    runs: Vec<Run>,
    /// A camera's and a light's motion, when the layer was given one.
    staging: Option<Motion>,
}

#[derive(Default)]
pub struct MmdProvider {
    next: u64,
    models: HashMap<ModelId, Loaded>,
}

impl ContentProvider for MmdProvider {
    fn open(
        &mut self,
        plugin: &str,
        assets: &BTreeMap<String, PathBuf>,
    ) -> Result<Opened, PluginError> {
        if plugin != PLUGIN {
            return Err(PluginError::UnknownPlugin(plugin.to_owned()));
        }
        let named = |error: String, path: &Path| failed(format!("{}: {error}", path.display()));
        let staging = match assets.get("camera") {
            Some(path) => Some(Motion::read(&read(path)?).map_err(|error| named(error, path))?),
            None => None,
        };
        // A model's motion given as the camera's shows nothing through it.
        let unseen: Vec<Notice> = staging
            .iter()
            .filter(|motion| motion.camera(0.0).is_none())
            .map(|_| Notice {
                level: NoticeLevel::Warning,
                message: "the camera's motion has no camera keyframes: what it shows is seen whole from the front, as a model without a camera is"
                    .to_owned(),
            })
            .collect();
        // A camera and a light alone: a scene of nothing, which a shared
        // 3D space sees its members through.
        let Some(path) = assets.get("model") else {
            if staging.is_none() {
                return Err(failed("no `model` asset, and no `camera`".to_owned()));
            }
            self.next += 1;
            let id = ModelId(self.next);
            let scene = scene::empty();
            let content = scene.model.clone().into();
            let model = pmx::Model::default();
            let skeleton = Skeleton::new(&model);
            let rig = Rig::new(&model, &skeleton);
            self.models.insert(
                id,
                Loaded {
                    scene,
                    animated: Arc::new(Animated {
                        skeleton,
                        names: Vec::new(),
                        pose: Vec::new(),
                        motions: Vec::new(),
                        clips: Vec::new(),
                        rig,
                        morphs: Vec::new(),
                        reach: LEAST_REACH,
                    }),
                    runs: Vec::new(),
                    staging,
                },
            );
            return Ok(Opened {
                model: id,
                content,
                notices: unseen,
            });
        };
        let folder = path.parent().unwrap_or(Path::new("."));
        // By what the file is, whatever it is called.
        let bytes = read(path)?;
        let model = if bytes.starts_with(b"Pmd") {
            pmd::read(&bytes, &|name| textures::resolve(folder, name).is_some())
        } else {
            pmx::read(&bytes)
        }
        .map_err(|error| named(error.0, path))?;
        let scene = scene::build(&model, folder);
        // MMD models keep their terms in a readme beside them, and often
        // in the comment.
        let mut notices = vec![Notice {
            level: NoticeLevel::Info,
            message: format!(
                "{}: the model's terms of use are in the files that came with it. Its comment: {}",
                model.name,
                model.comment.trim()
            ),
        }];
        notices.extend(scene.notices.iter().cloned());
        notices.extend(unseen);
        // The morphs a mouth and a blink move unless the composition
        // names others: a frame cannot say that one is missing.
        let lacks = |name: &str| !model.morphs.iter().any(|morph| morph.name == name);
        let vowels: Vec<&str> = ["あ", "い", "う", "え", "お"]
            .into_iter()
            .filter(|vowel| lacks(vowel))
            .collect();
        if !vowels.is_empty() {
            notices.push(Notice {
                level: NoticeLevel::Info,
                message: format!(
                    "the model has no morph {}: `mouth` and `lipSync` leave those vowels out unless `vowelMorphs` names the model's own",
                    vowels.join(", ")
                ),
            });
        }
        if lacks("まばたき") {
            notices.push(Notice {
                level: NoticeLevel::Info,
                message: "the model has no morph まばたき: `blink` does nothing unless `blinkMorph` names the one that shuts its eyes".to_owned(),
            });
        }

        let names: Vec<(String, Vec<u8>)> = model
            .bones
            .iter()
            .map(|bone| (bone.name.clone(), motion::vmd_name(&bone.name)))
            .collect();
        let pose = match assets.get("pose") {
            Some(path) => {
                let read = motion::read_pose(&read(path)?).map_err(|error| named(error, path))?;
                let unknown = read
                    .keys()
                    .filter(|name| !names.iter().any(|(bone, _)| bone == *name))
                    .count();
                if unknown > 0 {
                    notices.push(Notice {
                        level: NoticeLevel::Warning,
                        message: format!("the pose names {unknown} bones the model does not have"),
                    });
                }
                names
                    .iter()
                    .map(|(name, _)| read.get(name).copied())
                    .collect()
            }
            None => vec![None; names.len()],
        };
        // Every other asset is a motion, called what the data calls it.
        let mut motions = Vec::new();
        let mut clips = Vec::new();
        for (name, path) in assets {
            if name.starts_with("motion") {
                motions.push(Motion::read(&read(path)?).map_err(|error| named(error, path))?);
                clips.push(name.clone());
            }
        }

        let skeleton = Skeleton::new(&model);
        let rig = Rig::new(&model, &skeleton);
        if !rig.skipped.is_empty() {
            notices.push(Notice {
                level: NoticeLevel::Warning,
                message: format!(
                    "{} rigid bodies or joints are not simulated; the first: {}",
                    rig.skipped.len(),
                    rig.skipped[0]
                ),
            });
        }
        let animated = Arc::new(Animated {
            skeleton,
            names,
            pose,
            motions,
            clips,
            rig,
            morphs: model
                .morphs
                .iter()
                .map(|morph| (morph.clone(), motion::vmd_name(&morph.name)))
                .collect(),
            reach: reach(&model),
        });
        self.next += 1;
        let id = ModelId(self.next);
        let content = scene.model.clone().into();
        self.models.insert(
            id,
            Loaded {
                scene,
                animated,
                runs: Vec::new(),
                staging,
            },
        );
        Ok(Opened {
            model: id,
            content,
            notices,
        })
    }

    fn frame(
        &mut self,
        model: ModelId,
        time: f64,
        data: &Value,
        space: Option<&SpaceInputs>,
    ) -> Result<ContentFrame, PluginError> {
        let loaded = self
            .models
            .get_mut(&model)
            .ok_or_else(|| failed(format!("no model {}", model.0)))?;
        if !time.is_finite() {
            return Err(failed(format!("the time is {time}")));
        }
        let time = time.max(0.0);
        let animated = Arc::clone(&loaded.animated);
        // Where the frame places the motions, and its tracks. The physics
        // of a run has run under that run's: under others, a new run
        // starts from the layer's start.
        let playing = Playing {
            placed: layers::placed(data.get("motions"), &animated.clips).map_err(failed)?,
            tracks: tracks::read(data.get("tracks")).map_err(failed)?,
        };
        let run = match loaded.runs.iter().position(|run| *run.playing == playing) {
            Some(index) => loaded.runs.remove(index),
            None => {
                let playing = Arc::new(playing);
                Run {
                    physics: simulated(&animated, &playing),
                    playing,
                }
            }
        };
        loaded.runs.insert(0, run);
        loaded.runs.truncate(MAX_RUNS);
        let placed = Arc::clone(&loaded.runs[0].playing);
        // The pose, then what the motions have keyframes for, then what
        // the composition sets by hand. Morphs the composition sets are
        // known for this frame only: the physics steps do not see their
        // bones.
        let set = Set::read(data);
        let weights = animated.weights(&placed.placed, time, set.as_ref());
        let mut poses = animated.poses(&placed, time);
        if set.is_some() {
            let keyed = animated.weights(&placed.placed, time, None);
            let extra: Vec<f32> = weights
                .iter()
                .zip(&keyed)
                .map(|(all, keyed)| all - keyed)
                .collect();
            animated.bone_morphs(&mut poses, &extra);
        }
        if let Some(bones) = data.get("bones").and_then(Value::as_object) {
            for (name, set) in bones {
                let Some(bone) = animated.names.iter().position(|(bone, _)| bone == name) else {
                    continue;
                };
                let numbers = |key: &str, count: usize| -> Option<Vec<f32>> {
                    let values: Vec<f32> = set
                        .get(key)?
                        .as_array()?
                        .iter()
                        .filter_map(|value| value.as_f64().map(|value| value as f32))
                        .collect();
                    (values.len() == count && values.iter().all(|value| value.is_finite()))
                        .then_some(values)
                };
                if let Some(t) = numbers("translation", 3) {
                    poses[bone].translation = Vec3::new(t[0], t[1], t[2]);
                }
                if let Some(r) = numbers("rotation", 4) {
                    let rotation = Quat::from_xyzw(r[0], r[1], r[2], r[3]);
                    if rotation.length_squared() > 0.0 {
                        poses[bone].rotation = rotation.normalize();
                    }
                }
            }
        }
        // The bones before the physics, then where the physics carries
        // its bones, then the bones deformed after the physics on top.
        let ik_off = animated.ik_off(&placed, time);
        let mut posed = animated.skeleton.pose(&poses, &ik_off);
        let mut globals = posed.globals();
        let simulate = data.get("physics").and_then(Value::as_bool) != Some(false);
        if let (Some(physics), true) = (loaded.runs[0].physics.as_mut(), simulate) {
            let steps = PREROLL.saturating_add(steps_at(time));
            let world = physics.run_to(steps);
            let stepped = animated.globals(&placed, Animated::time_of(steps));
            globals = animated
                .rig
                .carry(&animated.skeleton, world, &stepped, &globals);
        }
        let globals = animated.skeleton.finish(&mut posed, globals, &ik_off);
        // The box of the bones where the pose has them, with room for the
        // surface that follows them.
        let margin = animated.reach;
        let mut bounds: Option<([f32; 3], [f32; 3])> = None;
        for global in &globals {
            let at = global.w_axis.truncate();
            if !at.is_finite() {
                continue;
            }
            let at = [at.x * scene::UNIT, at.y * scene::UNIT, -at.z * scene::UNIT];
            let (min, max) = bounds.get_or_insert((at, at));
            for axis in 0..3 {
                min[axis] = min[axis].min(at[axis]);
                max[axis] = max[axis].max(at[axis]);
            }
        }
        let bounds = bounds.map(|(min, max)| {
            (
                min.map(|value| value - margin),
                max.map(|value| value + margin),
            )
        });
        let skins = globals
            .into_iter()
            .enumerate()
            .map(|(bone, global)| scene::skin(animated.skeleton.skinning(bone, global)))
            .collect();
        // Drawn alone, the layer is seen through the motion's camera, or
        // else whole from the front, under the motion's light or
        // MikuMikuDance's own. In a shared 3D space it brings a camera and
        // a light only when it was given their motion: the component
        // declares the offers by the same rule.
        // What the composition sets by hand wins over the motion's.
        let at = time * FRAMES_PER_SECOND;
        let placed = view(data.get("camera"), &animated).map_err(failed)?;
        let lit = light(data.get("light")).map_err(failed)?;
        let moved = loaded.staging.as_ref();
        let staging = scene::Staging {
            sees: space.is_none() || moved.is_some() || placed.is_some(),
            lit: space.is_none() || moved.is_some() || lit.is_some(),
            camera: match placed {
                Some(camera) => camera,
                None => moved
                    .and_then(|motion| motion.camera(at))
                    .map(|view| scene::camera(&view)),
            },
            light: lit.or_else(|| moved.and_then(|motion| motion.light(at))),
            bounds,
            // A shared 3D space has a shadow map of its own.
            shadow: space.is_none()
                && data.get("selfShadow").and_then(Value::as_bool) == Some(true),
            // A member is drawn on its space's canvas.
            canvas: match space {
                Some(_) => None,
                None => canvas(data.get("canvas")).map_err(failed)?,
            },
        };
        let mut frame = scene::frame(&loaded.scene, time, skins, &weights, &staging);
        // A motion may hide the model, as MikuMikuDance's "表示" does.
        let playing = &loaded.runs[0].playing;
        if layers::shown(&animated.motions, &playing.placed, time) == Some(false) {
            for draw in &mut frame.draws {
                draw.visible = false;
            }
        }
        Ok(frame.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::fixtures::vmd;
    use celesta_plugin::SceneFrame;
    use serde_json::json;

    /// A folder of the sample model and motions the tests write, removed
    /// when it goes.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("celesta-plugin-mmd-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            // The hair swings freely from the head, through it.
            let mut model = pmx::fixtures::sample();
            // One vertex is far from every bone.
            model.vertices[0].position[0] = 50.0;
            model.rigid_bodies[0].mask = 0;
            model.rigid_bodies[1].mask = 0;
            model.joints[0].linear_lower = [0.0; 3];
            model.joints[0].linear_upper = [0.0; 3];
            model.joints[0].angular_lower = [-1.5; 3];
            model.joints[0].angular_upper = [1.5; 3];
            model.joints[0].angular_spring = [0.0; 3];
            std::fs::write(path.join("model.pmx"), pmx::fixtures::write(&model)).unwrap();
            // The head nods over a second; the mouth and the eyes move.
            let nod = vmd(
                &[("頭", 0, [0.0; 3], 0.0), ("頭", 30, [0.0, 1.0, 0.0], 1.0)],
                &[("あ", 0, 0.25), ("まばたき", 0, 0.5)],
            );
            std::fs::write(path.join("nod.vmd"), nod).unwrap();
            let lift = vmd(&[("センター", 0, [0.0, 3.0, 0.0], 0.0)], &[]);
            std::fs::write(path.join("lift.vmd"), lift).unwrap();
            Self(path)
        }

        /// The sample model with `motions` (asset name, file).
        fn assets(&self, motions: &[(&str, &str)]) -> BTreeMap<String, PathBuf> {
            let mut assets = BTreeMap::from([("model".to_owned(), self.0.join("model.pmx"))]);
            for (name, file) in motions {
                assets.insert((*name).to_owned(), self.0.join(file));
            }
            assets
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn opened(folder: &Folder, motions: &[(&str, &str)]) -> (MmdProvider, ModelId) {
        let mut provider = MmdProvider::default();
        let opened = provider.open(PLUGIN, &folder.assets(motions)).unwrap();
        (provider, opened.model)
    }

    fn scene(provider: &mut MmdProvider, model: ModelId, time: f64, data: Value) -> SceneFrame {
        match provider.frame(model, time, &data, None).unwrap() {
            ContentFrame::Scene(frame) => frame,
            other => panic!("{other:?}"),
        }
    }

    /// The weight a frame gives the morph called `name`: the sample's
    /// vertex morphs move vertices of its first material.
    fn weight(folder: &Folder, name: &str, data: Value) -> f32 {
        let (mut provider, model) = opened(folder, &[("motion0", "nod.vmd")]);
        let frame = scene(&mut provider, model, 0.0, data);
        let loaded = &provider.models[&model];
        let morph = loaded
            .animated
            .morphs
            .iter()
            .position(|(morph, _)| morph.name == name)
            .unwrap();
        let (draw, target) = loaded
            .scene
            .targets
            .iter()
            .enumerate()
            .find_map(|(draw, targets)| {
                let target = targets.iter().position(|target| *target == morph)?;
                Some((draw, target))
            })
            .unwrap();
        frame.draws[draw].morph_weights[target]
    }

    #[test]
    fn morphs_win_over_the_mouth_which_wins_over_the_motions() {
        let folder = Folder::new("precedence");
        assert_eq!(weight(&folder, "あ", json!({})), 0.25);
        assert_eq!(
            weight(&folder, "あ", json!({ "mouth": { "あ": 0.0 } })),
            0.0
        );
        let both = json!({ "mouth": { "あ": 0.0 }, "morphs": { "あ": 0.75 } });
        assert_eq!(weight(&folder, "あ", both), 0.75);
    }

    #[test]
    fn a_blink_shows_where_the_motions_shut_the_eyes_less() {
        let folder = Folder::new("blink");
        let blink = |weight: f64| json!({ "blink": { "morph": "まばたき", "weight": weight } });
        assert_eq!(weight(&folder, "まばたき", blink(1.0)), 1.0);
        assert_eq!(weight(&folder, "まばたき", blink(0.0)), 0.5);
        // A morph set by hand wins over both.
        let mut set = blink(1.0);
        set["morphs"] = json!({ "まばたき": 0.125 });
        assert_eq!(weight(&folder, "まばたき", set), 0.125);
    }

    #[test]
    fn a_frame_places_the_motions_it_opened_by_their_asset_names() {
        let folder = Folder::new("clips");
        let (mut provider, model) =
            opened(&folder, &[("motion0", "nod.vmd"), ("motion2", "lift.vmd")]);
        let frame =
            |provider: &mut MmdProvider, data: Value| provider.frame(model, 0.5, &data, None);
        assert!(
            frame(
                &mut provider,
                json!({ "motions": [{ "clip": "motion2", "from": 0.25 }] })
            )
            .is_ok()
        );
        for bad in [
            json!({ "motions": [{ "clip": "motion1" }] }),
            json!({ "motions": [{ "clip": "motion0", "fadeIn": -1 }] }),
            json!({ "motions": "all" }),
            json!({ "tracks": { "頭": { "spin": 1 } } }),
        ] {
            assert!(frame(&mut provider, bad.clone()).is_err(), "{bad}");
        }
        // Without `motions`, every motion from the start: the same frame
        // as placing them so.
        let all = json!({ "motions": [{ "clip": "motion0" }, { "clip": "motion2" }] });
        let placed = scene(&mut provider, model, 0.5, all);
        assert_eq!(scene(&mut provider, model, 0.5, json!({})), placed);
        // And not the frame of one motion alone.
        let one = json!({ "motions": [{ "clip": "motion0" }] });
        assert_ne!(scene(&mut provider, model, 0.5, one), placed);
    }

    #[test]
    fn a_frame_is_the_same_whatever_was_played_before_it() {
        let folder = Folder::new("restart");
        let motions = [("motion0", "nod.vmd"), ("motion2", "lift.vmd")];
        let late = json!({ "motions": [{ "clip": "motion0", "from": 0.5, "loop": true }] });
        let tracked = json!({
            "motions": [{ "clip": "motion0" }],
            "tracks": { "頭": { "pitch": { "type": "keyframes", "keyframes": [
                { "time": { "value": 0, "timescale": 30 }, "value": 0.0 },
                { "time": { "value": 30, "timescale": 30 }, "value": 60.0 },
            ] } } },
        });
        let fresh = |data: &Value| {
            let (mut provider, model) = opened(&folder, &motions);
            scene(&mut provider, model, 1.5, data.clone())
        };
        // The physics has run under other motions and tracks, and past
        // the frame.
        let (mut provider, model) = opened(&folder, &motions);
        scene(&mut provider, model, 2.0, json!({}));
        assert_eq!(scene(&mut provider, model, 1.5, late.clone()), fresh(&late));
        scene(&mut provider, model, 3.0, late.clone());
        assert_eq!(
            scene(&mut provider, model, 1.5, tracked.clone()),
            fresh(&tracked)
        );
        // The hair, a bone the physics carries, is where the physics under
        // the frame's own motions and tracks has it.
        let hair = |data: &Value| fresh(data).skins[0][9];
        let plain = json!({ "motions": [{ "clip": "motion0" }] });
        assert_ne!(hair(&late), hair(&json!({})));
        assert_ne!(hair(&tracked), hair(&plain));
        // And not where its bone rests.
        let mut still = plain.clone();
        still["physics"] = json!(false);
        assert_ne!(hair(&plain), hair(&still));
    }

    #[test]
    fn layers_that_share_a_model_keep_their_own_physics() {
        // Celesta opens a model once for every layer with the same files:
        // two layers that place its motions differently ask in turn.
        let folder = Folder::new("shared");
        let (mut provider, model) = opened(&folder, &[("motion0", "nod.vmd")]);
        let first = json!({ "motions": [{ "clip": "motion0" }] });
        let second = json!({ "motions": [{ "clip": "motion0", "from": 0.5 }] });
        scene(&mut provider, model, 1.0, first.clone());
        let run = Arc::clone(&provider.models[&model].runs[0].playing);
        scene(&mut provider, model, 1.0, second.clone());
        scene(&mut provider, model, 1.5, first.clone());
        let runs = &provider.models[&model].runs;
        // The first layer's physics went on from where it was.
        assert!(Arc::ptr_eq(&runs[0].playing, &run));
        assert_eq!(runs.len(), 2);
        // Data that never repeats does not keep every run.
        for from in 1..20 {
            let other = json!({ "motions": [{ "clip": "motion0", "from": from }] });
            scene(&mut provider, model, 0.0, other);
        }
        assert_eq!(provider.models[&model].runs.len(), MAX_RUNS);
    }

    #[test]
    fn a_frames_box_holds_what_is_far_from_every_bone() {
        let folder = Folder::new("box");
        let (mut provider, model) = opened(&folder, &[]);
        let frame = scene(&mut provider, model, 0.0, json!({}));
        let bounds = frame.bounds.unwrap();
        // The sample's first vertex is 4 m to the side of its bones.
        assert!(bounds.max[0] >= 50.0 * scene::UNIT, "{bounds:?}");
        let (least, greatest) = provider.models[&model].scene.bounds;
        for axis in 0..3 {
            assert!(bounds.min[axis] <= least[axis], "{bounds:?}");
            assert!(bounds.max[axis] >= greatest[axis], "{bounds:?}");
        }
    }

    /// Where the camera of `frame` stands and the point of the model it
    /// has in the middle of its view, `ahead` metres before it.
    fn seen(frame: &SceneFrame, ahead: f32) -> (Vec3, Vec3) {
        let camera = frame.camera.as_ref().unwrap();
        let place = glam::Mat4::from_cols_array(&camera.view).inverse();
        let eye = place.w_axis.truncate();
        (eye, place.transform_point3(Vec3::new(0.0, 0.0, -ahead)))
    }

    #[test]
    fn a_camera_stands_where_the_composition_puts_it() {
        let folder = Folder::new("camera-placed");
        let (mut provider, model) = opened(&folder, &[]);
        let data = json!({ "camera": { "position": [1.0, 2.0, 3.0], "target": [1.0, 2.0, 0.0], "fov": 40 } });
        let frame = scene(&mut provider, model, 0.0, data);
        let (eye, middle) = seen(&frame, 3.0);
        assert!(eye.abs_diff_eq(Vec3::new(1.0, 2.0, 3.0), 1e-5), "{eye}");
        assert!(
            middle.abs_diff_eq(Vec3::new(1.0, 2.0, 0.0), 1e-5),
            "{middle}"
        );
        match frame.camera.unwrap().projection {
            celesta_plugin::Projection::Perspective { yfov, .. } => {
                assert!((yfov - 40_f32.to_radians()).abs() < 1e-6)
            }
            other => panic!("{other:?}"),
        }
        for bad in [
            json!({ "camera": "close" }),
            json!({ "camera": { "position": [0, 0, 1] } }),
            json!({ "camera": { "position": [0, 0, 1], "target": [0, 0, 1] } }),
            json!({ "camera": { "position": [0, 0, 1], "target": [0, 0, 0], "fov": 180 } }),
            json!({ "camera": { "position": [0, 0, "far"], "target": [0, 0, 0] } }),
            json!({ "camera": { "position": [0, 0, 1], "target": [0, 0, 0], "near": 2, "far": 1 } }),
            json!({ "light": { "direction": [0, 0, 0] } }),
            json!({ "light": { "direction": [0, -1, 0], "color": [1, 1] } }),
        ] {
            assert!(provider.frame(model, 0.0, &bad, None).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_framing_looks_at_the_head_from_the_front() {
        let folder = Folder::new("camera-framed");
        let (mut provider, model) = opened(&folder, &[]);
        let head = {
            let animated = &provider.models[&model].animated;
            let bone = animated.names.iter().position(|(name, _)| name == "頭");
            let at = animated.skeleton.rest(bone.unwrap()) * scene::UNIT;
            Vec3::new(at.x, at.y, -at.z)
        };
        let distance = |provider: &mut MmdProvider, camera: &str| {
            let frame = scene(provider, model, 0.0, json!({ "camera": camera }));
            let (eye, _) = seen(&frame, 1.0);
            // Before the model, which faces +Z, level with what it frames.
            assert!(eye.z > head.z, "{camera}: {eye}");
            assert!((eye.x - head.x).abs() < 1e-5, "{camera}: {eye}");
            assert!((eye.y - head.y).abs() < 0.2, "{camera}: {eye}");
            eye.z - head.z
        };
        let (face, bust) = (
            distance(&mut provider, "face"),
            distance(&mut provider, "bust"),
        );
        assert!(face < bust, "{face} {bust}");
        // The whole model, as without a camera.
        let whole = scene(&mut provider, model, 0.0, json!({ "camera": "full" }));
        assert_eq!(
            whole.camera,
            scene(&mut provider, model, 0.0, json!({})).camera
        );
    }

    #[test]
    fn a_frame_reaches_every_whole_step_before_it() {
        for fps in [24_u32, 25, 30, 50, 60, 120] {
            for frame in 0..20_000_u32 {
                let expected = u64::from(frame) * 60 / u64::from(fps);
                let seconds = f64::from(frame) / f64::from(fps);
                assert_eq!(
                    u64::from(steps_at(seconds)),
                    expected,
                    "frame {frame} at {fps}"
                );
            }
        }
        assert_eq!(steps_at(-1.0), 0);
        assert_eq!(steps_at(f64::MAX), u32::MAX / 2);
    }

    #[test]
    fn a_model_drawn_alone_is_drawn_at_the_size_the_composition_gives() {
        let folder = Folder::new("canvas");
        let (mut provider, model) = opened(&folder, &[]);
        let frame = scene(&mut provider, model, 0.0, json!({ "canvas": [960, 540] }));
        assert_eq!(frame.canvas, Some([960.0, 540.0]));
        // Seen whole from the front at any aspect: a square canvas is
        // seen from further away than a wide one, to hold the model's
        // width.
        let mut distance = |canvas: Value| {
            let frame = scene(&mut provider, model, 0.0, json!({ "canvas": canvas }));
            seen(&frame, 1.0).0.z
        };
        let (square, wide) = (distance(json!([540, 540])), distance(json!([1920, 1080])));
        assert!(square > wide, "{square} {wide}");
        // Without one, Celesta's default; in a space, the space's.
        assert_eq!(scene(&mut provider, model, 0.0, json!({})).canvas, None);
        let space = SpaceInputs {
            canvas: [640.0, 480.0],
            camera: None,
            lights: None,
        };
        let member = provider
            .frame(model, 0.0, &json!({ "canvas": [960, 540] }), Some(&space))
            .unwrap();
        let ContentFrame::Scene(member) = member else {
            panic!("a scene");
        };
        assert_eq!(member.canvas, None);
        for bad in [
            json!({ "canvas": [0, 540] }),
            json!({ "canvas": [960] }),
            json!({ "canvas": [20000, 540] }),
            json!({ "canvas": "wide" }),
        ] {
            assert!(provider.frame(model, 0.0, &bad, None).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_light_travels_the_way_the_composition_says() {
        let folder = Folder::new("light");
        let (mut provider, model) = opened(&folder, &[]);
        let data = json!({ "light": { "direction": [0.0, -2.0, 0.0], "color": [1.0, 0.5, 0.0] } });
        let lights = scene(&mut provider, model, 0.0, data).lights.unwrap();
        let light = &lights.directional[0];
        assert!(Vec3::from(light.direction).abs_diff_eq(Vec3::NEG_Y, 1e-5));
        // In linear light, from the painted values.
        assert_eq!(light.color[0], 1.0);
        assert!((light.color[1] - 0.21404114).abs() < 1e-5);
        assert_eq!(light.color[2], 0.0);
    }

    #[test]
    fn a_member_of_a_space_brings_only_what_it_was_given() {
        let folder = Folder::new("member");
        let (mut provider, model) = opened(&folder, &[]);
        let space = SpaceInputs {
            canvas: [1920.0, 1080.0],
            camera: None,
            lights: None,
        };
        let mut member = |data: Value| match provider.frame(model, 0.0, &data, Some(&space)) {
            Ok(ContentFrame::Scene(frame)) => (frame.camera.is_some(), frame.lights.is_some()),
            other => panic!("{other:?}"),
        };
        assert_eq!(member(json!({})), (false, false));
        assert_eq!(member(json!({ "camera": "face" })), (true, false));
        assert_eq!(
            member(json!({ "light": { "direction": [0, -1, 0] } })),
            (false, true)
        );
    }

    #[test]
    fn a_motion_switches_ik_off_and_hides_the_model() {
        use crate::motion::fixtures::switched;
        let folder = Folder::new("switches");
        // The left leg's IK bone lifted, with its IK on, then off, and the
        // model hidden from the second on.
        let lifted = || vmd(&[("左足ＩＫ", 0, [0.0, 2.0, -1.0], 0.0)], &[]);
        std::fs::write(folder.0.join("on.vmd"), lifted()).unwrap();
        let off = switched(
            lifted(),
            &[
                (0, true, &[("左足ＩＫ", false)]),
                (30, false, &[("左足ＩＫ", false)]),
            ],
        );
        std::fs::write(folder.0.join("off.vmd"), off).unwrap();
        let frame = |file: &str, time: f64| {
            let (mut provider, model) = opened(&folder, &[("motion0", file)]);
            scene(&mut provider, model, time, json!({ "physics": false }))
        };
        // The ankle is the sample's sixth bone, the knee its fifth.
        let (on, off) = (frame("on.vmd", 0.0), frame("off.vmd", 0.0));
        assert_ne!(on.skins[0][4], scene::skin(glam::Mat4::IDENTITY));
        assert_eq!(off.skins[0][4], scene::skin(glam::Mat4::IDENTITY));
        assert_eq!(off.skins[0][5], scene::skin(glam::Mat4::IDENTITY));
        assert!(off.draws.iter().any(|draw| draw.visible));
        assert!(frame("off.vmd", 1.0).draws.iter().all(|draw| !draw.visible));
        assert!(frame("on.vmd", 1.0).draws.iter().any(|draw| draw.visible));
    }

    #[test]
    fn the_morphs_a_mouth_and_a_blink_need_are_noticed_when_missing() {
        // The sample has `まばたき` and `あ`, and no other vowel.
        let folder = Folder::new("names");
        let mut provider = MmdProvider::default();
        let opened = provider.open(PLUGIN, &folder.assets(&[])).unwrap();
        let notice = opened
            .notices
            .iter()
            .find(|notice| notice.message.contains("vowelMorphs"))
            .expect("a notice about the mouth's morphs");
        for missing in ["い", "う", "え", "お"] {
            assert!(notice.message.contains(missing), "{}", notice.message);
        }
        assert!(!notice.message.contains("あ"), "{}", notice.message);
        assert!(
            !opened
                .notices
                .iter()
                .any(|notice| notice.message.contains("blinkMorph"))
        );
    }

    #[test]
    fn a_cameras_motion_without_a_camera_is_noticed() {
        let folder = Folder::new("camera");
        let mut provider = MmdProvider::default();
        let opened = provider
            .open(PLUGIN, &folder.assets(&[("camera", "nod.vmd")]))
            .unwrap();
        let warned = |notices: &[Notice]| {
            notices
                .iter()
                .any(|notice| notice.message.contains("no camera keyframes"))
        };
        assert!(warned(&opened.notices));
        let plain = provider.open(PLUGIN, &folder.assets(&[])).unwrap();
        assert!(!warned(&plain.notices));
    }
}
