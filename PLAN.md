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
