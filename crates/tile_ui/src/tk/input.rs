//! Input: modifier and key constants shared by the backends, and the
//! backend's controllers (click, drag, scroll, motion, pinch, rotate, keys).

pub use super::backend::input::*;

pub const SHIFT: u32 = 1;
pub const CTRL: u32 = 4;
pub const ALT: u32 = 8;

pub const KEY_ESCAPE: u32 = 0xff1b;
pub const KEY_DELETE: u32 = 0xffff;
pub const KEY_BACKSPACE: u32 = 0xff08;
pub const KEY_LEFT: u32 = 0xff51;
pub const KEY_UP: u32 = 0xff52;
pub const KEY_RIGHT: u32 = 0xff53;
pub const KEY_DOWN: u32 = 0xff54;
pub const KEY_RETURN: u32 = 0xff0d;

/// Synthetic input for scripted runs (`TB_SCRIPT`), in widget coordinates.
#[derive(Debug, Clone, Copy)]
pub enum Sim {
    Click {
        x: f64,
        y: f64,
        mods: u32,
    },
    /// Press at (x, y), move by (dx, dy) in steps, release.
    Drag {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
        mods: u32,
    },
    /// Wheel notches at (x, y); positive `dy` scrolls down.
    Scroll {
        x: f64,
        y: f64,
        dy: i32,
        mods: u32,
    },
}

/// Lower-case a Latin keyval (so Ctrl+Shift+Z matches 'z').
pub fn lower(keyval: u32) -> u32 {
    if (b'A' as u32..=b'Z' as u32).contains(&keyval) {
        keyval + 32
    } else {
        keyval
    }
}

/// Shortcut text for the platform: "Ctrl+Shift+Z" stays as is on Linux and
/// becomes "⇧⌘Z" on macOS (see [`mac_keys`]).
pub fn keys(s: &str) -> String {
    if cfg!(target_os = "macos") {
        mac_keys(s)
    } else {
        s.to_string()
    }
}

/// Mac notation for shortcuts in a text: modifiers as symbols in Apple's
/// order (⌃⌥⇧⌘, Ctrl → ⌘), letters upper-case, pointer actions with a dash
/// ("Ctrl/Shift+click" → "⌘/⇧-click"). Other words are left alone.
pub fn mac_keys(s: &str) -> String {
    fn symbol(m: &str) -> Option<(u8, &'static str)> {
        Some(match m {
            "Alt" | "Option" => (1, "⌥"),
            "Shift" => (2, "⇧"),
            "Ctrl" | "Control" | "Primary" | "Cmd" => (3, "⌘"),
            _ => return None,
        })
    }
    fn key(k: &str) -> String {
        match k {
            "Up" => "↑".into(),
            "Down" => "↓".into(),
            "Left" => "←".into(),
            "Right" => "→".into(),
            "Enter" | "Return" => "↩".into(),
            "Esc" | "Escape" => "⎋".into(),
            "Backspace" => "⌫".into(),
            "Delete" => "⌦".into(),
            k if k.chars().count() == 1 => k.to_uppercase(),
            k if k.chars().all(|c| c.is_ascii_lowercase()) => format!("-{k}"),
            k => k.to_string(),
        }
    }
    fn combo(tok: &str) -> Option<String> {
        let (mods, k) = tok.rsplit_once('+')?;
        let (k, rest) = match k {
            "" => ("+", ""),
            k if k.chars().count() > 1 => {
                let t = k.trim_end_matches(['.', ',', ';', ':', ')']);
                (t, &k[t.len()..])
            }
            k => (k, ""),
        };
        let mut out = String::new();
        if mods.contains('/') {
            // Alternatives: "Ctrl/Shift" → "⌘/⇧".
            let alts: Option<Vec<&str>> = mods.split('/').map(|m| symbol(m).map(|s| s.1)).collect();
            out += &alts?.join("/");
        } else {
            let mut ms: Vec<(u8, &str)> = mods.split('+').map(symbol).collect::<Option<_>>()?;
            ms.sort();
            ms.iter().for_each(|m| out += m.1);
        }
        Some(out + &key(k) + rest)
    }
    s.split(' ')
        .map(|t| {
            let body = t.trim_start_matches(['(', '"', '“']);
            match combo(body) {
                Some(c) => format!("{}{c}", &t[..t.len() - body.len()]),
                None => t.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::mac_keys;

    #[test]
    fn mac_shortcut_names() {
        assert_eq!(mac_keys("Ctrl+Shift+Z"), "⇧⌘Z");
        assert_eq!(mac_keys("Ctrl+,"), "⌘,");
        assert_eq!(mac_keys("Ctrl+A"), "⌘A");
        assert_eq!(mac_keys("Alt+drag"), "⌥-drag");
        assert_eq!(mac_keys("Ctrl/Shift+click"), "⌘/⇧-click");
        assert_eq!(mac_keys("Undo (Ctrl+Z)"), "Undo (⌘Z)");
        assert_eq!(mac_keys("Ctrl+click / Shift+click"), "⌘-click / ⇧-click");
        assert_eq!(
            mac_keys("scroll to zoom, Shift+scroll to rotate."),
            "scroll to zoom, ⇧-scroll to rotate."
        );
        assert_eq!(
            mac_keys("Shift/Ctrl+click adds more."),
            "⇧/⌘-click adds more."
        );
        assert_eq!(mac_keys("Alt+Up"), "⌥↑");
        assert_eq!(mac_keys("Delete"), "Delete");
        assert_eq!(mac_keys("Scroll wheel / pinch"), "Scroll wheel / pinch");
    }
}
