//! Scripted runs for tests and screenshots (no input tools needed).
//!
//! `TB_SCRIPT` holds `;`-separated steps run in order after start:
//!
//! | step | does |
//! |---|---|
//! | `wait:MS` | wait |
//! | `open:PATH[,PATH…]` | open photos |
//! | `project:PATH` | load a project |
//! | `new` | start a new project (no prompt) |
//! | `tab:photos\|album\|spreads` | switch tab |
//! | `select:ID[,ID…]` | select pockets on the current spread |
//! | `assign` | put the selected photo on the selected pockets |
//! | `pocket:ID` | select a pocket in the album editor |
//! | `custom-size:ID` | open the custom print size dialog of pocket ID (an alert with a form) |
//! | `freeform:L\|R` | make a page freeform |
//! | `spread:N` | show spread N (1-based) |
//! | `addspread` | add a spread |
//! | `export:DIR` | export the project to DIR |
//! | `result` | open the result viewer of the last export |
//! | `calibration:DIR` | export calibration prints |
//! | `browser:DIR` | open the built-in photo browser at DIR |
//! | `prefs` | open preferences |
//! | `theme:system\|light\|dark` | switch the colour scheme (not saved) |
//! | `file-types:register\|remove\|state` | Windows: set up / undo the .tbalbum / .tblayout association, print its state |
//! | `about` | open the about dialog |
//! | `shortcuts` | open the keyboard shortcuts window |
//! | `close` | close the frontmost modal window (as Esc or its close button would) |
//! | `click:ID[,MODS]` | click pocket ID on the current tab's canvas |
//! | `drag:ID,DX,DY[,MODS]` | drag from pocket ID by (DX, DY) pixels |
//! | `scroll:ID,N[,MODS]` | N wheel notches over pocket ID (positive = down) |
//! | `placement:ID` | print the placement of the photo on pocket ID (Spreads) or the pocket's rect (Album) |
//! | `remove:PATH[,PATH…]\|all` | remove photos from the library (spreads using them are emptied, no prompt) |
//! | `mem:LABEL` | print the resident memory (Linux) |
//! | `shot:PATH` | screenshot the active window to PATH (PNG) |
//! | `save:PATH` | save the project |
//! | `quit` | quit |
//!
//! `MODS` is any of `shift`, `ctrl`, `alt` joined by `+`. Pointer steps send
//! synthetic events through the toolkit (macOS only; skipped elsewhere).
//!
//! Waits for photo loading and exports to finish before each step.

use std::cell::RefCell;
use std::collections::VecDeque;

use crate::app::{Tab, Topic, app};

thread_local! {
    static STEPS: RefCell<VecDeque<String>> = const { RefCell::new(VecDeque::new()) };
}

pub fn startup() {
    let Ok(script) = std::env::var("TB_SCRIPT") else {
        return;
    };
    STEPS.with(|s| {
        s.borrow_mut().extend(
            script
                .split(';')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty()),
        )
    });
    crate::tk::sys::timeout_once(600, next);
}

fn busy() -> bool {
    let st = app().st.borrow();
    st.lib.loading > 0 || crate::export::running()
}

