//! Small most-recently-used cache of decoded photos, shared by the preview
//! handles and the exporter so a photo is decoded once.

use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

use image::DynamicImage;

use super::{Result, load};

/// Decoded 50 MP RGB ≈ 150 MB, so keep only a few.
const CAPACITY: usize = 4;

#[derive(Clone, PartialEq)]
struct Key {
    path: String,
    modified: Option<SystemTime>,
    len: u64,
}

/// Most recently used first.
type Entries = Vec<(Key, Arc<DynamicImage>)>;

static CACHE: LazyLock<Mutex<Entries>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn key(path: &str) -> Result<Key> {
    let meta = std::fs::metadata(path)?;
    Ok(Key {
        path: path.to_string(),
        modified: meta.modified().ok(),
        len: meta.len(),
    })
}

/// Decode `path` (EXIF-oriented) or return the cached copy if the file has
/// not changed since.
pub fn load_cached(path: &str) -> Result<Arc<DynamicImage>> {
    let k = key(path)?;
    {
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = cache.iter().position(|(ck, _)| *ck == k) {
            let entry = cache.remove(i);
            let img = entry.1.clone();
            cache.insert(0, entry);
            return Ok(img);
        }
    }
    // Decode outside the lock so other photos stay available meanwhile.
    let img = Arc::new(load(Path::new(path))?);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.retain(|(ck, _)| ck.path != k.path);
    cache.insert(0, (k, img.clone()));
    cache.truncate(CAPACITY);
    Ok(img)
}

#[cfg(test)]
pub(crate) fn clear() {
    CACHE.lock().unwrap().clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    #[test]
    fn returns_same_decode_until_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        RgbImage::from_pixel(4, 3, Rgb([1, 2, 3]))
            .save(&path)
            .unwrap();
        let p = path.to_str().unwrap();

        let a = load_cached(p).unwrap();
        let b = load_cached(p).unwrap();
        assert!(Arc::ptr_eq(&a, &b));

        // Different size → different length → re-decoded.
        RgbImage::from_pixel(8, 3, Rgb([1, 2, 3]))
            .save(&path)
            .unwrap();
        let c = load_cached(p).unwrap();
        assert_eq!(c.width(), 8);
        clear();
    }

    #[test]
    fn missing_file_is_an_error() {
        assert!(load_cached("/nonexistent/x.png").is_err());
    }
}
