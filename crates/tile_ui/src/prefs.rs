//! Preferences: appearance, photo picker, performance, storage.

use crate::app::{Topic, app};
use crate::model::settings::{ThemeMode, ThumbSize};
use crate::tk::{self, Align, Segmented};

fn change(f: impl FnOnce(&mut crate::model::settings::Settings)) {
    let a = app();
    {
        let mut st = a.st.borrow_mut();
        f(&mut st.settings);
        st.settings.save();
    }
    a.notify(&[Topic::Settings]);
}

pub fn show() {
    let (win, _header, content) = tk::modal_window(app().window.get(), "Preferences", 640, 620);
    let st = app().st.borrow();
    let s = &st.settings;

    let appearance = tk::group("Appearance", "");
    let themes = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];
    let theme = Segmented::new(
        &["System", "Light", "Dark"],
        themes.iter().position(|t| *t == s.theme).unwrap_or(0),
        move |i| {
            change(|s| s.theme = themes[i]);
            crate::app::apply_theme(themes[i]);
            // Canvases pick their colours when drawing.
            crate::app::app().notify(&[Topic::Project, Topic::Library]);
        },
    );
    let theme_row = tk::action_row("Style", "Follow the system or force light / dark");
    tk::add(theme_row, theme.widget.valign(Align::Center));
    tk::add(appearance, theme_row);

    let picker = tk::group("Photo picker", "");
    let mode = Segmented::new(
        &["Built-in", "System dialog"],
        if s.picker.built_in { 0 } else { 1 },
        |i| change(|s| s.picker.built_in = i == 0),
    );
    let mode_row = tk::action_row(
        "Picker",
        "The built-in browser shows thumbnails and a large preview",
    );
    tk::add(mode_row, mode.widget.valign(Align::Center));
    tk::add(picker, mode_row);
    let sizes = ThumbSize::ALL;
    let size = Segmented::new(
        &["S", "M", "L"],
        sizes
            .iter()
            .position(|t| *t == s.picker.thumb_size)
            .unwrap_or(1),
        move |i| change(|s| s.picker.thumb_size = sizes[i]),
    );
    let size_row = tk::action_row("Thumbnail size", "Size of photos in the browser grid");
    tk::add(size_row, size.widget.valign(Align::Center));
    tk::add(picker, size_row);
    let (hidden_row, _) = tk::switch_row(
        "Show hidden files",
        if cfg!(windows) {
            "Folders and files marked hidden or system"
        } else {
            "Folders and files whose names start with a dot"
        },
        s.picker.show_hidden,
        |v| change(|s| s.picker.show_hidden = v),
    );
    tk::add(picker, hidden_row);

    let perf = tk::group("Performance", "");
    let (at_once_row, _) = tk::spin_row(
        "Photos at once when exporting",
        "More is faster but needs memory for each photo at full size: about 150 MB for 50 MP",
        (1.0, tile_core::export::MAX_PHOTOS_AT_ONCE as f64, 1.0),
        0,
        s.export.photos_at_once as f64,
        "",
        |v| change(|s| s.export.photos_at_once = v as u32),
    );
    tk::add(perf, at_once_row);

    let about = tk::group("Storage", "");
    let data_row = tk::action_row("Settings and saved templates", "");
    tk::row_set_subtitle(data_row, &s.dir().display().to_string());
    tk::add(about, data_row);
    let tk_row = tk::action_row("Toolkit", "");
    tk::row_set_subtitle(tk_row, &tk::sys::toolkit_summary());
    tk::add(about, tk_row);
    let core_row = tk::action_row("Core", "");
    tk::row_set_subtitle(
        core_row,
        &format!(
            "Tile Boss {} · core {}",
            env!("CARGO_PKG_VERSION"),
            tile_core::core_version()
        ),
    );
    tk::add(about, core_row);
    drop(st);

    let body = tk::vbox(24).margins(24, 24, 24, 24);
    tk::add(body, appearance);
    tk::add(body, picker);
    tk::add(body, perf);
    #[cfg(windows)]
    tk::add(body, file_types_group());
    tk::add(body, about);
    tk::add(content, tk::scrolled(tk::clamp(body, 600)).expand());

    app().on_scoped(win, &[Topic::Settings], move || {
        let st = app().st.borrow();
        let built_in = st.settings.picker.built_in;
        size_row.sensitive(built_in);
        hidden_row.sensitive(built_in);
    });
    tk::close_on_escape(win);
    tk::present(win);
}

/// Windows: open `.tbalbum` / `.tblayout` with this copy (the portable zip
/// has no installer to set it up).
#[cfg(windows)]
fn file_types_group() -> tk::W {
    use std::cell::Cell;
    use std::rc::Rc;

    use crate::model::assoc::{State, describe};
    let g = tk::group("Files", "");
    let row = tk::action_row("Open .tbalbum and .tblayout files with Tile Boss", "");
    // (row, Register, Remove), filled in once the buttons exist.
    let parts: Rc<Cell<Option<(tk::W, tk::W, tk::W)>>> = Rc::new(Cell::new(None));
    let refresh = {
        let parts = parts.clone();
        move |err: Option<String>| {
            let Some((row, register, remove)) = parts.get() else {
                return;
            };
            let state = tk::sys::file_types_state();
            let text = match err {
                Some(e) => e,
                None => describe(&state),
            };
            tk::row_set_subtitle(row, &text);
            register.sensitive(state != State::Here);
            remove.sensitive(state != State::Off);
        }
    };
    let r = refresh.clone();
    let register = tk::button("Register", move || {
        r(tk::sys::register_file_types().err());
    });
    let r = refresh.clone();
    let remove = tk::button("Remove", move || {
        r(tk::sys::unregister_file_types().err());
    });
    let buttons = tk::hbox(6).valign(Align::Center);
    tk::add(buttons, register);
    tk::add(buttons, remove);
    tk::add(row, buttons);
    tk::add(g, row);
    parts.set(Some((row, register, remove)));
    refresh(None);
    g
}