fn next() {
    if busy() {
        crate::tk::sys::timeout_once(100, next);
        return;
    }
    let Some(step) = STEPS.with(|s| s.borrow_mut().pop_front()) else {
        return;
    };
    let (cmd, arg) = step.split_once(':').unwrap_or((step.as_str(), ""));
    let mut delay = 250;
    eprintln!("script: {step}");
    let a = app();
    match cmd {
        "wait" => delay = arg.parse().unwrap_or(500),
        "open" => {
            for (i, p) in arg.split(',').enumerate() {
                crate::photos::open_photo(p, i == 0);
            }
        }
        "project" => crate::actions::load_project_file(arg),
        "new" => crate::actions::new_project_now(),
        "tab" => a.show_tab(match arg {
            "album" => Tab::Album,
            "spreads" => Tab::Spreads,
            _ => Tab::Photos,
        }),
        "select" => {
            a.st.borrow_mut().sel.selected = arg.split(',').map(str::to_string).collect();
            a.notify(&[Topic::Selection]);
        }
        "assign" => crate::spreads::assign_selected_photo(),
        "pocket" => crate::template::select_pocket(arg),
        // The custom print size dialog of a pocket (an alert with a form).
        "custom-size" => crate::template::ask_custom_size(arg),
        "freeform" => crate::template::make_freeform(if arg == "R" {
            crate::model::edit::EditPage::Right
        } else {
            crate::model::edit::EditPage::Left
        }),
        "spread" => {
            let n: usize = arg.parse().unwrap_or(1);
            a.st.borrow_mut().sel.show_spread(n.saturating_sub(1));
            a.notify(&[Topic::Selection]);
        }
        "addspread" => a.edit(|h| h.add_spread(None)),
        "export" => crate::export::export_project_to(arg),
        "calibration" => crate::export::export_calibration_to(arg),
        "result" => crate::export::show_result(),
        "browser" => crate::browser::show(Some(arg.to_string()), true, |p| {
            for (i, x) in p.iter().enumerate() {
                crate::photos::open_photo(x, i == 0);
            }
        }),
        "prefs" => crate::prefs::show(),
        "close" => match crate::tk::top_modal() {
            Some(w) => crate::tk::close(w),
            None => eprintln!("script: no window to close"),
        },
        #[cfg(windows)]
        "file-types" => {
            let r = match arg {
                "register" => crate::tk::sys::register_file_types(),
                "remove" => crate::tk::sys::unregister_file_types(),
                _ => Ok(()),
            };
            if let Err(e) = r {
                eprintln!("file-types: {e}");
            }
            eprintln!("file-types: {:?}", crate::tk::sys::file_types_state());
        }
        "theme" => match crate::model::settings::ThemeMode::parse(arg) {
            Some(t) => crate::app::apply_theme(t),
            None => eprintln!("script: unknown theme {arg:?}"),
        },
        "about" => crate::actions::about(),
        "shortcuts" => crate::actions::shortcuts(),
        "click" | "drag" | "scroll" => pointer(cmd, arg),
        "placement" => {
            if a.current_tab() == Tab::Album {
                eprintln!("pocket {arg}: {:?}", crate::template::pocket_rect(arg));
            } else {
                eprintln!("placement {arg}: {:?}", crate::spreads::placement_of(arg));
            }
        }
        "remove" => {
            let paths: Vec<String> = if arg == "all" {
                a.st.borrow()
                    .lib
                    .photos
                    .iter()
                    .map(|p| p.path.clone())
                    .collect()
            } else {
                arg.split(',').map(str::to_string).collect()
            };
            for p in paths {
                crate::photos::remove_photo_now(&p);
            }
        }
        "mem" => {
            let rss = std::fs::read_to_string("/proc/self/status")
                .ok()
                .and_then(|s| {
                    s.lines()
                        .find(|l| l.starts_with("VmRSS:"))
                        .map(|l| l[6..].trim().to_string())
                })
                .unwrap_or_else(|| "?".into());
            eprintln!("mem {arg}: {rss}");
        }
        "shot" => screenshot(arg),
        "save" => {
            a.st.borrow_mut().project_path = Some(arg.to_string());
            crate::actions::save_project(false);
        }
        // Write the open project's path (or nothing) to a file: lets CI
        // check what a launch with a document opened.
        "project-path" => {
            let p = a.st.borrow().project_path.clone().unwrap_or_default();
            let _ = std::fs::write(arg, p);
        }
        "quit" => {
            crate::tk::shell::quit();
            return;
        }
        _ => eprintln!("script: unknown step {step}"),
    }
    crate::tk::sys::timeout_once(delay, next);
}

fn parse_mods(s: Option<&str>) -> u32 {
    use crate::tk::input::{ALT, CTRL, SHIFT};
    s.unwrap_or("").split('+').fold(0, |m, k| match k {
        "shift" => m | SHIFT,
        "ctrl" | "cmd" => m | CTRL,
        "alt" => m | ALT,
        _ => m,
    })
}

/// `click` / `drag` / `scroll` steps on a pocket of the current canvas.
fn pointer(cmd: &str, arg: &str) {
    use crate::tk::input::{Sim, simulate};
    let parts: Vec<&str> = arg.split(',').collect();
    let num = |i: usize| {
        parts
            .get(i)
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    let point = if app().current_tab() == Tab::Album {
        crate::template::pocket_point(parts[0])
    } else {
        crate::spreads::pocket_point(parts[0])
    };
    let Some((w, x, y)) = point else {
        eprintln!("script: no pocket {}", parts[0]);
        return;
    };
    let sim = match cmd {
        "click" => Sim::Click {
            x,
            y,
            mods: parse_mods(parts.get(1).copied()),
        },
        "drag" => Sim::Drag {
            x,
            y,
            dx: num(1),
            dy: num(2),
            mods: parse_mods(parts.get(3).copied()),
        },
        _ => Sim::Scroll {
            x,
            y,
            dy: num(1) as i32,
            mods: parse_mods(parts.get(2).copied()),
        },
    };
    if !simulate(w, sim) {
        eprintln!("script: {cmd} not supported on this toolkit");
    }
}

/// Save the active window (dialogs included) as PNG.
pub fn screenshot(path: &str) {
    let win = crate::tk::top_modal().unwrap_or_else(|| app().window.get());
    crate::tk::shell::screenshot(win, path);
    eprintln!("screenshot: {path}");
}
