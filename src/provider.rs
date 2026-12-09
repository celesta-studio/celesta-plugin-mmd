//! What answers Celesta: opens a model and gives its frames.

use crate::motion::{self, FRAMES_PER_SECOND, Motion};
use crate::physics::{Stepper, World};
use crate::rig::Rig;
use crate::skeleton::{BonePose, Skeleton};
use crate::{pmd, pmx, scene, textures};
use celesta_plugin::{
    ContentFrame, ContentProvider, ModelId, Notice, NoticeLevel, Opened, PluginError, SpaceInputs,
};
use glam::{Quat, Vec3};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The seconds of one physics step.
const STEP: f64 = 1.0 / 60.0;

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

/// What moves a model's bones: the pose and motion it was opened with.
struct Animated {
    skeleton: Skeleton,
    /// Each bone's name, and its name as a VMD writes it.
    names: Vec<(String, Vec<u8>)>,
    /// What a VPD pose gives each bone, by bone.
    pose: Vec<Option<BonePose>>,
    motion: Option<Motion>,
    rig: Rig,
}

impl Animated {
    /// What the pose and the motion give each bone `seconds` in.
    fn poses(&self, seconds: f64) -> Vec<BonePose> {
        let at = seconds.max(0.0) * FRAMES_PER_SECOND;
        self.names
            .iter()
            .zip(&self.pose)
            .map(|((_, vmd), pose)| {
                self.motion
                    .as_ref()
                    .and_then(|motion| motion.bone(vmd, at))
                    .or(*pose)
                    .unwrap_or_default()
            })
            .collect()
    }

    /// The time the world is at after `steps` steps: the first `PREROLL`
    /// hold the motion's start.
    fn time_of(steps: u32) -> f64 {
        f64::from(steps.saturating_sub(PREROLL)) * STEP
    }
}

/// A model that was opened.
struct Loaded {
    scene: scene::Scene,
    animated: Arc<Animated>,
    /// The model's physics, stepped from the motion's start; `None` for
    /// a model with nothing to simulate.
    physics: Option<Stepper<Build, Drive>>,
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
        let path = assets
            .get("model")
            .ok_or_else(|| failed("no `model` asset".to_owned()))?;
        let named = |error: String, path: &Path| failed(format!("{}: {error}", path.display()));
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
        let motion = match assets.get("motion") {
            Some(path) => Some(Motion::read(&read(path)?).map_err(|error| named(error, path))?),
            None => None,
        };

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
            motion,
            rig,
        });
        let physics = (!animated.rig.is_empty()).then(|| {
            // The world starts with every body where the first pose has
            // its bone, at rest.
            let build: Build = {
                let animated = Arc::clone(&animated);
                Box::new(move || {
                    let globals = animated.skeleton.evaluate(&animated.poses(0.0));
                    animated.rig.build(&globals)
                })
            };
            // Before a step, the bodies that follow bones go where the
            // motion has them at the step's end.
            let drive: Drive = {
                let animated = Arc::clone(&animated);
                Box::new(move |world, step| {
                    let seconds = Animated::time_of(step + 1);
                    let globals = animated.skeleton.evaluate(&animated.poses(seconds));
                    animated.rig.drive(world, &globals);
                })
            };
            Stepper::new(build, drive, STEP as f32)
        });

        self.next += 1;
        let id = ModelId(self.next);
        let content = scene.model.clone().into();
        self.models.insert(
            id,
            Loaded {
                scene,
                animated,
                physics,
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
        _space: Option<&SpaceInputs>,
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
        // The pose, then what the motion has keyframes for, then what the
        // composition sets by hand.
        let mut poses = animated.poses(time);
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
        let mut globals = animated.skeleton.evaluate(&poses);
        let simulate = data.get("physics").and_then(Value::as_bool) != Some(false);
        if let (Some(physics), true) = (loaded.physics.as_mut(), simulate) {
            // The last whole step at or before the frame.
            let steps =
                PREROLL.saturating_add((time / STEP).floor().min(f64::from(u32::MAX / 2)) as u32);
            let world = physics.run_to(steps);
            let stepped = animated
                .skeleton
                .evaluate(&animated.poses(Animated::time_of(steps)));
            globals = animated
                .rig
                .carry(&animated.skeleton, world, &stepped, &globals);
        }
        let skins = globals
            .into_iter()
            .enumerate()
            .map(|(bone, global)| scene::skin(animated.skeleton.skinning(bone, global)))
            .collect();
        Ok(scene::frame(&loaded.scene, time, skins).into())
    }
}
