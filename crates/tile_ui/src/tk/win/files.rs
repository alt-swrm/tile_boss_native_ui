//! File dialogs: `GetOpenFileNameW` / `GetSaveFileNameW` (Explorer style,
//! no hook, so Windows shows its modern file dialog) and `IFileOpenDialog`
//! in folder mode for folders (the old `SHBrowseForFolder` tree is gone).

use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST,
    OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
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

/// Pick a folder: the shell's file dialog in folder mode.
pub fn folder(parent: W, title: &str, initial: Option<&str>, f: impl Fn(String) + 'static) {
    match pick_folder(parent, title, initial) {
        Ok(Some(p)) => f(p),
        Ok(None) => {}
        Err(e) => eprintln!("folder dialog: {e}"),
    }
}

fn pick_folder(
    parent: W,
    title: &str,
    initial: Option<&str>,
) -> windows::core::Result<Option<String>> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem,
        SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    use windows::core::HSTRING;
    // SAFETY: COM is initialised (STA) on this thread by shell::run; the
    // dialog is modal and every interface is released when dropped.
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        d.SetOptions(d.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        d.SetTitle(&HSTRING::from(title))?;
        if let Some(dir) = initial.filter(|d| std::path::Path::new(d).is_dir())
            && let Ok(item) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(dir), None)
        {
            d.SetFolder(&item)?;
        }
        let owner = HWND(hwnd(toplevel(parent)) as _);
        if d.Show(Some(owner)).is_err() {
            // Cancelled.
            return Ok(None);
        }
        let item = d.GetResult()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        Ok(path)
    }
}
