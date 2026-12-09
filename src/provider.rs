//! What answers Celesta: opens a model and gives its frames.

use crate::{pmx, scene};
use celesta_plugin::{
    ContentFrame, ContentProvider, ModelId, Notice, NoticeLevel, Opened, PluginError, SpaceInputs,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

/// The plugin's id.
pub const PLUGIN: &str = "celesta-studio.mmd";

fn failed(message: String) -> PluginError {
    PluginError::Failed {
        plugin: PLUGIN.to_owned(),
        message,
    }
}

#[derive(Default)]
pub struct MmdProvider {
    next: u64,
    models: HashMap<ModelId, scene::Scene>,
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
        let bytes =
            std::fs::read(path).map_err(|error| failed(format!("{}: {error}", path.display())))?;
        let model =
            pmx::read(&bytes).map_err(|error| failed(format!("{}: {error}", path.display())))?;
        let folder = path.parent().unwrap_or(std::path::Path::new("."));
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
        self.next += 1;
        let id = ModelId(self.next);
        let content = scene.model.clone().into();
        self.models.insert(id, scene);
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
        _data: &Value,
        _space: Option<&SpaceInputs>,
    ) -> Result<ContentFrame, PluginError> {
        let scene = self
            .models
            .get(&model)
            .ok_or_else(|| failed(format!("no model {}", model.0)))?;
        Ok(scene::rest_frame(scene, time).into())
    }
}
