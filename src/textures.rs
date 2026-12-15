//! The textures a model names: found beside the model as MMD finds them,
//! and decoded here, since the formats models come with (BMP, TGA, DDS,
//! and `.sph`/`.spa`, which are images under another name) are not ones
//! Celesta decodes.

use std::path::{Path, PathBuf};

/// A decoded texture: RGBA, straight alpha, rows from the top.
#[derive(Clone, Debug, PartialEq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The file `name` (a path as a model writes it: relative, with `\` or
/// `/`) names under `folder`, matched without regard to letter case, as
/// on the Windows the model was made on. `None` when there is none.
pub fn resolve(folder: &Path, name: &str) -> Option<PathBuf> {
    let mut path = folder.to_path_buf();
    for part in name
        .split(['\\', '/'])
        .filter(|part| !part.is_empty() && *part != ".")
    {
        // A model's textures are under its own folder: no step out of it,
        // and nothing that is a drive or a root on any system.
        let plain = matches!(
            Path::new(part).components().collect::<Vec<_>>().as_slice(),
            [std::path::Component::Normal(_)]
        );
        if !plain || part.contains(':') {
            return None;
        }
        let exact = path.join(part);
        path = if exact.exists() {
            exact
        } else {
            let wanted = part.to_lowercase();
            std::fs::read_dir(&path)
                .ok()?
                .filter_map(|entry| entry.ok())
                .find(|entry| entry.file_name().to_string_lossy().to_lowercase() == wanted)?
                .path()
        };
    }
    // Whatever a link beside the model points to, the file is under the
    // model's folder.
    let inside = path
        .canonicalize()
        .ok()
        .zip(folder.canonicalize().ok())
        .is_some_and(|(file, folder)| file.starts_with(folder));
    (inside && path.is_file()).then_some(path)
}

/// Decodes the image at `path`, whatever its name says it is.
pub fn decode(path: &Path) -> Result<Pixels, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    // By what the bytes are; a TGA has no signature, so by its name then.
    let format = image::guess_format(&bytes).ok().or_else(|| {
        let extension = path.extension()?.to_str()?.to_lowercase();
        (extension == "tga").then_some(image::ImageFormat::Tga)
    });
    let image = match format {
        Some(format) => image::load_from_memory_with_format(&bytes, format),
        None => image::load_from_memory(&bytes),
    }
    .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(pixels(image))
}

/// Decodes an image in memory.
pub fn decode_bytes(bytes: &[u8]) -> Result<Pixels, String> {
    image::load_from_memory(bytes)
        .map(pixels)
        .map_err(|error| error.to_string())
}

fn pixels(image: image::DynamicImage) -> Pixels {
    let image = image.into_rgba8();
    Pixels {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_texture_is_found_under_the_models_folder_only() {
        let root =
            std::env::temp_dir().join(format!("celesta-mmd-textures-{}", std::process::id()));
        let folder = root.join("model");
        std::fs::create_dir_all(folder.join("Tex")).unwrap();
        std::fs::write(folder.join("Tex/Face.PNG"), b"x").unwrap();
        std::fs::write(root.join("secret.png"), b"x").unwrap();
        // As a model writes it: backslashes, and any letter case.
        let found = resolve(&folder, "tex\\face.png").unwrap();
        assert_eq!(std::fs::read(found).unwrap(), b"x");
        assert!(resolve(&folder, "./tex/face.png").is_some());
        assert_eq!(resolve(&folder, "tex/missing.png"), None);
        // Nothing outside the folder, however it is named.
        assert_eq!(resolve(&folder, "..\\secret.png"), None);
        assert_eq!(resolve(&folder, "tex/../../secret.png"), None);
        assert_eq!(resolve(&folder, "C:\\secret.png"), None);
        let absolute = root.join("secret.png");
        assert_eq!(resolve(&folder, absolute.to_str().unwrap()), None);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("secret.png"), folder.join("link.png")).unwrap();
            assert_eq!(resolve(&folder, "link.png"), None);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
