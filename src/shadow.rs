//! The shadow map of a model drawn alone: what a shared 3D space fits
//! around its members, fitted around the one model.

use glam::{Mat4, Vec3};

/// What takes a point to the clip space of a light that travels along
/// `travels`, so that the box from `least` to `greatest` is in the map
/// whichever way the light comes: `x` and `y` from −1 to 1, and depth from
/// 0 nearest the light to 1 farthest.
pub fn projection(travels: Vec3, least: Vec3, greatest: Vec3) -> Mat4 {
    let centre = (least + greatest) / 2.0;
    // The ball that holds the box.
    let radius = ((greatest - least).length() / 2.0).max(1e-3);
    let travels = travels.try_normalize().unwrap_or(Vec3::NEG_Y);
    // A light straight down or up has no "up" of its own.
    let up = if travels.cross(Vec3::Y).length_squared() < 1e-6 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let view = Mat4::look_at_rh(centre - travels * radius * 2.0, centre, up);
    Mat4::orthographic_rh(-radius, radius, -radius, radius, radius, radius * 3.0) * view
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corners(least: Vec3, greatest: Vec3) -> Vec<Vec3> {
        (0..8)
            .map(|corner| {
                Vec3::new(
                    if corner & 1 == 0 { least.x } else { greatest.x },
                    if corner & 2 == 0 { least.y } else { greatest.y },
                    if corner & 4 == 0 { least.z } else { greatest.z },
                )
            })
            .collect()
    }

    #[test]
    fn the_box_is_in_the_map_whichever_way_the_light_comes() {
        let (least, greatest) = (Vec3::new(-0.6, 0.0, -0.3), Vec3::new(0.6, 1.7, 0.4));
        for travels in [
            Vec3::new(-0.5, -1.0, -0.5),
            Vec3::NEG_Y,
            Vec3::Y,
            Vec3::X,
            Vec3::new(0.2, 0.1, 1.0),
            Vec3::ZERO,
        ] {
            let matrix = projection(travels, least, greatest);
            for corner in corners(least, greatest) {
                let point = matrix.project_point3(corner);
                assert!(point.is_finite(), "{travels}: {corner} -> {point}");
                assert!(
                    point.x.abs() <= 1.0 && point.y.abs() <= 1.0,
                    "{travels}: {point}"
                );
                assert!((0.0..=1.0).contains(&point.z), "{travels}: {point}");
            }
        }
    }

    #[test]
    fn what_the_light_reaches_first_is_nearest() {
        let matrix = projection(Vec3::NEG_Y, Vec3::splat(-1.0), Vec3::splat(1.0));
        let above = matrix.project_point3(Vec3::new(0.0, 0.5, 0.0)).z;
        let below = matrix.project_point3(Vec3::new(0.0, -0.5, 0.0)).z;
        assert!(above < below, "{above} {below}");
    }

    #[test]
    fn a_box_of_no_size_still_has_a_map() {
        let matrix = projection(Vec3::NEG_Y, Vec3::ONE, Vec3::ONE);
        assert!(matrix.is_finite());
        assert!(matrix.project_point3(Vec3::ONE).is_finite());
    }
}
