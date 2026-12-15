//! Several motions on one model. Each is placed on the layer's clock and
//! plays from there on: once, holding its last keyframe, or looping. Where
//! they overlap, a later one replaces the bones and morphs it has keyframes
//! for and leaves the rest, as MikuMikuDance's users combine a body, a
//! face, and a lip-sync motion. While it fades in, what it replaces blends
//! into it.

use crate::motion::{FRAMES_PER_SECOND, Motion};
use crate::skeleton::BonePose;
use serde_json::Value;

/// A motion placed on the layer's clock, in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// Which of the layer's motions.
    pub clip: usize,
    pub from: f64,
    pub looped: bool,
    pub fade_in: f64,
}

impl Placed {
    /// The frame of `clip` that `seconds` on the layer's clock reads, and
    /// how much of it shows; `None` before it starts.
    fn read(&self, clip: &Motion, seconds: f64) -> Option<(f64, f32)> {
        let since = seconds - self.from;
        if since < 0.0 {
            return None;
        }
        let length = f64::from(clip.last_frame) / FRAMES_PER_SECOND;
        let at = if self.looped && length > 0.0 {
            since % length
        } else {
            since
        };
        let shown = if since < self.fade_in {
            (since / self.fade_in) as f32
        } else {
            1.0
        };
        Some((at * FRAMES_PER_SECOND, shown))
    }
}

/// What the motions give the bone a VMD calls `name`, `seconds` in, over
/// `base`; `None` when neither they nor `base` say.
pub fn bone(
    clips: &[Motion],
    placed: &[Placed],
    name: &[u8],
    seconds: f64,
    base: Option<BonePose>,
) -> Option<BonePose> {
    let mut pose = base;
    for entry in placed {
        let Some(clip) = clips.get(entry.clip) else {
            continue;
        };
        let Some((frame, shown)) = entry.read(clip, seconds) else {
            continue;
        };
        let Some(keyed) = clip.bone(name, frame) else {
            continue;
        };
        let below = pose.unwrap_or_default();
        pose = Some(BonePose {
            translation: below.translation.lerp(keyed.translation, shown),
            rotation: below.rotation.slerp(keyed.rotation, shown).normalize(),
        });
    }
    pose
}

/// What the motions give the morph a VMD calls `name`, `seconds` in.
pub fn morph(clips: &[Motion], placed: &[Placed], name: &[u8], seconds: f64) -> Option<f32> {
    let mut weight = None;
    for entry in placed {
        let Some(clip) = clips.get(entry.clip) else {
            continue;
        };
        let Some((frame, shown)) = entry.read(clip, seconds) else {
            continue;
        };
        let Some(keyed) = clip.morph(name, frame) else {
            continue;
        };
        let below = weight.unwrap_or(0.0);
        weight = Some(below + (keyed - below) * shown);
    }
    weight
}

/// What `read` gives of the latest motion that says, `seconds` in: a
/// switch is whole, so a fade does not blend it.
fn switched(
    clips: &[Motion],
    placed: &[Placed],
    seconds: f64,
    read: impl Fn(&Motion, f64) -> Option<bool>,
) -> Option<bool> {
    placed
        .iter()
        .filter_map(|entry| {
            let clip = clips.get(entry.clip)?;
            let (frame, _) = entry.read(clip, seconds)?;
            read(clip, frame)
        })
        .next_back()
}

/// Whether the motions have the IK of the bone a VMD calls `name` on,
/// `seconds` in; `None` when none of them switches it.
pub fn ik(clips: &[Motion], placed: &[Placed], name: &[u8], seconds: f64) -> Option<bool> {
    switched(clips, placed, seconds, |clip, frame| clip.ik(name, frame))
}

/// Whether the motions show the model, `seconds` in; `None` when none of
/// them says.
pub fn shown(clips: &[Motion], placed: &[Placed], seconds: f64) -> Option<bool> {
    switched(clips, placed, seconds, Motion::shown)
}

