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
  tk/              widget layer: one function per widget; shared code in tk/*.rs,
                   backends tk/gtk (GTK 3 / GTK 4 / adw) and tk/mac (AppKit);
                   input (controllers), draw (cairo / CoreGraphics, surfaces, palette)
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

---

# macOS port — native AppKit (plan, 2026-11-28)

Target: **macOS Ventura 13.7.8** on the Intel MacBook (x86_64); same
binary also built for arm64 (universal `.app`, costs nothing in CI).
Native AppKit UI, no GTK. Same trick as on Linux, Mac-style:

| Linux | macOS |
|---|---|
| build against glibc 2.31 | `MACOSX_DEPLOYMENT_TARGET=13.0` (`LC_BUILD_VERSION minos 13.0`) |
| only libc-family `NEEDED` | only `/usr/lib/libSystem`, `libobjc` and `/System/Library/Frameworks/*` (`otool -L` check, like `check_elf.sh`) |
| optional symbols via `dlsym` | newer APIs via `respondsToSelector:` / availability checks (Ventura is the floor, so few) |
| Rust code static | Rust code static (Apple has no static libSystem; that's the limit) |

## M0. Seal the platform layer (Linux only, no behaviour change) — ✅ done

Pages must not touch GTK. Today ~100 `gdl::` calls live outside `tk/`
(app shell, actions, filedlg, export, browser, testing, prefs). Move them
behind toolkit-neutral `tk` APIs:

- `tk::sys` — `idle_once` (from threads), `idle_local`, `timeout`,
  `timeout_once`, `cancel`, `open_uri`/`open_folder`, `quit`, toolkit
  description for About/Preferences.
- `tk::shell` — application start, main window, view switcher with named
  pages, header/toolbar items, app menu model with actions + shortcuts,
  key handler, title.
- `tk::files` — open / save / folder dialogs (today `filedlg.rs`).
- `tk::Image` (today `draw::Surface`) — from RGBA, scaled copy, PNG write,
  offscreen drawing (`Image::draw(w, h, |cr| …)` for assembly maps).
- Small helpers that pages call raw today: focus test, spin value, button
  child content, scroll position / visibility of a child, progress pulse.

Done when `grep gdl:: crates/tile_ui/src --exclude-dir=tk` is empty and the
Ubuntu matrix still passes.

## M1. Backend split + Mac CI skeleton — ✅ done (2026-11-28)

Status: `gdl` is a non-macOS dependency; `tk/mod.rs` picks `tk/gtk` or
`tk/mac` by `cfg(target_os = "macos")`. `tk/mac` implements the whole tk
API on AppKit and runs all three tabs, Preferences and export on the
macOS 15 Intel / macOS 15 arm / macOS 26 runners (screenshots in the
`mac-run-*` artifacts). Decisions and leftovers:

- Layout spike → own frame-based box layout (`tk/mac/layout.rs`): GTK
  min/natural sizes, height-for-width for wrapped labels, GtkBox space
  distribution, align/margins, expand propagation. No Auto Layout, no
  NSStackView.
- `tk/mac/reg.rs`: per-view registry (layout props, kind, callbacks,
  destroy hooks). `clear`/`remove`/window close run `on_widget_destroy`
  hooks and release the registry's retain after the event.
- Text in canvases via `NSString` drawing on the current `NSGraphicsContext`
  (no CoreText crate needed); pango font strings → system font, pt × 4/3.
- Main window: unified `NSToolbar` (undo/redo, centred segmented page
  switcher); the hamburger menu becomes the Mac menu bar (app menu, File,
  Edit with standard cut/copy/paste/select-all, Window, Help); accelerators
  → key equivalents (⌘ for `<Primary>`); only the first accelerator per
  action so far.
- Modal windows are plain titled windows (no sheet) with a header row;
  alerts are `NSAlert` sheets; About is the standard About panel.
- `tool/mac/check_macho.sh`: minos 13.0 and only `/usr/lib` +
  `/System/Library/Frameworks` (CI, debug build).
- Leftovers went to M2–M4 (see M2 status).


- `tk/` = shared API & pure helpers (`W`, `Align`, `Rgba`, `Palette`,
  `Menu`, `Segmented` logic, icon names) + `#[cfg]`-selected backend:
  `tk/gtk/…` (current code) or `tk/mac/…`. *(Split done in M0: shared code in `tk/mod.rs`, `tk/draw.rs`, `tk/input.rs`; GTK in `tk/gtk/`.)*
- `gdl` becomes a Linux-only dependency; mac backend uses `objc2`,
  `objc2-foundation`, `objc2-app-kit`, `objc2-core-graphics`,
  `objc2-core-text`, `dispatch2` (all bind at link time to system
  frameworks — fine on macOS, they're always there).
- Every backend implements the same functions; CI checks both with
  `cargo clippy --target x86_64-apple-darwin` (from Linux too, no SDK needed
  to type-check) and a real build on a macOS runner.
- GitHub Actions: `linux.yml` (fmt, clippy, tests, glibc-2.31 build, Docker
  Ubuntu matrix) and `macos.yml` (tests, universal build, `.app`, scripted
  run with screenshots uploaded as artifacts). Runner: Intel `macos-13`
  (= Ventura) if GitHub still offers it, else `macos-14/15` with deployment
  target 13.0 and the real check on the MacBook.

## M2. AppKit widgets and window — ✅ done (2026-11-28)

Status: everything in the table below exists; checked by screenshots on
the macOS runners (light and dark, all tabs, Settings, photo browser,
shortcuts window, empty state: `tool/mac/scripted_run.sh`). Done in M2:

- `Segmented` is a backend widget: linked toggles on GTK,
  `NSSegmentedControl` on macOS.
- Modal windows: the header's widgets become the window's compact unified
  toolbar (browser: up / sort / hidden / refresh; result viewer); Window
  menu with Close ⌘W; Preferences is titled "Settings" on macOS.
- `tk::input::keys()` (unit-tested): shortcut texts in Mac notation
  (⇧⌘Z, ⌘-click, ⌥-drag) on macOS; extra accelerators (⌘Y) via the
  window's `performKeyEquivalent:`.
- Switch rows toggle on a click anywhere on the row; static labels and
  images pass clicks to the view around them; scale marks are native
  tick marks (fewest evenly spaced ticks that hit every mark).
- Layout fixes from the screenshots: control sizes from their cells
  (macOS 15), GtkFlowBox column count, labels centred vertically.

Not done / deliberately different: modal windows are separate windows,
not sheets (they have toolbars and are resizable); expander rows stay
plain rows (no page uses them); progress text is a caption under the bar;
no `NSTableView` source list (the tk list draws a sidebar-like selection).


| tk | AppKit |
|---|---|
| main window, header bar, view switcher | `NSWindow` + unified `NSToolbar`: undo/redo items, centred `NSSegmentedControl` (Photos / Album / Spreads) |
| app menu + accelerators | real Mac menu bar: Tile Boss (About, Settings… ⌘,, Quit ⌘Q), File (Open Photos ⌘O, Open Project ⇧⌘O, Save ⌘S, Save As ⇧⌘S), Edit (Undo ⌘Z, Redo ⇧⌘Z, Select All ⌘A), Window, Help |
| vbox / hbox, expand, align, margins | `NSStackView` + hugging/compression priorities; fallback: own flex container (`define_class!` NSView doing GtkBox-style layout) — decided by a spike first |
| label / markup | `NSTextField` label; markup subset → `NSAttributedString` |
| button, icon button, primary | `NSButton` (SF Symbols via `imageWithSystemSymbolName:`; GNOME icon name → SF Symbol table), primary = default button / accent bezel |
| toggle / Segmented / check / switch | `NSButton` push-on-off, `NSSegmentedControl`, checkbox, `NSSwitch` |
| spin, scale, entry, dropdown | `NSTextField`+`NSStepper` (number formatter), `NSSlider`, `NSTextField`, `NSPopUpButton` |
| scrolled, paned, frame, separator | `NSScrollView` (flipped document view), `NSSplitView`, `NSBox` |
| group / action_row / *_row | System-Settings-style inset section: rounded `NSBox` with row stacks, title + secondary-text subtitle + trailing controls |
| nav_list (browser places) | `NSTableView` source-list style |
| flow / wrap_box | own wrapping container view (NSCollectionView is overkill) |
| popover_button, menu_button | `NSButton` + `NSPopover`; `NSPopUpButton` pull-down / `NSMenu` |
| status page, toast | stack with large SF Symbol; fading overlay label (no native toast) |
| alert / message | `NSAlert` as sheet (`hasDestructiveAction`, accessory view for extra content) |
| modal_window (browser, prefs, shortcuts, result) | sheets (`beginSheet:`) or panels; Preferences = Settings window (⌘,), About = `orderFrontStandardAboutPanel` with credits |
| file dialogs | `NSOpenPanel` / `NSSavePanel` with `UTType`s |
| progress, spinner, text view | `NSProgressIndicator` bar / spinning, `NSTextView` |
| colour scheme | `NSApp.appearance` = aqua / darkAqua / nil (system) |

## M3. Canvases and input — ✅ done (2026-11-28)

Status: drawing (`Cr` on `CGContext`, bitmap `Surface`, NSString text)
already came with M1. M3 added the input semantics GTK has and AppKit
doesn't:

- Shift+wheel: macOS sends it as horizontal scroll; turned back into dy
  (`scroll_delta`, unit-tested on the Mac runner). Momentum scroll events
  are swallowed on canvases (they would keep zooming).
- The motion callback also runs during drags and before each scroll
  (GTK's motion controller does), so scroll-zoom uses the right pointer.
- Magnify and rotate are one pinch session: zoom `begin`/`end` run once
  for both streams, so a twist without a pinch rotates too.
- Cursors are per view (`resetCursorRects`), not a one-off `NSCursor set`.
- ⌃-click is button 3; `input::mods` = modifiers of the event being handled.
- `tk::input::simulate` (macOS: synthetic `NSEvent`s / `CGEvent` scroll
  through `sendEvent:`; GTK: unsupported) and `TB_SCRIPT` steps `click`,
  `drag`, `scroll`, `placement`; `tool/mac/scripted_run.sh` checks that a
  drag, scroll, Shift+scroll and an Album Alt-drag each change the
  placement. Passes on macOS 15 Intel / 15 arm / 26. On the Intel runner
  the `CGEvent` scroll arrives without a window (at the real pointer), so
  it is delivered to the view under the point directly (logged).
- CI `app` job: `tool/mac/build_app.sh` → universal, ad-hoc signed
  `Tile Boss.app` (artifact `TileBoss-mac`), a first cut of M5.

Plan as written:

- `Cr` on `CGContext` (flipped NSView, `drawRect:`): paths, rounded rects,
  arcs, clip, dash, transforms, `CGContextDrawImage` with interpolation
  quality, text via CoreText (`CTLine`).
- `Image` = `CGImage` from premultiplied RGBA; PNG through the `image`
  crate (no ImageIO needed).
- Drawing-area input: `mouseDown/Dragged/Up` → click & drag callbacks,
  `scrollWheel:` (precise deltas → smooth zoom), `magnifyWithEvent:` →
  pinch zoom, `rotateWithEvent:` → rotate, tracking area → motion/hover,
  `NSCursor` open/closed hand. Modifier mapping: ⌘ plays Ctrl's role (add
  to selection, select all), ⌥ = Alt (freeform without snapping), ⇧ = Shift.
- Album, Spreads and Photos canvases then work unchanged.

## M4. Mac specifics — ✅ done (2026-11-28)

Status: data dir, places and hidden `._*`/`.DS_Store` were already in
place (`Settings::data_dir`, `tile_core::browse`); Delete/Backspace
already removed the selection. Added: canvas accent from
`controlAccentColor` (resolved for the app's appearance, redrawn on
`NSSystemColorsDidChangeNotification`; GTK keeps the Adwaita blue), ⌘↑ /
⌘↓ in the photo browser (Ctrl+Up/Down on Linux too), browser rows in the
shortcuts window, `UTType` content types in open/save panels
(`tk::filter_extensions`, unit-tested). CI's dark run uses a green accent.

Plan as written:

- Data dir `~/Library/Application Support/dev.tileboss.tile-boss` — the
  Flutter Mac app's folder, so templates/settings are shared.
- Places (~/Pictures, ~/Desktop, ~/Downloads, `/Volumes`), hiding
  `._*`/`.DS_Store`: already in `tile_core::browse`.
- Backspace/Delete removes selection; ⌘↑ goes up in the browser.
- Dark mode and accent colour from the system (`controlAccentColor`) for
  canvases.

## M5. Packaging — ✅ done (2026-11-28)

Status: `tool/mac/build_app.sh` (CI job `app`, artifact `TileBoss-mac`):
universal release binary, `Tile Boss.app` with `AppIcon.icns` built by
`iconutil` from the Flutter Mac app's icon PNGs (`data/mac/icon`),
Info.plist (bundle id, minos 13.0, category, folder purpose strings),
ad-hoc signature (verified), Mach-O check, `TileBoss-<version>-mac.dmg`
(app + Applications link) and a zip. CI launches the bundled binary once.
Not done: notarization (needs a paid Developer ID), DMG background art.

Plan as written:

- `Tile Boss.app`: `Info.plist` (bundle id `dev.tileboss.TileBoss` — not the
  Flutter app's, so both can coexist; `LSMinimumSystemVersion` 13.0; no App
  Sandbox, purpose strings for Desktop/Documents/Downloads/removable
  volumes), `.icns` from `data/*.svg`, universal binary via `lipo`, ad-hoc
  signature (`codesign -s -`), zipped as CI artifact. No notarization: on
  the MacBook `xattr -dr com.apple.quarantine` or "Open Anyway", as before.
- `tool/mac/check_macho.sh`: minos 13.0, only system dylibs/frameworks.

## Testing

- Model/core tests run on the Mac runner as well.
- `TB_SCRIPT` runner works on macOS (screenshots via
  `cacheDisplayInRect:` — own window, no screen-recording permission).
  CI uploads the screenshots; final check on the MacBook (13.7.8).

## Risks

- Layout semantics (GTK expand vs Auto Layout) — spike in M2 before the
  bulk of the widgets; own flex container as fallback.
- GitHub retiring Intel/Ventura runners — then CI builds on newer macOS
  with deployment target 13.0; runtime on 13.7.8 checked on the MacBook.
- Grouped-row look has no direct AppKit widget; custom but small.

---

# Windows port — native Win32 (plan, 2026-12-02)

Target: **Windows 11** (x64 and ARM64), floor **Windows 10 1809**
(build 17763). One `tile-boss.exe` that needs no installer runtime, no
VC++ redistributable, no .NET / Windows App SDK. Same idea as Linux and
macOS, Windows-style (and as `../setup`, whose Win32 wizard already does
most of the plumbing in Rust):

| Linux | macOS | Windows |
|---|---|---|
| glibc 2.31 build | minos 13.0 | subsystem 10.0, manifest `supportedOS` Win10 |
| libc-family `NEEDED` only | `/usr/lib` + system frameworks only | system DLLs only (kernel32, user32, gdi32, comctl32, comdlg32, shell32, ole32, uxtheme, dwmapi, d2d1, dwrite, windowscodecs), static CRT (`+crt-static`) |
| optional symbols via `dlsym` | `respondsToSelector:` | `GetProcAddress` (Win11-only APIs, uxtheme dark-mode ordinals) |
| `tool/check_elf.sh` | `tool/mac/check_macho.sh` | `tool/win/check_pe.sh` (imports allowlist, no `VCRUNTIME*` / `api-ms-win-crt-*`) |

## Toolkit choice (decided here, recommendation)

**Win32 + Common Controls 6, Direct2D/DirectWrite for canvases**, our own
layout (the mac one, shared). Rejected:

- WinUI 3 / Windows App SDK: needs its runtime installed or ~50 MB
  bundled, no supported Rust story.
- UWP XAML Islands: `windows-rs` dropped `Windows.UI.Xaml` bindings;
  in maintenance mode.
- Drawing every control ourselves: not native, and the point of the
  project is native widgets.

Cost of Win32: dated-but-native controls (Windows 11 restyles the common
controls lightly), dark mode only partly supported (see Risks). Settings
pages get a Windows 11 Settings look from our own card container.

Bindings: `windows-sys` for flat Win32, `windows` (COM) for Direct2D,
DirectWrite, `IFileDialog`, WIC. Both bind to system DLLs only.

## W0. Shared layout and platform seams (Linux + mac, no behaviour change)

Status (2026-12-02): done, except the macOS runtime check (needs a push for
`macos.yml`'s screenshots).

- `tk/layout.rs`: the layout engine, the layout types (`Kind`, `Props`,
  `LabelProps`), a `Host` trait, `scroll_content` / `paned_first` helpers,
  12 unit tests. `tk/mac/layout.rs` is now only the AppKit host (native
  sizes, frames, NSScrollView, NSSplitView, window relayout) and keeps its API.
- The registry stays in `tk/mac/reg.rs` for now: it is mostly retain /
  view-tree handling. Move the common part when `tk/win` needs it, once
  it's clear what's shared.
- Backends: `all(unix, not(macos))` → gtk (gdl only there), `macos` →
  mac, `windows` → `tk/win`: a `todo!()` stub generated from the mac
  signatures. The whole app type-checks for Windows.
- `browse`: Known Folders (`SHGetKnownFolderPath`), drive letters named
  as Explorer does ("Local Disk (C:)"; empty drives skipped, network
  drives not asked for a label), no "/" root, hidden/system attributes +
  `desktop.ini` / `Thumbs.db`; `home_dir()` (`USERPROFILE`). Settings in
  `%APPDATA%\TileBoss`. Shortcut texts already used Ctrl / Alt+Up off macOS.
  "Up" from `C:\` stays disabled; the drives are in the sidebar.
- `tool/test_all.sh` and `linux.yml` clippy the macOS and Windows targets
  (`--exclude gdl` for Windows).
- Checked on `win22_3` (Server 2022): `cargo xwin test --no-run` in the
  `messense/cargo-xwin` image, both test binaries copied over: 73 core +
  46 UI-model tests pass (fixture paths are baked in as `/io/...`, so the
  EXIF fixture has to sit at `C:\io\...`; a `tool/win/test_vm.sh` in W1
  should copy fixtures and set this up).

- Extract the GTK-style box layout from `tk/mac/layout.rs` into a
  toolkit-free `tk/layout.rs`: min/natural sizes, height-for-width,
  `GtkBox` space distribution, align/margins, expand propagation, flow
  lines. Backends supply a small trait (children, leaf measure, set frame,
  scroll parts). Unit tests for allocation and flow (today only checked by
  screenshots). mac switches to it; screenshots unchanged.
- Likewise the per-widget registry (`tk/mac/reg.rs`) where it is not
  AppKit-specific (props, kind, callbacks, destroy hooks) → `tk/reg.rs`.
- Backend selection: `cfg(target_os = "linux")` → gtk (today
  `not(macos)`), `macos` → mac, `windows` → win; `gdl` becomes a
  Linux-only dependency.
- `tile_core` / `tile_ui` non-UI bits:
  - `settings::home()` → `USERPROFILE` on Windows; `data_dir()` →
    `%APPDATA%\TileBoss` (the Flutter app has no Windows build, nothing
    to share).
  - `browse::places`: Known Folders (Pictures, Desktop, Downloads,
    Documents, OneDrive if present) via `SHGetKnownFolderPath`; `drives()`
    = `GetLogicalDrives` letters with volume labels; no "Computer" root
    (`/` doesn't exist) — the drive list plays that role; "up" from `C:\`
    goes to the drive list.
  - Hidden files: `FILE_ATTRIBUTE_HIDDEN|SYSTEM`, `desktop.ini`,
    `Thumbs.db`.
  - `tune_heap` / `trim_heap`: stay no-ops (big Rust allocations already
    come straight from `VirtualAlloc` via the process heap) — verify with
    the `mem` script step.
  - `tk::input::keys()`: Ctrl notation as on Linux (unit test for the
    Windows case); browser parent folder `Alt+Up` (Explorer's).
- Type-check from Linux: `rustup target add x86_64-pc-windows-msvc`,
  `cargo clippy --target x86_64-pc-windows-msvc --all-targets -- -D warnings`
  in `tool/test_all.sh` (no SDK needed to type-check, like the mac target).

Done when Linux matrix and mac CI are unchanged and the Windows target
type-checks with a stub `tk/win` (every function `todo!()`).

## W1. Skeleton: build, window, CI

- `tool/win/build.sh`: `cargo-xwin` in Docker (the `../setup` recipe,
  `messense/cargo-xwin` image is already here), x64 and ARM64,
  `+crt-static`, `/IGNORE:4099`.
- `app/build.rs` (Windows only): manifest via `embed-manifest`
  (Common Controls 6, PerMonitorV2 DPI, UTF-8 active code page,
  `supportedOS`, `asInvoker`), icon + version resource (`.ico` built from
  the icon PNGs at build time, `llvm-rc` in the xwin image), GUI
  subsystem (`windows_subsystem = "windows"`; `TB_SCRIPT` logs to a file
  / `AttachConsole` when started from a console).
- `tk/win/sys.rs`: message loop on the UI thread; hidden message-only
  window for `idle_once` from threads (`PostMessage` + queue), `idle_local`,
  `timeout` (`SetTimer`), `open_uri` / `open_folder` (`ShellExecuteW`),
  `quit`, toolkit description ("Win32, Windows 11 23H2 (build …)").
- `tk/win/shell.rs`: main window, page switcher, menu, accelerators.
  Both chrome prototypes (W2 table: A menu bar + command strip, B single
  command bar) behind `TB_WIN_CHROME=menubar|commandbar`, so CI
  screenshots show both; the loser is deleted once one is picked.
- `.github/workflows/windows.yml`: `windows-2025` and `windows-11-arm`
  runners — tests, build, `check_pe.sh` (via `llvm-readobj --coff-imports`
  or `dumpbin /imports`), scripted run, screenshots as artifacts
  (`win-run-*`). Release job builds both archs with the xwin script on
  Linux too, so the shipped binary is the cross-built one.

**W1 status (2026-12-02): done.** The real `tk/win` backend runs every
page on Windows (no `todo!()` left): containers on the shared layout,
our own labels / icon glyphs (Segoe Fluent Icons, else MDL2), common
controls for buttons, toggles, segments, check boxes, spin buttons (edit
+ up-down), scales (trackbar), entries, drop-downs, progress; settings
and other modal windows (owner disabled while open), popovers (owned
popup windows), menus (`TrackPopupMenuEx`), toasts, task dialogs for
alerts and About (details expander), `GetOpenFileName` /
`GetSaveFileName` / `SHBrowseForFolder`, `PrintWindow` screenshots.
Both chrome prototypes are in `shell.rs` behind `TB_WIN_CHROME`.
- Build: `tool/win/xwin.sh build` (cargo-xwin image
  `tool/win/xwin.Dockerfile`), `tool/win/check_pe.sh` (system DLLs only;
  `combase.dll` allowed: `windows-sys` links `CoTaskMemFree` there).
  The icon resource is written by `app/build.rs` from the PNGs (no rc).
- VM runs: `tool/win/vm_run.sh EXE OUTDIR NAME 'steps' [VAR=value]`
  runs on win22_3's desktop via an interactive scheduled task (ssh alone
  gives a desktop-less service session) and fetches log + screenshots.
- CI: `.github/workflows/windows.yml` (x64 + ARM64 runners: tests, build,
  scripted run of both chromes, screenshots `win-run-*`). The release
  cross-build job comes with W5.
- Still placeholders, for W2–W3: canvases (grey box "Canvas (Direct2D,
  W3)"), `Surface::render` (white), pointer input / `simulate`, markup
  styles (plain text), switches are check boxes, icon + text buttons
  show text only, `selectable` labels, alert extra content, dark mode.
  Page wording to adapt: "Show hidden files … names start with a dot".
- macOS CI of the W0 layout refactor: green, screenshots unchanged.

## W2. Widgets

| tk | Win32 |
|---|---|
| main window, header bar, view switcher | top-level window, title "name — Tile Boss"; chrome is one of two prototypes (W1), chosen from screenshots: **A** classic menu bar (File, Edit, View, Help) from the tk `Menu` model + a command strip under it (undo/redo left, page switcher Photos / Album / Spreads as a Segmented in the centre); **B** one Windows-11-style command bar (undo/redo, centred switcher, "…" button opening the same `Menu` as a popup menu), closer to the GNOME header bar |
| app menu + accelerators | `HMENU` + accelerator table (`TranslateAccelerator`); all accelerators per action (Ctrl+Y and Ctrl+Shift+Z both redo); `&` mnemonics |
| vbox / hbox, expand, align, margins | own container class (`TkBox`) using the shared `tk/layout.rs`; `DeferWindowPos` batches moves |
| label / markup | own `TkLabel` drawn with DirectWrite: wrap, height-for-width, markup subset (bold, italic, size, dim, colour) → `IDWriteTextLayout` ranges; selectable labels → read-only EDIT |
| button, icon button, primary | `BUTTON`; icons as glyphs of **Segoe Fluent Icons** (Win11) / **Segoe MDL2 Assets** (Win10), GNOME icon name → codepoint table (like the SF Symbol table); primary = `BS_DEFPUSHBUTTON`; icon buttons owner-drawn (glyph + label, hover/pressed from the theme) |
| toggle / Segmented / check / switch | toggle = `BS_PUSHLIKE` check; Segmented = owner-drawn linked push-like radios (one rounded pill); check = `BS_AUTOCHECKBOX`; switch = owner-drawn Windows-11 toggle switch (no native one) |
| spin, scale, entry, dropdown | EDIT + `msctls_updown32` buddy (`UDS_SETBUDDYINT` off, own number parsing for decimals), `msctls_trackbar32` with tick marks (marks → `TBM_SETTIC`), EDIT with cue banner, `COMBOBOX` `CBS_DROPDOWNLIST` |
| scrolled, paned, frame, separator | own `TkScroll` (WS_VSCROLL/HSCROLL, `SCROLLINFO`, wheel, smooth `ScrollWindowEx`), own `TkPaned` splitter, `TkBox` with border, `SS_ETCHEDHORZ` |
| group / action_row / *_row | Windows-11-Settings-style cards: rounded filled rectangles drawn by the group container, title + secondary subtitle + trailing control per row |
| nav_list (browser places) | `SysListView32` report view without header, or own list with selection pill (as mac) |
| flow / wrap_box | `TkBox` with flow kind (shared layout) |
| popover_button, menu_button | `WS_POPUP` tool window with drop shadow (`CS_DROPSHADOW`), closes on deactivate/Escape; menu button = `TrackPopupMenuEx` |
| status page, toast | big glyph + labels; toast = layered fading popup at the window bottom |
| alert / message | `TaskDialogIndirect` (custom buttons, default, destructive via `TDF_` + shield-less wording, expanded text, owner-modal) |
| modal_window (browser, prefs, shortcuts, result) | owned top-level window, owner disabled while open, own command strip for header widgets, Escape closes; Preferences titled "Settings" |
| about | TaskDialog with icon, version, links (`TDF_ENABLE_HYPERLINKS`) |
| file dialogs | `IFileOpenDialog` (`FOS_ALLOWMULTISELECT`, `FOS_PICKFOLDERS`) / `IFileSaveDialog` with filter specs from `tk::Filter` |
| progress, spinner, text view | `msctls_progress32` (+ `PBS_MARQUEE` for pulse), spinner = small owner-drawn ring (D2D) or marquee, multiline read-only EDIT |
| colour scheme | registry `AppsUseLightTheme` + `WM_SETTINGCHANGE("ImmersiveColorSet")`; Light / Dark / System from Preferences |

Fonts: the message font from `SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS)`
(Segoe UI / Segoe UI Variable), re-created on `WM_DPICHANGED`. All tk
sizes stay in logical pixels; the backend scales by `GetDpiForWindow / 96`.

**W2 status (2026-12-02): done (commandbar chosen).** The menu-bar
prototype is gone; the main window has the command bar with the "…" menu.
- Own windows paint double-buffered into a bitmap (`tk/win/paint.rs`)
  with anti-aliased shapes (signed distance per pixel): rounded cards,
  selected sidebar rows with the accent mark, toasts, frames.
- Switch: own `TkSwitch` window drawn in the Windows 11 style (accent
  track, focus ring, Space / click / row click toggle).
- Icon + text buttons: native buttons with the glyph as their image
  (`BCM_SETIMAGELIST`, six states, grey when disabled, rebuilt on DPI
  change), so hover / focus / keyboard stay native. Content set with
  `set_button_child` (pocket chips) is painted over the button's own face
  (`WM_PRINTCLIENT`, repainted with the button) and passes clicks through.
- Print orientation icons (`tb-portrait` / `tb-landscape`) drawn as 2:3
  outlines; `document-open` uses the Import glyph (the Fluent OpenFile
  glyph looked wrong on Windows 11).
- Markup: `model::markup` (Pango subset, unit-tested) → one style for the
  whole label (colour / size / bold), mixed styles side by side on a line.
- Selectable labels: right click → Copy (clipboard).
- Alerts with extra widgets (custom print size): a small dialog window
  (heading, body, widgets, affirmative button first; Escape / close =
  first response, the callback runs before the widgets go). Enter outside
  a button clicks the window's suggested button. Script step
  `custom-size:ID` opens it.
- Modal windows without header buttons (Settings) drop the empty strip.
- Popovers: own class with drop shadow, Escape closes, a click on the
  button of an open popover closes it.
- Folder picker: `IFileOpenDialog` with `FOS_PICKFOLDERS` (the `windows`
  crate for COM; W3 uses it for Direct2D / DirectWrite / WIC). Open / save
  stay on `GetOpenFileName` / `GetSaveFileName`, which show the same
  modern dialog.
- Settings: "Show hidden files" explains Windows' hidden / system marks.
- Left as is (fine in screenshots, revisit if needed): Segmented =
  linked push-like buttons (not one drawn pill), toast without fade,
  scrolling without smooth animation, About without links, spinner =
  marquee bar. Clicks were checked by reasoning and scripted steps, not
  yet by real mouse input on the VM (W3 brings input simulation).

## W3. Canvases and input

- `Cr` on Direct2D: `ID2D1HwndRenderTarget` per drawing area (or one
  `ID2D1DCRenderTarget` per paint, simpler with child HWNDs), paths via
  `ID2D1PathGeometry`, rounded rects, arcs, clip (layers / axis-aligned
  clip), dash stroke styles, transforms, `DrawBitmap` with
  linear / high-quality cubic interpolation, text via `IDWriteTextLayout`.
  Device-lost (`D2DERR_RECREATE_TARGET`) → recreate target and bitmaps.
- `Surface` = premultiplied BGRA buffer (RGBA swizzled once) →
  `ID2D1Bitmap`; offscreen drawing (assembly maps) on a WIC bitmap render
  target; PNG via the `image` crate as now.
- Input: `WM_LBUTTONDOWN/MOUSEMOVE/LBUTTONUP` with `SetCapture` → click
  and drag; `WM_MOUSEWHEEL` / `WM_MOUSEHWHEEL` with high-resolution deltas
  (precision touchpads send fractions of 120) → smooth zoom; Shift+wheel
  arrives vertical with `MK_SHIFT` (no remapping, unlike macOS); touchpad
  pinch arrives as Ctrl+wheel → zoom session; touchscreen pinch/rotate via
  `WM_GESTURE` (`GID_ZOOM`, `GID_ROTATE`) → same zoom/rotate callbacks;
  `WM_MOUSELEAVE` via `TrackMouseEvent` for hover; cursors via
  `WM_SETCURSOR` (grab / grabbing as own `.cur` resources — Windows has no
  stock open/closed hand); right-click = button 3; `input::mods` from
  `GetKeyState` of the message being handled.
- `tk::input::simulate`: post synthetic mouse / wheel messages straight to
  the target HWND (works in CI without focus, like the mac `sendEvent:`);
  `tool/win/scripted_run.ps1` repeats the mac checks (drag, scroll,
  Shift+scroll, Album Alt-drag change the placement).
- `tk::screenshot`: `PrintWindow(PW_RENDERFULLCONTENT)` into a DIB.
- Accent colour for canvases: `DwmGetColorizationColor` / registry
  `AccentColor`, refreshed on `WM_DWMCOLORIZATIONCOLORCHANGED`.

**W3 status (2026-12-02): done — on tiny-skia instead of Direct2D.**
Decided while building: canvases and offscreen surfaces render on the CPU
with tiny-skia (pure Rust, anti-aliased paths, masks, transforms,
bilinear / bicubic patterns), the same approach as cairo on Linux, where
these canvases already run well. One code path for windows and
`Surface::render` (assembly maps), no COM device-loss handling, no new
DLL imports. Direct2D stays the fallback if a machine turns out too slow.
- `tk/win/draw.rs`: `Cr` keeps cairo's model (path stored in device space
  as points are added, clip masks + clip bounds restored by save /
  restore, image source painted with `paint`). Images keep a mip chain
  (2 × 2 box) plus a 1 px transparent frame per level, so a photo is
  rasterized only where it meets the clip (any rotation) and heavy
  downscaling doesn't alias; bilinear on the mip level, bicubic only for
  > 2× upscaling. Text: GDI grey-scale AA into a coverage mask,
  composited in the current colour; Pango-style font names.
- Canvas windows render only the invalid rect (photo grids can be very
  tall) over what their ancestors draw, then `SetDIBitsToDevice`.
- Measured on win22_3 (release, 1870 × 1434 device px canvas, two
  photos): 16–26 ms a frame including rotation (was 80 ms with plain
  bicubic and whole-image rasterizing); first paint of a big photo ~50 ms
  (mip levels made once).
- Input (`tk/win/input.rs`): press / move / release with capture, double
  clicks as n_press 2, GTK-style drags, wheel with fractional notches
  (precision touchpads; touchpad pinch arrives as Ctrl+wheel), horizontal
  wheel, leave tracking, cursors (grab → hand, grabbing → size-all: no
  stock open / closed hand), touchscreen pinch / rotate via `WM_GESTURE`
  (rotation sign and feel not yet tried on real touch hardware).
  `simulate` sends mouse messages straight to the canvas window with a
  modifier override (Alt can't travel in mouse messages).
- Checks: `tool/win/scripted_run.ps1` (CI) repeats the mac run — tabs,
  export (2 prints + assembly map), result viewer, Settings, browser,
  shortcuts, custom size dialog, and the canvas input checks (drag, scroll,
  Shift+scroll rotates, Ctrl+click, Album Alt-drag: every step changes the
  placement). Same steps pass on the VM through `vm_run.sh`. Unit tests
  for `Cr` / `Surface` run on Windows (CI, VM): 54 pass.
- Canvas accent = the system highlight colour (as the switches).

## W4. Windows specifics

- Dark mode: title bar `DwmSetWindowAttribute(DWMWA_USE_IMMERSIVE_DARK_MODE)`
  (documented, 20H1+; attribute 19 before); controls via the uxtheme
  ordinals Explorer uses (`SetPreferredAppMode` #135,
  `AllowDarkModeForWindow` #133, `FlushMenuThemes` #136) loaded by
  `GetProcAddress` and skipped if missing, `SetWindowTheme(L"DarkMode_Explorer"
  / L"DarkMode_CFD")`, `WM_CTLCOLOR*` brushes; owner-drawn controls read
  the palette directly. Win11: Mica backdrop (`DWMWA_SYSTEMBACKDROP_TYPE`,
  22H2+, optional) and rounded corners come free.
- Documents (decided): every launch is its own process and window, so a
  double-clicked `.tbalbum` opens in a new window next to any running one
  (Windows' default; no single-instance code, no IPC). Files arrive via
  argv only (`on_open_files` needs no later hand-over on Windows).
  `.tblayout` behaves the same: a new window with that layout as the
  album template.
- File association without an installer: Settings → "Open .tbalbum and
  .tblayout files with Tile Boss" writes `HKCU\Software\Classes` (ProgID
  with the exe's current path, icon, `SHChangeNotify`), no admin; "Remove"
  undoes it. Moving the folder breaks the link until it's registered again
  (the button says so when the registered path differs from the exe's).
- Keyboard: Delete removes the selection; F1 shortcuts window;
  Alt+Up / Backspace in the browser; standard Ctrl+C/V/X/A in edits come
  from the controls.
- Long paths: manifest `longPathAware`; paths stay `PathBuf` (UTF-16 via
  std), no `\\?\` handling needed elsewhere.

**W4 status (2026-12-02): done.**
- Dark mode (`tk/win/theme.rs`): follows Windows' "apps" choice
  (`AppsUseLightTheme`, live on `WM_SETTINGCHANGE` / `ImmersiveColorSet`)
  or the Settings override; switching restyles every open window. Title
  bars via `DWMWA_USE_IMMERSIVE_DARK_MODE` (20, or 19 before 20H1) plus a
  `WM_NCACTIVATE` flip so a caption already on screen repaints; native
  controls via `DarkMode_Explorer` / `DarkMode_CFD` and `WM_CTLCOLOR*`
  (edits, lists, statics); popup menus via the uxtheme ordinals (looked
  up by ordinal, skipped when missing). Our drawing uses a Windows 11 dark
  palette (`classes::colors()`). Check boxes are custom-drawn in dark mode
  (themed box, our text: Windows draws their label black). Task dialogs
  (alerts, About) stay light: Windows has no dark variant. Not tried:
  native popup menus (the label Copy menu) in dark mode, Windows 10 1809
  (the code takes the 1809 paths by build number).
- File association: Settings → Files → "Open .tbalbum and .tblayout files
  with Tile Boss": Register / Remove write or delete `HKCU\Software\Classes`
  (ProgIDs `TileBoss.Album` / `TileBoss.Layout`, icon, open command,
  `OpenWithProgids`; `SHChangeNotify`), no admin; the row says when it
  points to another copy. Values and states are `model/assoc.rs` (unit
  tests). Checked on win22_3: a saved album double-clicked through the
  shell opens in a new window with that album; Remove leaves no keys.
- Keyboard (checked with real key presses through virsh): F1 opens the
  shortcuts (Windows only; listed there), Delete removes the selected
  photo, Esc closes windows, Backspace / Alt+Up go up in the browser.
  Ctrl+A / C / V / X / Z / Y in an edit field now stay with the field
  (Ctrl+A no longer selects all pockets while typing a file prefix).
- Bug fixed on the way (since W1): a window's owner was kept in `parts`,
  which `reg::subtree` walks, so closing any owned window (Settings,
  shortcuts) ran the main window's destroy hook and quit the app.
  Scripted runs never closed a window, so CI didn't notice; new `close`
  script step, used by `tool/win/scripted_run.ps1`, plus `theme:` and
  `file-types:` steps.
- Long paths: already in the manifest since W1 (`embed-manifest` default).
- Removed a per-paint timing print left in W3's canvas code.

## W5. Packaging

- `tool/win/build_release.sh` → `TileBoss-<version>-windows-x64.zip` and
  `-arm64.zip` (portable: exe + LICENSE).
- Portable zip only (decided): no installer, MSI, Start menu entry or
  Apps entry. Settings and templates live in `%APPDATA%\TileBoss`, so
  replacing the exe is the update. File types: see W4.
- Signing: unsigned builds hit SmartScreen ("More info → Run anyway").
  Signing follows `../setup/SIGNING-HANDOFF.md` if a certificate becomes
  available (Azure Trusted Signing is the cheapest route).

**W5 status (2026-12-02): done.**
- `tool/win/build_release.sh [x64|arm64]` (cargo-xwin from Linux, both
  by default) → `dist/win/TileBoss-<version>-windows-{x64,arm64}.zip` +
  `SHA256SUMS`; each zip holds one folder with `TileBoss.exe`,
  `README.txt` (`data/win/README.txt`: running, SmartScreen, file types,
  updating / removing, `%APPDATA%\TileBoss`), `LICENSE.txt`, `NOTICE.txt`
  (CRLF). Both exes pass `check_pe.sh` (x64 ≈ 2.4 MB zipped, arm64 2.2 MB).
- The exe carries version information (`app/build.rs`, `RT_VERSION` from
  the Cargo version: description, product, copyright, original file
  name), shown by Explorer's Properties and Task Manager.
- CI: each Windows runner (x64, ARM64) also builds release and runs
  `tool/win/package.ps1`: same zip, then the unzipped app is checked
  (version info, starts, saves an album, opens it from argv); the zips
  are uploaded as `TileBoss-windows-<runner>` artifacts.
- Checked on win22_3: the x64 zip unzipped with Expand-Archive runs from
  its folder; Register there, a saved album opened through the shell
  opens in that copy; Remove leaves no keys; `package.ps1` passes under
  Windows PowerShell 5.1 too.
- Unsigned (SmartScreen on first start, as README says).

## Testing

- Core/model tests run on the Windows runners (paths with drive letters,
  `browse` places and hidden-attribute tests behind `cfg(windows)`).
- `TB_SCRIPT` + screenshots on `windows-2025` (Server 2025 ≈ Win11 24H2
  UI) and `windows-11-arm`; light and dark runs.
- Final check on a real Windows 11 machine and a Windows 10 22H2 VM
  (floor + Segoe MDL2 fallback); `vm-tools` may already have a recipe.
- Wine: optional smoke test from Linux only (Direct2D/DirectWrite under
  Wine are incomplete, not a gate).

## Estimate

`tk/mac` is ~5.7k lines; `tk/win` should be similar (~5–6k), minus the
layout/registry code W0 makes shared. Order: W0 → W1 (window + both chrome prototypes +
empty pages on CI) → W2 widgets page by page (Photos, Album, Spreads,
Preferences, export) → W3 → W4 → W5, screenshots on CI at every step.

## Risks

- Dark mode in Win32 is half-supported: checkbox / radio / group-box text
  and some combo parts ignore the dark theme. Mitigation: owner-draw the
  few control kinds we use in rows (switch, segmented, icon buttons are
  owner-drawn anyway); worst case ship light-only controls on dark pages
  until fixed.
- Undocumented uxtheme ordinals can change; they're optional and looked
  up at runtime, failing closed to the light theme.
- No native touchpad rotate on Windows (no DirectManipulation planned):
  rotate stays Shift+wheel and the UI controls; touchscreens get
  `WM_GESTURE`.
- GitHub's `windows-11-arm` runner availability; ARM64 then only
  cross-built and checked by hand.

## Decisions (2026-12-02)

1. Floor: Windows 10 1809 (decided). It doesn't change how the app looks
   on Windows 11: all fallbacks are runtime checks.
2. Window chrome: decided after W1 from prototype screenshots (A menu
   bar + command strip, B single command bar).
3. `.tbalbum` and `.tblayout` opened while the app runs: new window (new
   process). With several windows open there is no right one to send a
   file to.
4. Distribution: portable zip only, no MSI.
