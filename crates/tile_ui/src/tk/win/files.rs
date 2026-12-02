//! File dialogs: the Vista-style common dialogs through `GetOpenFileNameW`
//! / `GetSaveFileNameW` (Explorer style, no hook: Windows shows the modern
//! dialog) and `SHBrowseForFolderW` for folders. W2 moves to `IFileDialog`
//! (folder picker in the same style).

use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST,
    OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Shell::{
    BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW,
};

use super::super::{Filter, W};
use super::{hwnd, toplevel, wide};

/// "Images\0*.jpg;*.png\0All files\0*.*\0\0"
fn filter_spec(filters: &[Filter<'_>]) -> Vec<u16> {
    let mut s = String::new();
    for f in filters {
        s.push_str(f.name);
        s.push('\0');
        s.push_str(&f.patterns.join(";"));
        s.push('\0');
    }
    s.push('\0');
    s.encode_utf16().collect()
}

fn ofn(parent: W, title: &[u16], filter: &[u16], buf: &mut [u16], dir: &[u16]) -> OPENFILENAMEW {
    // SAFETY: all-zero is valid for the fields not set here.
    let mut o: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    o.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    o.hwndOwner = hwnd(toplevel(parent));
    o.lpstrFilter = filter.as_ptr();
    o.nFilterIndex = 1;
    o.lpstrFile = buf.as_mut_ptr();
    o.nMaxFile = buf.len() as u32;
    o.lpstrTitle = title.as_ptr();
    if dir.len() > 1 {
        o.lpstrInitialDir = dir.as_ptr();
    }
    o
}

/// Strings of a NUL-separated, double-NUL-terminated buffer.
fn split_nul(buf: &[u16]) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, c) in buf.iter().enumerate() {
        if *c == 0 {
            if i == start {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[start..i]));
            start = i + 1;
        }
    }
    out
}

/// Pick one or more files to open in `initial` (when it exists).
pub fn open(
    parent: W,
    title: &str,
    initial: Option<&str>,
    filters: &[Filter<'_>],
    many: bool,
    f: impl Fn(Vec<String>) + 'static,
) {
    let (t, flt) = (wide(title), filter_spec(filters));
    let dir = wide(
        initial
            .filter(|d| std::path::Path::new(d).is_dir())
            .unwrap_or(""),
    );
    let mut buf = vec![0u16; 1 << 16];
    let mut o = ofn(parent, &t, &flt, &mut buf, &dir);
    o.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if many {
        o.Flags |= OFN_ALLOWMULTISELECT;
    }
    // SAFETY: the struct and its buffers live until the modal call returns.
    if unsafe { GetOpenFileNameW(&mut o) } == 0 {
        return;
    }
    let parts = split_nul(&buf);
    let files = match parts.as_slice() {
        [] => Vec::new(),
        [one] => vec![one.clone()],
        // Several: the folder, then the names.
        [dir, names @ ..] => names
            .iter()
            .map(|n| {
                std::path::Path::new(dir)
                    .join(n)
                    .to_string_lossy()
                    .into_owned()
            })
            .collect(),
    };
    if !files.is_empty() {
        f(files);
    }
}

/// Pick where to save; `name` is the suggested file name.
pub fn save(
    parent: W,
    title: &str,
    initial: Option<&str>,
    filters: &[Filter<'_>],
    name: &str,
    f: impl Fn(String) + 'static,
) {
    let (t, flt) = (wide(title), filter_spec(filters));
    let dir = wide(
        initial
            .filter(|d| std::path::Path::new(d).is_dir())
            .unwrap_or(""),
    );
    let mut buf = vec![0u16; 4096];
    for (d, s) in buf.iter_mut().zip(name.encode_utf16()) {
        *d = s;
    }
    let ext = filters
        .first()
        .and_then(|f| super::super::filter_extensions(f).into_iter().next())
        .map(|e| wide(&e));
    let mut o = ofn(parent, &t, &flt, &mut buf, &dir);
    o.Flags = OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if let Some(e) = &ext {
        o.lpstrDefExt = e.as_ptr();
    }
    // SAFETY: the struct and its buffers live until the modal call returns.
    if unsafe { GetSaveFileNameW(&mut o) } == 0 {
        return;
    }
    if let Some(p) = split_nul(&buf).into_iter().next() {
        f(p);
    }
}

/// Pick a folder.
pub fn folder(parent: W, title: &str, _initial: Option<&str>, f: impl Fn(String) + 'static) {
    let t = wide(title);
    let bi = BROWSEINFOW {
        hwndOwner: hwnd(toplevel(parent)),
        lpszTitle: t.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        // SAFETY: all-zero is valid for the remaining fields.
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: modal; the returned id list is turned into a path and freed.
    unsafe {
        let pidl = SHBrowseForFolderW(&bi);
        if pidl.is_null() {
            return;
        }
        let mut buf = [0u16; 1024];
        if SHGetPathFromIDListW(pidl, buf.as_mut_ptr()) != 0 {
            let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
            f(String::from_utf16_lossy(&buf[..n]));
        }
        windows_sys::Win32::System::Com::CoTaskMemFree(pidl as *const _);
    }
}
