//! Bone tracks: keyframed turns and moves of a model's bones, on top of
//! the pose and the motions.
//!
//! - **Keys** are bone names as the model has them, each with up to six
//!   axes, each a keyframe animation on the layer's clock. A bone the
//!   model lacks is skipped.
//! - **Turns** are in degrees, after the motions': `q ← q · Ry(yaw) ·
//!   Rx(pitch) · Rz(roll)` in MikuMikuDance's axes. A model at rest faces
//!   −Z with its right toward −X, so a positive yaw turns a head to the
//!   model's right, a positive pitch lifts it to look up, and a positive
//!   roll tilts its top toward the model's right, as `<Vrm>`'s tracks do.
//! - **Moves** (`x`, `y`, `z`) are added to the bone's offset from rest,
//!   in MikuMikuDance's units and axes.
//! - The tracks are sent whole, so the physics steps read them at their
//!   own times: a nod through a track swings the hair.

use crate::skeleton::BonePose;
use celesta_composition::{KeyframeAnimation, Time, keyframe_segment};
use glam::{Quat, Vec3};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// One bone's tracks.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    #[serde(default)]
    pub pitch: Option<KeyframeAnimation<f64>>,
    #[serde(default)]
    pub yaw: Option<KeyframeAnimation<f64>>,
    #[serde(default)]
    pub roll: Option<KeyframeAnimation<f64>>,
    #[serde(default)]
    pub x: Option<KeyframeAnimation<f64>>,
    #[serde(default)]
    pub y: Option<KeyframeAnimation<f64>>,
    #[serde(default)]
    pub z: Option<KeyframeAnimation<f64>>,
}

/// Tracks by bone name.
pub type Tracks = BTreeMap<String, Track>;

/// `seconds` on the layer's clock, to the microsecond.
fn clock(seconds: f64) -> Time {
    Time {
        value: (seconds.max(0.0) * 1e6).round() as i64,
        timescale: 1_000_000,
    }
}

/// What `animation` gives at `time`.
fn value(animation: &KeyframeAnimation<f64>, time: Time) -> Result<f32, String> {
    let (from, to, eased) = keyframe_segment(animation, time).map_err(|error| error.to_string())?;
    let value = (from + (to - from) * eased) as f32;
    if value.is_finite() {
        Ok(value)
    } else {
        Err("a value is not finite".to_owned())
    }
}