/// The motions as a frame's data places them (`motions`: each a `clip`,
/// one of `names`, with `from` and `fadeIn` in seconds and `loop`); every
/// clip from the start when the data does not say.
pub fn placed(data: Option<&Value>, names: &[String]) -> Result<Vec<Placed>, String> {
    let Some(data) = data else {
        return Ok((0..names.len())
            .map(|clip| Placed {
                clip,
                from: 0.0,
                looped: false,
                fade_in: 0.0,
            })
            .collect());
    };
    let entries = data
        .as_array()
        .ok_or("`motions` is a list of motions".to_owned())?;
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let name = entry.get("clip").and_then(Value::as_str);
            let clip = name
                .and_then(|name| names.iter().position(|clip| clip == name))
                .ok_or(format!(
                    "motion {index}'s clip is not a motion the layer opened"
                ))?;
            let seconds = |key: &str| match entry.get(key) {
                None => Ok(0.0),
                Some(value) => value
                    .as_f64()
                    .filter(|value| value.is_finite())
                    .ok_or(format!("motion {index}'s {key} is not a finite number")),
            };
            let fade_in = seconds("fadeIn")?;
            if fade_in < 0.0 {
                return Err(format!("motion {index}'s fadeIn is less than 0"));
            }
            Ok(Placed {
                clip,
                from: seconds("from")?,
                looped: entry.get("loop").and_then(Value::as_bool) == Some(true),
                fade_in,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::fixtures::motion;
    use crate::motion::vmd_name;
    use glam::{Quat, Vec3};
    use serde_json::json;

    fn at(clip: usize, from: f64) -> Placed {
        Placed {
            clip,
            from,
            looped: false,
            fade_in: 0.0,
        }
    }

    fn x(clips: &[Motion], placed: &[Placed], name: &str, seconds: f64) -> Option<f32> {
        bone(clips, placed, &vmd_name(name), seconds, None).map(|pose| pose.translation.x)
    }

    #[test]
    fn a_later_motion_replaces_the_bones_it_keys_and_leaves_the_rest() {
        let body = motion(
            &[
                ("頭", 0, [1.0, 0.0, 0.0], 0.0),
                ("右腕", 0, [2.0, 0.0, 0.0], 0.0),
            ],
            &[("あ", 0, 0.25), ("まばたき", 0, 1.0)],
        );
        let face = motion(&[("頭", 0, [5.0, 0.0, 0.0], 0.0)], &[("あ", 0, 0.75)]);
        let clips = [body, face];
        let placed = [at(0, 0.0), at(1, 0.0)];
        assert_eq!(x(&clips, &placed, "頭", 0.0), Some(5.0));
        assert_eq!(x(&clips, &placed, "右腕", 0.0), Some(2.0));
        assert_eq!(x(&clips, &placed, "左腕", 0.0), None);
        assert_eq!(morph(&clips, &placed, &vmd_name("あ"), 0.0), Some(0.75));
        assert_eq!(
            morph(&clips, &placed, &vmd_name("まばたき"), 0.0),
            Some(1.0)
        );
        assert_eq!(morph(&clips, &placed, &vmd_name("い"), 0.0), None);
    }

    #[test]
    fn a_bone_no_motion_keys_keeps_its_pose() {
        let pose = BonePose {
            translation: Vec3::new(0.0, 3.0, 0.0),
            rotation: Quat::from_rotation_z(0.5),
        };
        let clips = [motion(&[("頭", 0, [1.0, 0.0, 0.0], 0.0)], &[])];
        let placed = [at(0, 0.0)];
        let name = vmd_name("右腕");
        assert_eq!(bone(&clips, &placed, &name, 1.0, Some(pose)), Some(pose));
    }

    #[test]
    fn a_motion_starts_at_its_from_and_reads_its_own_time() {
        let first = motion(&[("頭", 0, [1.0, 0.0, 0.0], 0.0)], &[]);
        let second = motion(
            &[
                ("頭", 0, [10.0, 0.0, 0.0], 0.0),
                ("頭", 30, [20.0, 0.0, 0.0], 0.0),
            ],
            &[],
        );
        let clips = [first, second];
        let placed = [at(0, 0.0), at(1, 2.0)];
        assert_eq!(x(&clips, &placed, "頭", 1.99), Some(1.0));
        assert_eq!(x(&clips, &placed, "頭", 2.0), Some(10.0));
        assert_eq!(x(&clips, &placed, "頭", 2.5), Some(15.0));
        // Its last keyframe holds.
        assert_eq!(x(&clips, &placed, "頭", 9.0), Some(20.0));
    }

    #[test]
    fn a_fade_blends_from_what_the_motion_replaces() {
        let first = motion(&[("頭", 0, [1.0, 0.0, 0.0], 0.0)], &[("あ", 0, 1.0)]);
        let second = motion(&[("頭", 0, [3.0, 0.0, 0.0], 1.0)], &[("あ", 0, 0.0)]);
        let clips = [first, second];
        let placed = [
            at(0, 0.0),
            Placed {
                fade_in: 2.0,
                ..at(1, 4.0)
            },
        ];
        assert_eq!(x(&clips, &placed, "頭", 4.0), Some(1.0));
        assert_eq!(x(&clips, &placed, "頭", 5.0), Some(2.0));
        assert_eq!(x(&clips, &placed, "頭", 6.0), Some(3.0));
        let turn = bone(&clips, &placed, &vmd_name("頭"), 5.0, None)
            .unwrap()
            .rotation;
        assert!(turn.abs_diff_eq(Quat::from_rotation_z(0.5), 1e-5));
        assert_eq!(morph(&clips, &placed, &vmd_name("あ"), 4.5), Some(0.75));
        // With nothing below, from the rest pose.
        let alone = [Placed {
            fade_in: 2.0,
            ..at(1, 0.0)
        }];
        assert_eq!(x(&clips, &alone, "頭", 1.0), Some(1.5));
    }

    #[test]
    fn a_loop_repeats_the_motion() {
        let clips = [motion(
            &[
                ("頭", 0, [0.0, 0.0, 0.0], 0.0),
                ("頭", 30, [30.0, 0.0, 0.0], 0.0),
            ],
            &[],
        )];
        let looped = [Placed {
            looped: true,
            ..at(0, 1.0)
        }];
        assert_eq!(x(&clips, &looped, "頭", 1.5), Some(15.0));
        assert_eq!(x(&clips, &looped, "頭", 2.5), Some(15.0));
        assert_eq!(x(&clips, &looped, "頭", 7.5), Some(15.0));
        // A motion of one keyframe has nothing to repeat.
        let still = [motion(&[("頭", 0, [4.0, 0.0, 0.0], 0.0)], &[])];
        assert_eq!(x(&still, &looped, "頭", 9.0), Some(4.0));
    }

    #[test]
    fn the_latest_motion_that_switches_says() {
        use crate::motion::fixtures::{switched, vmd};
        let name = vmd_name("左足ＩＫ");
        let body = Motion::read(&switched(
            vmd(&[("頭", 0, [0.0; 3], 0.0)], &[]),
            &[(0, true, &[("左足ＩＫ", false)])],
        ))
        .unwrap();
        let plain = motion(&[("頭", 0, [0.0; 3], 0.0)], &[]);
        let other = Motion::read(&switched(
            vmd(&[("頭", 0, [0.0; 3], 0.0)], &[]),
            &[(0, false, &[("左足ＩＫ", true)])],
        ))
        .unwrap();
        let clips = [body, plain, other];
        // A later motion that does not switch leaves the earlier one's.
        let placed = [at(0, 0.0), at(1, 0.0)];
        assert_eq!(ik(&clips, &placed, &name, 1.0), Some(false));
        assert_eq!(shown(&clips, &placed, 1.0), Some(true));
        // One that does takes over from its start, whole while it fades.
        let placed = [
            at(0, 0.0),
            Placed {
                fade_in: 4.0,
                ..at(2, 2.0)
            },
        ];
        assert_eq!(ik(&clips, &placed, &name, 1.9), Some(false));
        assert_eq!(ik(&clips, &placed, &name, 2.0), Some(true));
        assert_eq!(shown(&clips, &placed, 2.0), Some(false));
        assert_eq!(ik(&clips, &[at(1, 0.0)], &name, 0.0), None);
        assert_eq!(shown(&clips, &[at(1, 0.0)], 0.0), None);
    }

    #[test]
    fn data_places_the_motions() {
        let names = ["motion0".to_owned(), "motion2".to_owned()];
        // Without `motions`, every clip from the start.
        assert_eq!(placed(None, &names).unwrap(), [at(0, 0.0), at(1, 0.0)]);
        let data = json!([
            { "clip": "motion2", "from": 1.5, "loop": true, "fadeIn": 0.5 },
            { "clip": "motion0" },
        ]);
        assert_eq!(
            placed(Some(&data), &names).unwrap(),
            [
                Placed {
                    clip: 1,
                    from: 1.5,
                    looped: true,
                    fade_in: 0.5
                },
                at(0, 0.0)
            ]
        );
        assert_eq!(placed(Some(&json!([])), &names).unwrap(), []);
        for bad in [
            json!({}),
            json!([{ "clip": "motion1" }]),
            json!([{ "from": 0 }]),
            json!([{ "clip": "motion0", "from": "soon" }]),
            json!([{ "clip": "motion0", "fadeIn": -1 }]),
        ] {
            assert!(placed(Some(&bad), &names).is_err(), "{bad}");
        }
    }
}
