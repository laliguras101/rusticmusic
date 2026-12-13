//! Album art extraction and caching.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use image::{DynamicImage, imageops::FilterType};
use lofty::picture::PictureType;
use lofty::prelude::*;

/// Maximum edge length of decoded artwork. Anything larger is wasted on a
/// terminal and slows down the graphics protocol encoding.
const MAX_EDGE: u32 = 800;

pub enum CoverEvent {
    Ready { track_id: u64, image: DynamicImage },
}

/// Extracts embedded art on a background thread.
///
/// The raw picture bytes are cached per track id so the tag is only parsed
/// once, even if the track is played again in a later session.
pub fn spawn_cover_load(
    track_id: u64,
    track_path: PathBuf,
    cache_dir: PathBuf,
    tx: Sender<CoverEvent>,
) {
    std::thread::Builder::new()
        .name("cover".into())
        .spawn(move || {
            let cache_file = cache_dir.join(format!("{track_id:016x}.cover"));
            let bytes = match std::fs::read(&cache_file) {
                Ok(bytes) => Some(bytes),
                Err(_) => extract_picture(&track_path).inspect(|bytes| {
                    let _ = std::fs::create_dir_all(&cache_dir);
                    let _ = std::fs::write(&cache_file, bytes);
                }),
            };

            let Some(bytes) = bytes else {
                return;
            };
            let Ok(image) = image::load_from_memory(&bytes) else {
                return;
            };
            let image = if image.width().max(image.height()) > MAX_EDGE {
                image.resize(MAX_EDGE, MAX_EDGE, FilterType::Triangle)
            } else {
                image
            };
            let _ = tx.send(CoverEvent::Ready { track_id, image });
        })
        .expect("spawning cover thread");
}

fn extract_picture(path: &Path) -> Option<Vec<u8>> {
    let tagged = lofty::read_from_path(path).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let picture = tag
        .get_picture_type(PictureType::CoverFront)
        .or_else(|| tag.pictures().first())?;
    Some(picture.data().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_tags_yield_no_cover() {
        let dir = std::env::temp_dir().join("rusticmusic-cover-test");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("empty.mp3");
        std::fs::write(&file, b"not really an mp3").unwrap();
        assert!(extract_picture(&file).is_none());
        assert!(extract_picture(Path::new("/does/not/exist")).is_none());
    }
}
