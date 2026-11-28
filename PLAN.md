# Tile Boss (GNOME) — Plan & status

Rewrite of `../tile_boss` (Flutter UI + Rust core) as a single Rust binary
with a native GNOME UI. GTK/libadwaita are **loaded at runtime with
`dlopen`**, never linked, so one binary runs from Ubuntu 20.04 to the newest
Ubuntu and uses the best toolkit the machine has.

## 0. Binary format (decided 2026-11-28)

Not static musl: a static musl binary has no dynamic loader (its `dlopen`
always fails), and Ubuntu's GTK/libadwaita are built against glibc, which
can't share a process with musl. Same idea as `../setup` on Windows
(`raw-dylib` + `GetProcAddress`, static CRT), adapted to Linux:

- Built in an `ubuntu:20.04` container → glibc 2.31 symbols, which every
  newer glibc provides.
- All Rust crates static; `NEEDED`: `libc`, `libm`, `libdl`, `libpthread`,
  `libgcc_s` only. `tool/check_elf.sh` enforces it (and glibc ≤ 2.31).
- GTK/libadwaita/cairo/pango via `dlopen` + `dlsym` (`crates/gdl`): no
  headers, `.pc` files or `-dev` packages at build time.

## 1. Toolkit tiers

| Ubuntu | GTK | libadwaita | Tier (verified in Docker) |
|---|---|---|---|
| 20.04 | 3.24.20 | — | GTK 3 |
| 22.04 | 4.6 | 1.1 | Adw 1.1 |
| 24.04 | 4.14 | 1.5 | Adw 1.5 |
| 26.04 (dev machine) | 4.22 | 1.9 | Adw 1.9 |

Startup (`gdl::init`): `TB_UI` forces `adw|gtk4|gtk3`; otherwise GTK 4
(+ libadwaita if present), else GTK 3. GTK 3 and 4 are never both loaded.

Version-gated features: alert dialogs (AdwAlertDialog 1.5 → AdwMessageDialog
1.2 → own modal window), about (AdwAboutDialog 1.5 → AdwAboutWindow 1.2 →
alert), file dialogs (GtkFileDialog on GTK ≥ 4.10 → GtkFileChooserNative),
CSS loading (4.12 `load_from_string`), cursors (GTK 4 only).

## 2. Workspace

```
app/               bin `tile-boss`
crates/tile_core/  ported core: layout, geometry, compose, imaging (HEIC via heifer), browse, export
crates/gdl/        dynlib! macro + symbol tables (glib, gobject, gio, cairo, pango,
                   pangocairo, gtk common, gtk3, gdk3, gtk4, adw), signal closures,
                   properties, main-loop helpers
crates/tile_ui/
  model/           edit (template edits), geom (viewport, placement maths, snapping),
                   project (undo/redo history, editor selection), settings — unit-tested
  tk/              widget layer: one function per widget, three implementations;
                   input (controllers), draw (cairo, surfaces, palette)
  app, actions     window, view stack, header bar, menu, shortcuts, project files
  photos, browser  library + Photos tab; built-in photo browser with lazy thumbnails
  template         Album tab: schematic (select, freeform drag + snapping), panels
  spreads, canvas  Spreads tab: canvas (pan, scroll/pinch zoom, rotate), strip, panels
  export           export / calibration, assembly maps, result viewer
  prefs, filedlg, errors, thumbs, testing (TB_SCRIPT runner + screenshots)
```

## 3. UI mapping (Flutter → GNOME)

Stock Adwaita look (follows system light/dark/accent); the pastel/glass
design is dropped. Canvases (spread, schematic, thumbnails, previews) are
drawn with cairo, identical on all tiers.

| Flutter | Here |
|---|---|
| Rail / bottom bar | header bar with AdwViewSwitcher / GtkStackSwitcher |
| Settings page | Preferences window (menu, Ctrl+,) |
| Theme toggle in header | Preferences → Style |
| Toolbar undo/redo, open/save | header bar undo/redo + main menu (Ctrl+Z/Y, Ctrl+O, Ctrl+Shift+O, Ctrl+S) |
| Glass cards | preferences groups / boxed lists |
| Dialogs | adw alert / message dialogs, own fallback window |

Same data folder and JSON formats as the Flutter app (settings, saved
templates, `lastTemplate`, projects).

## 4. Milestones

1. ✅ Workspace, `tile_core` ported (74 tests), Docker build on Ubuntu 20.04, ELF check.
2. ✅ `gdl`: loader, closures, tier detection; loads on GTK 3.24.20 / 4.6 / 4.14 / 4.22.
3. ✅ Dart logic ported to Rust with its unit tests (template edits, placement
   maths, snapping, undo history, settings).
4. ✅ Shell + Photos tab + built-in browser.
5. ✅ Album template editor (columns, freeform with snapping, per-pocket edits, library).
6. ✅ Spreads editor (selection, groups, pan/zoom/rotate, strip, undo/redo).
7. ✅ Export, calibration, assembly maps + result viewer, preferences, about.
8. ✅ Release packaging (tarball + install.sh), `tool/test_matrix.sh` passing on
   20.04 / 22.04 / 24.04.

## 5. Possible next steps

- Narrow-window layout (AdwBreakpoint ≥ 1.4 / bottom view switcher bar).
- aarch64 build (`ubuntu:20.04` arm64 image or cross linker).
- AVIF (still "later" as in the Flutter plan).
- A GtkGridView-based browser grid on GTK 4 for folders with many thousands of photos.
