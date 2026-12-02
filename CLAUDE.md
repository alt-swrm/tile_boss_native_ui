# Tile Boss (GNOME)

Rust remake of `../tile_boss` (Flutter). Design and status: `PLAN.md`.

## Rules

- Never link GTK/libadwaita/cairo/pango: everything goes through `crates/gdl`
  (`dynlib!` tables, loaded with dlopen). Add a symbol to the right table:
  `gtk` = same signature in GTK 3 and 4, else `gtk3` / `gtk4`; version-specific
  ones go in `optional { }` and are checked with `<lib>::has::name()`.
  Check signatures against both GTK versions (e.g. `gtk_widget_translate_coordinates`
  takes ints in GTK 3, doubles in GTK 4).
- Pages use `crates/tile_ui/src/tk` only (works on adw, GTK 4, GTK 3,
  AppKit and, being written, Win32); a new widget kind gets a tk function in
  `tk/gtk` (all three GTK paths), `tk/mac` and `tk/win`. Type-check the
  other sides from Linux with `cargo clippy --target x86_64-apple-darwin`
  / `--target x86_64-pc-windows-msvc` (`--all-targets -- -D warnings`;
  `tool/test_all.sh` does both). Mac runs only on the macOS CI (`macos.yml`,
  screenshots as artifacts); Windows on the `win22_3` VM (see PLAN.md).
- AppKit and Win32 have no GTK-style layout: both use the shared
  `tk/layout.rs` (backends implement its `Host` trait); keep it
  toolkit-free and unit-tested.
- `tk/mac` must not use APIs newer than macOS 13 (minos 13.0, checked by
  `tool/mac/check_macho.sh`).
- Pure logic lives in `tile_core` or `tile_ui/src/model` with unit tests.
- State: `app().st` (RefCell). Mutate, drop the borrow, then
  `app().notify(&[Topic::...])`. Refreshers run inside `tk::quietly`, so tk
  value callbacks don't fire for programmatic changes. Refreshers on widgets
  that get rebuilt must use `app().on_scoped(widget, ...)`.
- The release binary must pass `tool/check_elf.sh` (glibc ≤ 2.31, libc-only deps).

## Testing

- `tool/test_all.sh` (fmt, clippy -D warnings, tests); `--ui` adds scripted
  Xvfb runs of each tier on this machine.
- `TB_SCRIPT` drives the app for screenshots/tests (steps in `src/testing.rs`);
  `TB_UI=adw|gtk4|gtk3` forces a tier; `TB_DATA_DIR` isolates settings.
  Always run UI checks under Xvfb with `GDK_BACKEND=x11`, never on the user's display.
- `tool/build_release.sh` then `tool/test_matrix.sh` checks Ubuntu 20.04/22.04/24.04
  in Docker (screenshots in `dist/matrix/<version>/`). Don't use `xvfb-run` in
  the containers (hangs as non-root); start Xvfb directly.