impl Track {
    fn axes(&self) -> [(&'static str, &Option<KeyframeAnimation<f64>>); 6] {
        [
            ("pitch", &self.pitch),
            ("yaw", &self.yaw),
            ("roll", &self.roll),
            ("x", &self.x),
            ("y", &self.y),
            ("z", &self.z),
        ]
    }

    /// Turns and moves `pose` by what the track gives `seconds` in. An
    /// axis that cannot be read there leaves the pose as it is: `read`
    /// has refused the tracks a frame could not use.
    pub fn apply(&self, seconds: f64, pose: &mut BonePose) {
        let time = clock(seconds);
        let at = |animation: &Option<KeyframeAnimation<f64>>| {
            animation
                .as_ref()
                .and_then(|animation| value(animation, time).ok())
                .unwrap_or(0.0)
        };
        let turn = Quat::from_rotation_y(at(&self.yaw).to_radians())
            * Quat::from_rotation_x(at(&self.pitch).to_radians())
            * Quat::from_rotation_z(at(&self.roll).to_radians());
        pose.rotation = (pose.rotation * turn).normalize();
        pose.translation += Vec3::new(at(&self.x), at(&self.y), at(&self.z));
    }
}

/// A frame's `tracks`: none when the data has none. Every axis has to
/// read at each of its keyframes.
pub fn read(data: Option<&Value>) -> Result<Tracks, String> {
    let Some(data) = data else {
        return Ok(Tracks::new());
    };
    let tracks: Tracks =
        serde_json::from_value(data.clone()).map_err(|error| format!("tracks: {error}"))?;
    for (bone, track) in &tracks {
        for (axis, animation) in track.axes() {
            let Some(animation) = animation else {
                continue;
            };
            let named = |error: String| format!("tracks.{bone}.{axis}: {error}");
            if animation.keyframes.is_empty() {
                return Err(named("no keyframes".to_owned()));
            }
            for keyframe in &animation.keyframes {
                value(animation, keyframe.time).map_err(named)?;
            }
        }
    }
    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn keys(keys: &[(i64, f64)]) -> Value {
        json!({
            "type": "keyframes",
            "keyframes": keys
                .iter()
                .map(|(frame, value)| json!({ "time": { "value": frame, "timescale": 30 }, "value": value }))
                .collect::<Vec<_>>(),
        })
    }

    fn applied(track: &Track, seconds: f64) -> BonePose {
        let mut pose = BonePose::default();
        track.apply(seconds, &mut pose);
        pose
    }

    #[test]
    fn a_track_turns_a_bone_the_way_its_angles_say() {
        // A model at rest faces −Z, its right toward −X.
        let face = Vec3::NEG_Z;
        let top = Vec3::Y;
        let one = |axis: &str| {
            let tracks = read(Some(&json!({ "頭": { axis: keys(&[(0, 90.0)]) } }))).unwrap();
            applied(&tracks["頭"], 0.0).rotation
        };
        assert!((one("yaw") * face).abs_diff_eq(Vec3::NEG_X, 1e-5));
        assert!((one("pitch") * face).abs_diff_eq(Vec3::Y, 1e-5));
        assert!((one("roll") * top).abs_diff_eq(Vec3::NEG_X, 1e-5));
    }

    #[test]
    fn a_track_is_read_between_its_keyframes_and_held_outside_them() {
        let tracks = read(Some(&json!({
            "センター": { "y": keys(&[(30, 0.0), (60, 4.0)]), "yaw": keys(&[(30, 0.0), (60, 90.0)]) },
        })))
        .unwrap();
        let track = &tracks["センター"];
        assert_eq!(applied(track, 0.5).translation, Vec3::ZERO);
        assert_eq!(applied(track, 1.5).translation, Vec3::new(0.0, 2.0, 0.0));
        assert_eq!(applied(track, 9.0).translation, Vec3::new(0.0, 4.0, 0.0));
        let half = applied(track, 1.5).rotation;
        assert!(half.abs_diff_eq(Quat::from_rotation_y(45_f32.to_radians()), 1e-5));
    }

    #[test]
    fn a_track_adds_to_what_the_motions_give() {
        let tracks = read(Some(
            &json!({ "頭": { "x": keys(&[(0, 1.0)]), "roll": keys(&[(0, 90.0)]) } }),
        ))
        .unwrap();
        let mut pose = BonePose {
            translation: Vec3::new(2.0, 0.0, 0.0),
            rotation: Quat::from_rotation_y(1.0),
        };
        tracks["頭"].apply(0.0, &mut pose);
        assert_eq!(pose.translation, Vec3::new(3.0, 0.0, 0.0));
        let both = Quat::from_rotation_y(1.0) * Quat::from_rotation_z(90_f32.to_radians());
        assert!(pose.rotation.abs_diff_eq(both, 1e-5));
    }

    #[test]
    fn tracks_a_frame_could_not_use_are_refused() {
        assert_eq!(read(None).unwrap(), Tracks::new());
        for bad in [
            json!([]),
            json!({ "頭": { "spin": keys(&[(0, 1.0)]) } }),
            json!({ "頭": { "yaw": 3 } }),
            json!({ "頭": { "yaw": keys(&[]) } }),
            json!({ "頭": { "yaw": { "type": "keyframes", "keyframes": [
                { "time": { "value": 0, "timescale": 0 }, "value": 1.0 },
            ] } } }),
        ] {
            assert!(read(Some(&bad)).is_err(), "{bad}");
        }
    }
}
