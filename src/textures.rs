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
        // A model's textures are under its own folder.
        if part == ".." {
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
    path.is_file().then_some(path)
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
