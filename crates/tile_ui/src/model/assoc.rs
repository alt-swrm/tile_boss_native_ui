//! Windows file association without an installer: what goes under
//! `HKCU\Software\Classes` so a double-clicked `.tbalbum` / `.tblayout`
//! starts this copy of the app, and how to read it back. Pure; the
//! registry calls are in `tk/win/sys.rs`.

use super::doc::{ALBUM_EXT, LAYOUT_EXT};

/// (extension without the dot, ProgID, description shown by Explorer).
pub const TYPES: [(&str, &str, &str); 2] = [
    (ALBUM_EXT, "TileBoss.Album", "Tile Boss album"),
    (LAYOUT_EXT, "TileBoss.Layout", "Tile Boss layout"),
];

/// One registry value: key (relative to `Software\Classes`), value name
/// (empty = the key's default value), string data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Value {
    pub key: String,
    pub name: String,
    pub data: String,
}

fn value(key: impl Into<String>, name: &str, data: impl Into<String>) -> Value {
    Value {
        key: key.into(),
        name: name.into(),
        data: data.into(),
    }
}

/// The command line Explorer runs for a document.
pub fn command(exe: &str) -> String {
    format!("\"{exe}\" \"%1\"")
}

/// Everything to write for `exe` (the app's full path).
pub fn values(exe: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for (ext, progid, desc) in TYPES {
        out.push(value(format!(".{ext}"), "", progid));
        out.push(value(format!(".{ext}\\OpenWithProgids"), progid, ""));
        out.push(value(progid, "", desc));
        out.push(value(
            format!("{progid}\\DefaultIcon"),
            "",
            format!("\"{exe}\",0"),
        ));
        out.push(value(
            format!("{progid}\\shell\\open\\command"),
            "",
            command(exe),
        ));
    }
    out
}

/// The key holding the album command (whose exe tells where it points).
pub fn command_key() -> String {
    format!("{}\\shell\\open\\command", TYPES[0].1)
}

/// The program of a command line: `"C:\a b\x.exe" "%1"` → `C:\a b\x.exe`.
pub fn exe_of_command(cmd: &str) -> Option<String> {
    let cmd = cmd.trim();
    let exe = match cmd.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => cmd.split(' ').next()?,
    };
    (!exe.is_empty()).then(|| exe.to_string())
}

/// Whether double-clicks reach this copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Off,
    /// Registered for this exe.
    Here,
    /// Registered for another path (the folder moved, or another copy).
    Elsewhere(String),
}

/// State from the registered album command (if any) and this exe's path.
pub fn state(registered: Option<&str>, exe: &str) -> State {
    match registered.and_then(exe_of_command) {
        None => State::Off,
        // Paths on Windows compare without case.
        Some(p) if p.to_lowercase() == exe.to_lowercase() => State::Here,
        Some(p) => State::Elsewhere(p),
    }
}

/// The row's subtitle for a state.
pub fn describe(s: &State) -> String {
    match s {
        State::Off => "Double-clicked albums and layouts open in a new Tile Boss window".into(),
        State::Here => "On: double-clicked albums and layouts open with this copy".into(),
        State::Elsewhere(p) => {
            format!("Set up for another copy ({p}): register again to use this one")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_for_both_types() {
        let v = values(r"C:\Tools\Tile Boss\tile-boss.exe");
        assert_eq!(v.len(), 10);
        assert!(v.contains(&value(".tbalbum", "", "TileBoss.Album")));
        assert!(v.contains(&value(".tblayout\\OpenWithProgids", "TileBoss.Layout", "")));
        assert!(v.contains(&value(
            "TileBoss.Album\\shell\\open\\command",
            "",
            r#""C:\Tools\Tile Boss\tile-boss.exe" "%1""#
        )));
        assert!(v.contains(&value(
            "TileBoss.Layout\\DefaultIcon",
            "",
            r#""C:\Tools\Tile Boss\tile-boss.exe",0"#
        )));
        assert_eq!(command_key(), "TileBoss.Album\\shell\\open\\command");
    }

    #[test]
    fn command_round_trip() {
        let exe = r"C:\a b\tile-boss.exe";
        assert_eq!(exe_of_command(&command(exe)).as_deref(), Some(exe));
        assert_eq!(
            exe_of_command(r"C:\x\tb.exe %1").as_deref(),
            Some(r"C:\x\tb.exe")
        );
        assert_eq!(exe_of_command("  "), None);
        assert_eq!(exe_of_command("\"\" x"), None);
    }

    #[test]
    fn states() {
        let exe = r"C:\Apps\TileBoss\tile-boss.exe";
        assert_eq!(state(None, exe), State::Off);
        assert_eq!(state(Some(&command(exe)), exe), State::Here);
        assert_eq!(
            state(Some(&command(r"c:\apps\tileboss\TILE-BOSS.EXE")), exe),
            State::Here
        );
        assert_eq!(
            state(Some(&command(r"D:\old\tile-boss.exe")), exe),
            State::Elsewhere(r"D:\old\tile-boss.exe".into())
        );
        assert!(describe(&State::Elsewhere("D:\\x".into())).contains("D:\\x"));
    }
}
