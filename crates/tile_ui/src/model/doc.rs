//! Document file types: albums (projects) `.tbalbum`, layouts (album
//! templates) `.tblayout`. Both are JSON inside; plain `.json` files from
//! older versions and the Flutter app still open.

use std::path::Path;

pub const ALBUM_EXT: &str = "tbalbum";
pub const LAYOUT_EXT: &str = "tblayout";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocKind {
    Album,
    Layout,
    /// `.json`: an album or a layout, the content decides.
    Json,
}

/// What a file is, from its extension (any case); `None` = not ours.
pub fn kind_of(path: &str) -> Option<DocKind> {
    let ext = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        ALBUM_EXT => Some(DocKind::Album),
        LAYOUT_EXT => Some(DocKind::Layout),
        "json" => Some(DocKind::Json),
        _ => None,
    }
}

/// The name a Save dialog suggests: the current file's name with `ext`
/// (`album.tileboss.json` → `album.tbalbum`), else `stem.ext`.
pub fn suggest_name(current: Option<&str>, stem: &str, ext: &str) -> String {
    let name = current
        .and_then(|p| Path::new(p).file_name())
        .and_then(|n| n.to_str())
        .unwrap_or(stem);
    let lower = name.to_ascii_lowercase();
    let mut base = name;
    for suffix in [".tileboss.json", ".json", ".tbalbum", ".tblayout"] {
        if lower.ends_with(suffix) && name.len() > suffix.len() {
            base = &name[..name.len() - suffix.len()];
            break;
        }
    }
    format!("{base}.{ext}")
}

/// A saved path gets `ext` when the user typed a name without one.
pub fn ensure_ext(path: &str, ext: &str) -> String {
    let has = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.trim_start_matches('.').contains('.'));
    if has {
        path.to_string()
    } else {
        format!("{path}.{ext}")
    }
}

/// Paths from the command line worth opening: existing files of our kinds.
/// Skips options and anything else a launcher may pass (`-psn_…` on macOS).
pub fn from_args(args: impl IntoIterator<Item = String>) -> Vec<String> {
    args.into_iter()
        .filter(|a| !a.starts_with('-') && kind_of(a).is_some() && Path::new(a).is_file())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(kind_of("/a/b.tbalbum"), Some(DocKind::Album));
        assert_eq!(kind_of("B.TBLAYOUT"), Some(DocKind::Layout));
        assert_eq!(kind_of("x.tileboss.json"), Some(DocKind::Json));
        assert_eq!(kind_of("photo.jpg"), None);
        assert_eq!(kind_of("tbalbum"), None);
    }

    #[test]
    fn suggested_names() {
        assert_eq!(suggest_name(None, "album", ALBUM_EXT), "album.tbalbum");
        assert_eq!(
            suggest_name(Some("/p/Trip.tileboss.json"), "album", ALBUM_EXT),
            "Trip.tbalbum"
        );
        assert_eq!(
            suggest_name(Some("/p/Trip.JSON"), "album", ALBUM_EXT),
            "Trip.tbalbum"
        );
        assert_eq!(
            suggest_name(Some("/p/Trip.tbalbum"), "album", ALBUM_EXT),
            "Trip.tbalbum"
        );
        assert_eq!(
            suggest_name(None, "10x15 mirrored", LAYOUT_EXT),
            "10x15 mirrored.tblayout"
        );
    }

    #[test]
    fn extension_added_only_when_missing() {
        assert_eq!(ensure_ext("/p/trip", ALBUM_EXT), "/p/trip.tbalbum");
        assert_eq!(ensure_ext("/p/trip.json", ALBUM_EXT), "/p/trip.json");
        assert_eq!(ensure_ext("/p.d/trip", ALBUM_EXT), "/p.d/trip.tbalbum");
        assert_eq!(ensure_ext("/p/.trip", ALBUM_EXT), "/p/.trip.tbalbum");
    }

    #[test]
    fn args_filtered() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.tbalbum");
        std::fs::write(&a, "{}").unwrap();
        let a = a.to_string_lossy().into_owned();
        let got = from_args([
            "-psn_0_123".to_string(),
            a.clone(),
            "/nope/missing.tbalbum".into(),
            "/etc/hostname".into(),
        ]);
        assert_eq!(got, vec![a]);
    }
}
