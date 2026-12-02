//! Persisted settings (`settings.json`) and the saved template library
//! (`templates.json`), in the same folder and format as the Flutter app
//! (`$XDG_DATA_HOME/dev.tileboss.tile_boss`), so both share them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use tile_core::export::{DEFAULT_PHOTOS_AT_ONCE, ExportSettings, MAX_PHOTOS_AT_ONCE, OutputFormat};
use tile_core::layout::AlbumTemplate;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn name(self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }

    pub fn parse(s: &str) -> Option<ThemeMode> {
        match s {
            "system" => Some(ThemeMode::System),
            "light" => Some(ThemeMode::Light),
            "dark" => Some(ThemeMode::Dark),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThumbSize {
    Small,
    Medium,
    Large,
}

impl ThumbSize {
    /// Grid tile width in px.
    pub fn extent(self) -> i32 {
        match self {
            ThumbSize::Small => 120,
            ThumbSize::Medium => 170,
            ThumbSize::Large => 240,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ThumbSize::Small => "small",
            ThumbSize::Medium => "medium",
            ThumbSize::Large => "large",
        }
    }

    pub const ALL: [ThumbSize; 3] = [ThumbSize::Small, ThumbSize::Medium, ThumbSize::Large];
}

#[derive(Debug, Clone, PartialEq)]
pub struct PickerSettings {
    /// Built-in browser with previews instead of the system file dialog.
    pub built_in: bool,
    pub thumb_size: ThumbSize,
    pub show_hidden: bool,
}

impl Default for PickerSettings {
    fn default() -> Self {
        PickerSettings {
            built_in: true,
            thumb_size: ThumbSize::Medium,
            show_hidden: false,
        }
    }
}

/// What a file dialog is for; each remembers its own last folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogKind {
    Photos,
    Project,
    Template,
    Export,
}

impl DialogKind {
    fn key(self) -> &'static str {
        match self {
            DialogKind::Photos => "photos",
            DialogKind::Project => "project",
            DialogKind::Template => "template",
            DialogKind::Export => "export",
        }
    }
}

pub fn default_export_settings() -> ExportSettings {
    ExportSettings {
        out_dir: String::new(),
        dpi: 300,
        format: OutputFormat::Jpeg,
        jpeg_quality: 95,
        file_prefix: "s".into(),
        photos_at_once: DEFAULT_PHOTOS_AT_ONCE,
    }
}

/// All settings, loaded once and saved on change.
#[derive(Debug, Clone)]
pub struct Settings {
    dir: PathBuf,
    pub theme: ThemeMode,
    pub picker: PickerSettings,
    pub export: ExportSettings,
    pub last_dirs: BTreeMap<String, String>,
    /// The template in use (with unsaved edits), as JSON.
    pub last_template: Option<String>,
    /// Keys we don't know (from the Flutter app) are kept when saving.
    other: Map<String, Value>,
}

