//! What answers Celesta: opens a model and gives its frames.

use crate::motion::{self, FRAMES_PER_SECOND, Motion};
use crate::skeleton::{BonePose, Skeleton};
use crate::{pmd, pmx, scene, textures};
use celesta_plugin::{
    ContentFrame, ContentProvider, ModelId, Notice, NoticeLevel, Opened, PluginError, SpaceInputs,
};
use glam::{Quat, Vec3};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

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

/// A model that was opened, with the pose and motion it was opened with.
struct Loaded {
    scene: scene::Scene,
    skeleton: Skeleton,
    /// Each bone's name, and its name as a VMD writes it.
    names: Vec<(String, Vec<u8>)>,
    /// What a VPD pose gives each bone, by bone.
    pose: Vec<Option<BonePose>>,
    motion: Option<Motion>,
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

        self.next += 1;
        let id = ModelId(self.next);
        let content = scene.model.clone().into();
        self.models.insert(
            id,
            Loaded {
                scene,
                skeleton: Skeleton::new(&model),
                names,
                pose,
                motion,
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
            .get(&model)
            .ok_or_else(|| failed(format!("no model {}", model.0)))?;
        if !time.is_finite() {
            return Err(failed(format!("the time is {time}")));
        }
        let at = time.max(0.0) * FRAMES_PER_SECOND;
        // The pose, then what the motion has keyframes for, then what the
        // composition sets by hand.
        let mut poses: Vec<BonePose> = loaded
            .names
            .iter()
            .zip(&loaded.pose)
            .map(|((_, vmd), pose)| {
                loaded
                    .motion
                    .as_ref()
                    .and_then(|motion| motion.bone(vmd, at))
                    .or(*pose)
                    .unwrap_or_default()
            })
            .collect();
        if let Some(bones) = data.get("bones").and_then(Value::as_object) {
            for (name, set) in bones {
                let Some(bone) = loaded.names.iter().position(|(bone, _)| bone == name) else {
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
        let skins = loaded
            .skeleton
            .evaluate(&poses)
            .into_iter()
            .enumerate()
            .map(|(bone, global)| scene::skin(loaded.skeleton.skinning(bone, global)))
            .collect();
        Ok(scene::frame(&loaded.scene, time, skins).into())
    }
}
