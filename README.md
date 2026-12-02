# Tile Boss (GNOME)

Cut photos into separate prints that read as one picture across the pockets,
gaps and spine of a slip-in photo album. A Rust remake of `../tile_boss`
(Flutter) with a native GNOME user interface.

One binary runs on Ubuntu 20.04 through the newest releases:

| System has | UI used |
|---|---|
| libadwaita (on GTK 4) | Adwaita widgets; newer ones (alert/about dialogs) where the installed version has them |
| GTK 4 without libadwaita | the same pages with plain GTK 4 widgets |
| GTK 3 only (Ubuntu 20.04) | the same pages with GTK 3 widgets |

GTK, libadwaita, cairo and pango are **loaded at runtime with `dlopen`**,
never linked. All Rust code is linked statically; the binary only needs
`libc`, `libm`, `libdl`, `libpthread` and `libgcc_s`, from glibc 2.31 on.
See [PLAN.md](PLAN.md) for why it isn't a static musl binary.

## Layout

```
app/              binary crate `tile-boss` (main.rs only)
crates/tile_core/ imaging, layout, geometry, export (ported from tile_boss, unchanged logic)
crates/gdl/       runtime-loaded GTK 3 / GTK 4 / libadwaita / cairo / pango bindings
crates/tile_ui/   app state + pages, written once over a small widget layer (tk/)
data/             desktop entry, icon, install.sh
tool/             release build (Docker, Ubuntu 20.04), ELF check, Ubuntu test matrix
```

## Develop

Requirements: Rust (stable ≥ 1.88), GTK 3 or GTK 4 runtime libraries.
No `-dev` packages, headers or pkg-config files are needed.

```sh
cargo run                          # best toolkit available
TB_UI=gtk3 cargo run               # force a tier: adw | gtk4 | gtk3
cargo test --workspace
tool/test_all.sh                   # tests, clippy -D warnings, rustfmt check
```

## Release

```sh
tool/build_release.sh   # dist/tile-boss + dist/tile-boss-<ver>-linux-x86_64.tar.gz
tool/test_matrix.sh     # runs dist/tile-boss on Ubuntu 20.04 / 22.04 / 24.04 in Docker
tool/win/build_release.sh  # dist/win/TileBoss-<ver>-windows-{x64,arm64}.zip (portable, via cargo-xwin)
```

Install from the tarball: `./install.sh` (to `~/.local`), or
`sudo ./install.sh` (to `/usr/local`); `PREFIX=...` picks another place.

Settings and saved templates live in `~/.local/share/dev.tileboss.tile_boss`,
the same place and format as the Flutter app, so both share them.

## Files

| Extension | Holds | |
|---|---|---|
| `.tbalbum` | a project: album layout, spreads, photo placements | Open/Save Project |
| `.tblayout` | an album layout (template) | Album → import/export |

Both are JSON inside. Open dialogs also take `.json` (older versions and
the Flutter app, whose dialogs only show `.json`: rename to use a file
there). `tile-boss FILE…` opens albums and layouts; `install.sh` registers
the types (`application/x-tileboss-album`, `application/x-tileboss-layout`)
so Files opens them in Tile Boss, and the Mac app declares them for Finder.

### macOS

Native AppKit build (macOS 13 Ventura or newer, Intel and Apple Silicon),
made on CI by `tool/mac/build_app.sh`: the `TileBoss-mac` artifact of the
macOS workflow holds `TileBoss-<ver>-mac.dmg` (drag Tile Boss to
Applications) and a zip. The app is ad-hoc signed, not notarized: on first
launch right-click → Open, or run
`xattr -dr com.apple.quarantine "/Applications/Tile Boss.app"`.

Settings and templates live in
`~/Library/Application Support/dev.tileboss.tile-boss`, shared with the
Flutter Mac app.

## License

[Apache License 2.0](LICENSE). Free for any use, including commercial;
redistributions and derivative works must keep the [NOTICE](NOTICE) file
crediting the author.