impl Settings {
    /// `$TB_DATA_DIR`, else `$XDG_DATA_HOME/dev.tileboss.tile_boss`.
    pub fn data_dir() -> PathBuf {
        if let Some(d) = std::env::var_os("TB_DATA_DIR") {
            return PathBuf::from(d);
        }
        // The Flutter app's folder on macOS, so templates and settings are shared.
        if cfg!(target_os = "macos") {
            return home().join("Library/Application Support/dev.tileboss.tile-boss");
        }
        // No Flutter build on Windows, nothing to share: the usual roaming folder.
        if cfg!(windows) {
            let base = std::env::var_os("APPDATA")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home().join("AppData").join("Roaming"));
            return base.join("TileBoss");
        }
        let base = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/share"));
        base.join("dev.tileboss.tile_boss")
    }

    pub fn load() -> Settings {
        Self::load_from(&Self::data_dir())
    }

    pub fn load_from(dir: &Path) -> Settings {
        let data: Map<String, Value> = std::fs::read_to_string(dir.join("settings.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let mut s = Settings {
            dir: dir.to_path_buf(),
            theme: ThemeMode::System,
            picker: PickerSettings::default(),
            export: default_export_settings(),
            last_dirs: BTreeMap::new(),
            last_template: None,
            other: Map::new(),
        };
        for (k, v) in data {
            match k.as_str() {
                "themeMode" => {
                    if let Some(t) = v.as_str().and_then(ThemeMode::parse) {
                        s.theme = t;
                    }
                }
                "picker" => {
                    let b = |key: &str, d: bool| v.get(key).and_then(Value::as_bool).unwrap_or(d);
                    s.picker = PickerSettings {
                        built_in: b("builtIn", true),
                        show_hidden: b("showHidden", false),
                        thumb_size: v
                            .get("thumbSize")
                            .and_then(Value::as_str)
                            .and_then(|n| ThumbSize::ALL.into_iter().find(|t| t.name() == n))
                            .unwrap_or(ThumbSize::Medium),
                    };
                }
                "export" => {
                    let e = &mut s.export;
                    if let Some(d) = v.get("outDir").and_then(Value::as_str) {
                        e.out_dir = d.to_string();
                    }
                    if let Some(d) = v.get("dpi").and_then(Value::as_u64) {
                        e.dpi = d.clamp(72, 1200) as u32;
                    }
                    match v.get("format").and_then(Value::as_str) {
                        Some("png") => e.format = OutputFormat::Png,
                        Some("jpeg") => e.format = OutputFormat::Jpeg,
                        _ => {}
                    }
                    if let Some(q) = v.get("jpegQuality").and_then(Value::as_u64) {
                        e.jpeg_quality = q.clamp(1, 100) as u8;
                    }
                    if let Some(p) = v.get("filePrefix").and_then(Value::as_str) {
                        e.file_prefix = p.to_string();
                    }
                    if let Some(n) = v.get("photosAtOnce").and_then(Value::as_u64) {
                        e.photos_at_once = n.clamp(1, MAX_PHOTOS_AT_ONCE as u64) as u32;
                    }
                }
                "lastDirs" => {
                    if let Some(m) = v.as_object() {
                        for (k, d) in m {
                            if let Some(d) = d.as_str() {
                                s.last_dirs.insert(k.clone(), d.to_string());
                            }
                        }
                    }
                }
                "lastTemplate" => s.last_template = v.as_str().map(str::to_string),
                _ => {
                    s.other.insert(k, v);
                }
            }
        }
        s
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Write `settings.json` (errors are not worth failing for).
    pub fn save(&self) {
        let mut m = self.other.clone();
        m.insert("themeMode".into(), json!(self.theme.name()));
        m.insert(
            "picker".into(),
            json!({
                "builtIn": self.picker.built_in,
                "thumbSize": self.picker.thumb_size.name(),
                "showHidden": self.picker.show_hidden,
            }),
        );
        m.insert(
            "export".into(),
            json!({
                "outDir": self.export.out_dir,
                "dpi": self.export.dpi,
                "format": match self.export.format { OutputFormat::Jpeg => "jpeg", OutputFormat::Png => "png" },
                "jpegQuality": self.export.jpeg_quality,
                "filePrefix": self.export.file_prefix,
                "photosAtOnce": self.export.photos_at_once,
            }),
        );
        m.insert("lastDirs".into(), json!(self.last_dirs));
        if let Some(t) = &self.last_template {
            m.insert("lastTemplate".into(), json!(t));
        }
        let _ = std::fs::create_dir_all(&self.dir);
        if let Ok(s) = serde_json::to_string_pretty(&Value::Object(m)) {
            let _ = write_atomic(&self.dir.join("settings.json"), &s);
        }
    }

    /// The remembered folder for `kind`, if it still exists.
    pub fn last_dir(&self, kind: DialogKind) -> Option<String> {
        self.last_dirs
            .get(kind.key())
            .filter(|d| Path::new(d).is_dir())
            .cloned()
    }

    /// Remember the folder of `path` (a file, or a folder when `is_dir`).
    pub fn remember(&mut self, kind: DialogKind, path: &str, is_dir: bool) {
        let dir = if is_dir {
            path.to_string()
        } else {
            Path::new(path)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        if self.last_dirs.get(kind.key()) != Some(&dir) {
            self.last_dirs.insert(kind.key().into(), dir);
            self.save();
        }
    }

    // --- Template library --------------------------------------------------------

    pub fn load_templates(&self) -> Vec<AlbumTemplate> {
        let Ok(s) = std::fs::read_to_string(self.dir.join("templates.json")) else {
            return Vec::new();
        };
        let Ok(list) = serde_json::from_str::<Vec<Value>>(&s) else {
            return Vec::new();
        };
        list.into_iter()
            .filter_map(|v| serde_json::from_value::<AlbumTemplate>(v).ok())
            .collect()
    }

    /// Save `list` sorted by name (case-insensitive).
    pub fn save_templates(&self, list: &mut [AlbumTemplate]) -> std::io::Result<()> {
        list.sort_by_key(|t| t.name.to_lowercase());
        std::fs::create_dir_all(&self.dir)?;
        let s = serde_json::to_string_pretty(&list).map_err(std::io::Error::other)?;
        write_atomic(&self.dir.join("templates.json"), &s)
    }
}

pub fn home() -> PathBuf {
    tile_core::browse::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

/// Write via a temporary file and rename, so a crash never leaves half a file.
pub fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_unknown_keys_and_reads_flutter_format() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("settings.json"),
            r#"{"themeMode":"dark","glassBlur":false,
                "picker":{"builtIn":false,"thumbSize":"large","showHidden":true},
                "export":{"outDir":"/tmp/x","dpi":400,"format":"png","jpegQuality":90,"filePrefix":"a"},
                "lastDirs":{"photos":"/"}}"#,
        )
        .unwrap();
        let mut s = Settings::load_from(dir.path());
        assert_eq!(s.theme, ThemeMode::Dark);
        assert!(!s.picker.built_in);
        assert_eq!(s.picker.thumb_size, ThumbSize::Large);
        assert_eq!(s.export.dpi, 400);
        assert_eq!(s.export.format, OutputFormat::Png);
        assert_eq!(s.export.photos_at_once, DEFAULT_PHOTOS_AT_ONCE);
        s.export.photos_at_once = 6;
        assert_eq!(s.last_dir(DialogKind::Photos).as_deref(), Some("/"));
        s.theme = ThemeMode::Light;
        s.save();
        let again = Settings::load_from(dir.path());
        assert_eq!(again.theme, ThemeMode::Light);
        assert_eq!(again.export.photos_at_once, 6);
        let raw: Value = serde_json::from_str(
            &std::fs::read_to_string(dir.path().join("settings.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(raw["glassBlur"], json!(false));
    }

    #[test]
    fn template_library_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let s = Settings::load_from(dir.path());
        let mut list = tile_core::layout::album_presets();
        list[0].name = "zeta".into();
        s.save_templates(&mut list).unwrap();
        let back = s.load_templates();
        assert_eq!(back.len(), list.len());
        assert_eq!(back.last().unwrap().name, "zeta");
    }
}
