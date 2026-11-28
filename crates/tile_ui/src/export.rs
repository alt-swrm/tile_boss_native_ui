//! Export settings, export of all spreads / calibration prints, and the
//! assembled result (also saved as `assembly/*.png` maps).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use tile_core::export::{AssemblyTile, ExportReport, ExportSettings, ExportedFile, OutputFormat};
use tile_core::layout::{AlbumTemplate, ResolvedSpread};

use crate::app::{Topic, app};
use crate::filedlg;
use crate::model::settings::DialogKind;
use crate::tk::draw::{Cr, Rgba, Surface, drawing};
use crate::tk::{self, Align, Segmented, W, input};

/// Resolution of assembled previews and saved maps.
pub const ASSEMBLY_PX_PER_MM: f64 = 4.0;

/// One spread put back together from its exported files.
pub struct Assembled {
    /// 1-based spread number, 0 for a calibration set.
    pub spread_no: u32,
    pub image: Surface,
    pub files: Vec<ExportedFile>,
    pub layout: ResolvedSpread,
}

impl Assembled {
    fn title(&self) -> String {
        if self.spread_no == 0 {
            "Calibration".into()
        } else {
            format!("Spread {}", self.spread_no)
        }
    }
}

#[derive(Default)]
struct ExportState {
    busy: bool,
    progress: Option<f64>,
    status: Option<String>,
    report: Option<ExportReport>,
    error: Option<String>,
    out_dir: String,
}

thread_local! {
    static STATE: RefCell<ExportState> = RefCell::new(ExportState::default());
    static ASSEMBLED: RefCell<Rc<Vec<Assembled>>> = RefCell::new(Rc::new(Vec::new()));
    static RUNNING: Cell<bool> = const { Cell::new(false) };
}

/// An export (or its assembly) is in progress.
pub fn running() -> bool {
    RUNNING.with(|r| r.get())
}

fn update(f: impl FnOnce(&mut ExportState)) {
    STATE.with(|s| f(&mut s.borrow_mut()));
    app().notify(&[Topic::Export]);
}

fn settings() -> ExportSettings {
    app().st.borrow().settings.export.clone()
}

fn set_settings(f: impl FnOnce(&mut ExportSettings)) {
    let a = app();
    {
        let mut st = a.st.borrow_mut();
        f(&mut st.settings.export);
        st.settings.save();
    }
    a.notify(&[Topic::Settings]);
}

const DPIS: [u32; 5] = [150, 200, 300, 400, 600];

pub fn panel() -> W {
    let g = tk::group(
        "Export",
        "Separate print files, grouped by print size, for the photo lab.",
    );

    let dpi = tk::dropdown(&["150", "200", "300", "400", "600"], 2, |i| {
        set_settings(|s| s.dpi = DPIS[i])
    })
    .valign(Align::Center);
    let dpi_row = tk::action_row("Resolution", "Dots per inch of the print files");
    tk::add(dpi_row, dpi);
    tk::add(g, dpi_row);

    let format = Segmented::new(&["JPEG", "PNG"], 0, |i| {
        set_settings(|s| {
            s.format = if i == 0 {
                OutputFormat::Jpeg
            } else {
                OutputFormat::Png
            }
        })
    });
    let format_row = tk::action_row("Format", "");
    tk::add(format_row, format.widget.valign(Align::Center));
    tk::add(g, format_row);

    let (quality_row, quality) =
        tk::spin_row("JPEG quality", "", (50.0, 100.0, 1.0), 0, 95.0, "", |v| {
            set_settings(|s| s.jpeg_quality = v as u8)
        });
    tk::add(g, quality_row);

    let prefix = tk::entry("", "s", |v| set_settings(|s| s.file_prefix = v))
        .valign(Align::Center)
        .size(90, -1);
    let prefix_row = tk::action_row(
        "File prefix",
        "Spread number is appended: s → s01_L-c1-r1.jpg",
    );
    tk::add(prefix_row, prefix);
    tk::add(g, prefix_row);

    let folder_label = tk::label("Choose…").ellipsize_middle().max_width_chars(18);
    let folder = tk::button("", choose_folder).valign(Align::Center);
    unsafe {
        let h = tk::hbox(6);
        tk::add(h, tk::icon("folder-symbolic", 16));
        tk::add(h, folder_label);
        if gdl::is_gtk4() {
            gdl::gtk4::gtk_button_set_child(folder.0, h.0);
        } else {
            let old = gdl::gtk3::gtk_container_get_children(folder.0);
            if !old.is_null() {
                gdl::gtk3::gtk_widget_destroy((*old).data);
                gdl::glib::g_slist_free(old);
            }
            gdl::gtk3::gtk_container_add(folder.0, h.0);
        }
    }
    let folder_row = tk::action_row("Output folder", "");
    tk::add(folder_row, folder);
    tk::add(g, folder_row);

    // Actions, progress and result.
    let export = tk::icon_text_button(
        "document-print-symbolic",
        "Export All Spreads",
        export_project,
    )
    .class("suggested-action");
    let calib = tk::button("Calibration Sheet", export_calibration).tooltip(
        "Test prints with a grid and diagonals across the whole spread: print cheaply, slot in, check the alignment, adjust gaps and hidden edges.",
    );
    let buttons = tk::hbox(8);
    tk::add(buttons, export.hexpand(true));
    tk::add(buttons, calib);
    let progress = tk::progress();
    let status = tk::label("")
        .class("dim-label")
        .xalign(0.0)
        .class("caption");
    let result = tk::label("").xalign(0.0).wrap().selectable();
    let warnings = tk::label("")
        .xalign(0.0)
        .wrap()
        .class("error")
        .class("caption");
    let show = tk::icon_text_button("view-reveal-symbolic", "Show Result", show_result);
    let open = tk::icon_text_button("folder-open-symbolic", "Open Folder", open_folder);
    let after = tk::hbox(8);
    tk::add(after, show);
    tk::add(after, open);
    let error = tk::label("").xalign(0.0).wrap().class("error").selectable();
    let hint = tk::label("")
        .xalign(0.0)
        .wrap()
        .class("dim-label")
        .class("caption");
    let inner = tk::vbox(8).margins(12, 12, 12, 12);
    for w in [
        buttons, hint, progress, status, result, warnings, after, error,
    ] {
        tk::add(inner, w);
    }
    tk::add(g, tk::list_row(inner));

    app().on_any(
        &[Topic::Settings, Topic::Export, Topic::Project],
        move || {
            let st = app().st.borrow();
            let s = &st.settings.export;
            tk::set_dropdown(dpi, DPIS.iter().position(|d| *d == s.dpi).unwrap_or(2));
            format.set(if s.format == OutputFormat::Jpeg { 0 } else { 1 });
            quality_row.visible(s.format == OutputFormat::Jpeg);
            tk::set_spin(quality, s.jpeg_quality as f64);
            if unsafe { gdl::gtk::gtk_widget_has_focus(prefix.0) } == 0 {
                tk::set_entry(prefix, &s.file_prefix);
            }
            let has_folder = !s.out_dir.is_empty();
            tk::set_text(
                folder_label,
                if has_folder { &s.out_dir } else { "Choose…" },
            );
            folder.tooltip(if has_folder {
                &s.out_dir
            } else {
                "Where the print files go"
            });
            let valid = tile_core::layout::resolve(&st.hist.project.template).is_ok();
            let has_photos = st
                .hist
                .project
                .spreads
                .iter()
                .any(|sp| !sp.groups.is_empty());
            STATE.with(|e| {
                let e = e.borrow();
                export.sensitive(!e.busy && has_folder && valid && has_photos);
                calib.sensitive(!e.busy && has_folder && valid);
                folder.sensitive(!e.busy);
                tk::set_text(
                    hint,
                    if !has_folder {
                        "Choose an output folder first."
                    } else if !valid {
                        "Fix the album template first."
                    } else if !has_photos {
                        "Put photos on a spread to export it."
                    } else {
                        ""
                    },
                );
                hint.visible(!e.busy && (!has_folder || !valid || !has_photos));
                progress.visible(e.busy);
                match e.progress {
                    Some(p) => tk::set_progress(progress, p, None),
                    None => unsafe { gdl::gtk::gtk_progress_bar_pulse(progress.0) },
                }
                status.visible(e.status.is_some());
                tk::set_text(status, e.status.as_deref().unwrap_or(""));
                match &e.report {
                    Some(r) => {
                        let mut by_label: BTreeMap<&str, usize> = BTreeMap::new();
                        for f in &r.files {
                            *by_label.entry(f.print_label.as_str()).or_default() += 1;
                        }
                        let mut text = format!("Exported {} files", r.files.len());
                        for (l, n) in by_label {
                            text += &format!("\n{l}: {n} prints");
                        }
                        text += "\nSpread maps saved in assembly/";
                        tk::set_text(result, &text);
                        result.visible(true);
                        tk::set_text(
                            warnings,
                            &r.warnings
                                .iter()
                                .map(|w| format!("⚠ {w}"))
                                .collect::<Vec<_>>()
                                .join("\n"),
                        );
                        warnings.visible(!r.warnings.is_empty());
                        after.visible(!e.busy);
                    }
                    None => {
                        result.visible(false);
                        warnings.visible(false);
                        after.visible(false);
                    }
                }
                tk::set_text(
                    error,
                    &e.error
                        .as_ref()
                        .map(|x| format!("Export failed: {x}"))
                        .unwrap_or_default(),
                );
                error.visible(e.error.is_some());
            });
        },
    );
    // Pulse the progress bar while the total isn't known.
    gdl::timeout(120, move || {
        STATE.with(|e| {
            let e = e.borrow();
            if e.busy && e.progress.is_none() {
                unsafe { gdl::gtk::gtk_progress_bar_pulse(progress.0) };
            }
        });
        true
    });
    g
}

fn choose_folder() {
    let cur = settings().out_dir;
    filedlg::folder(DialogKind::Export, "Export Here", Some(&cur), |dir| {
        set_settings(|s| s.out_dir = dir)
    });
}

fn export_project() {
    let s = settings();
    let p = app().st.borrow().hist.project.clone();
    run(p.template.clone(), s.out_dir.clone(), move |progress| {
        tile_core::export::export_project(&p, &s, progress)
    });
}

fn export_calibration() {
    let mut s = settings();
    s.file_prefix = "calib".into();
    let t = app().st.borrow().hist.project.template.clone();
    let t2 = t.clone();
    run(t, s.out_dir.clone(), move |_| {
        tile_core::export::export_calibration(&t2, &s)
    });
}

/// For scripts: export the project to `dir`.
pub fn export_project_to(dir: &str) {
    set_settings(|s| s.out_dir = dir.to_string());
    export_project();
}

pub fn export_calibration_to(dir: &str) {
    set_settings(|s| s.out_dir = dir.to_string());
    export_calibration();
}

type Job =
    Box<dyn FnOnce(&(dyn Fn(u32, u32) + Sync)) -> tile_core::export::Result<ExportReport> + Send>;

/// Run `job` in the background, then assemble the result, save the maps
/// and show the preview.
fn run(
    template: AlbumTemplate,
    out_dir: String,
    job: impl FnOnce(&(dyn Fn(u32, u32) + Sync)) -> tile_core::export::Result<ExportReport>
    + Send
    + 'static,
) {
    let job: Job = Box::new(job);
    RUNNING.with(|r| r.set(true));
    update(|e| {
        *e = ExportState {
            busy: true,
            status: Some("Rendering…".into()),
            out_dir: out_dir.clone(),
            ..Default::default()
        }
    });
    std::thread::spawn(move || {
        let last = std::sync::Mutex::new(std::time::Instant::now());
        let progress = |done: u32, total: u32| {
            let mut l = last.lock().unwrap();
            if l.elapsed().as_millis() > 50 || done == total {
                *l = std::time::Instant::now();
                gdl::idle_once(move || {
                    update(|e| e.progress = (total > 0).then(|| done as f64 / total as f64))
                });
            }
        };
        let report = job(&progress);
        let assembled = report.as_ref().ok().map(|r| assemble(&template, r));
        let report = report.map_err(|e| e.to_string());
        gdl::idle_once(move || finished(template, out_dir, report, assembled));
    });
}

/// Assembled spreads as raw pixels (built off the main thread).
type RawAssembly = Vec<(u32, image::RgbaImage, Vec<ExportedFile>)>;

fn assemble(template: &AlbumTemplate, report: &ExportReport) -> Result<RawAssembly, String> {
    let mut by_spread: BTreeMap<u32, Vec<ExportedFile>> = BTreeMap::new();
    for f in &report.files {
        by_spread.entry(f.spread).or_default().push(f.clone());
    }
    let mut out = Vec::new();
    for (no, files) in by_spread {
        let tiles: Vec<AssemblyTile> = files
            .iter()
            .map(|f| AssemblyTile {
                slot_id: f.slot_id.clone(),
                path: f.path.clone(),
            })
            .collect();
        let img = tile_core::export::assemble_spread(template, &tiles, ASSEMBLY_PX_PER_MM)
            .map_err(|e| e.to_string())?;
        out.push((no, img, files));
    }
    Ok(out)
}

fn finished(
    template: AlbumTemplate,
    out_dir: String,
    report: Result<ExportReport, String>,
    assembled: Option<Result<RawAssembly, String>>,
) {
    RUNNING.with(|r| r.set(false));
    let report = match report {
        Ok(r) => r,
        Err(e) => {
            update(|s| {
                s.busy = false;
                s.status = None;
                s.error = Some(e);
            });
            return;
        }
    };
    let layout = match tile_core::layout::resolve(&template) {
        Ok(l) => l,
        Err(e) => {
            update(|s| {
                s.busy = false;
                s.error = Some(e.to_string());
            });
            return;
        }
    };
    let mut list = Vec::new();
    let mut error = None;
    match assembled {
        Some(Ok(raw)) => {
            for (no, img, files) in raw {
                list.push(Assembled {
                    spread_no: no,
                    image: Surface::from_rgba(img.width(), img.height(), img.as_raw()),
                    files,
                    layout: layout.clone(),
                });
            }
            if let Err(e) = save_maps(&list, &out_dir) {
                error = Some(format!("Cannot save the spread maps: {e}"));
            }
        }
        Some(Err(e)) => error = Some(e),
        None => {}
    }
    ASSEMBLED.with(|a| *a.borrow_mut() = Rc::new(list));
    update(|s| {
        s.busy = false;
        s.status = None;
        s.progress = None;
        s.report = Some(report);
        s.error = error;
    });
    if std::env::var_os("TB_SCRIPT").is_none() {
        show_result();
    }
}

/// Write `<out_dir>/assembly/<name>.png` per spread: the assembled spread
/// with the file name printed on each pocket.
fn save_maps(list: &[Assembled], out_dir: &str) -> std::io::Result<()> {
    let dir = std::path::Path::new(out_dir).join("assembly");
    std::fs::create_dir_all(&dir)?;
    for a in list {
        let (w, h) = (a.image.width(), a.image.height());
        let surface = unsafe { gdl::cairo::cairo_image_surface_create(0, w, h) };
        let cr = Cr(unsafe { gdl::cairo::cairo_create(surface) });
        cr.surface(&a.image, 0.0, 0.0, false);
        cr.paint();
        paint_labels(&cr, a, 1.0);
        unsafe { gdl::cairo::cairo_destroy(cr.0) };
        let s = Surface(surface);
        let name = if a.spread_no == 0 {
            "calibration".to_string()
        } else {
            format!("s{:02}", a.spread_no)
        };
        if !s.write_png(&dir.join(format!("{name}.png")).to_string_lossy()) {
            return Err(std::io::Error::other(format!("cannot write {name}.png")));
        }
    }
    Ok(())
}

/// Draw each file's name on its pocket; `scale` maps assembled-image
/// pixels to canvas pixels.
fn paint_labels(cr: &Cr, a: &Assembled, scale: f64) {
    let m = tile_core::export::ASSEMBLY_MARGIN_MM;
    let k = ASSEMBLY_PX_PER_MM * scale;
    let font_px = (3.5 * k).clamp(9.0, 28.0);
    let font = format!("Sans {font_px:.0}px");
    for f in &a.files {
        let Some(slot) = a.layout.slot(&f.slot_id) else {
            continue;
        };
        let w = &slot.window;
        let (x, y, ww) = ((w.x + m) * k, (w.y + m) * k, w.width * k);
        let name = crate::photos::file_name(&f.path);
        let (tw, th) = cr.text_size(&name, &font);
        if tw + 20.0 > ww {
            continue;
        }
        let pad = th * 0.35;
        cr.color(Rgba(0.0, 0.0, 0.0, 0.8));
        cr.rounded(x + 6.0, y + 6.0, tw + 2.0 * pad, th + pad, (th + pad) / 2.0);
        cr.fill();
        cr.color(Rgba::hex(0xffffff));
        cr.text(x + 6.0 + pad, y + 6.0 + pad / 2.0, &name, &font);
    }
}

fn open_folder() {
    let dir = STATE.with(|s| s.borrow().out_dir.clone());
    if dir.is_empty() {
        return;
    }
    let c = gdl::cs(&dir);
    unsafe {
        let f = gdl::gio::g_file_new_for_path(c.as_ptr());
        let uri = gdl::take_cstr(gdl::gio::g_file_get_uri(f));
        gdl::gobject::g_object_unref(f);
        let u = gdl::cs(&uri);
        let mut err = std::ptr::null_mut();
        if gdl::gio::g_app_info_launch_default_for_uri(u.as_ptr(), std::ptr::null_mut(), &mut err)
            == 0
        {
            app().toast(&format!("Cannot open the folder: {}", gdl::take_error(err)));
        }
    }
}

// --- Result viewer ------------------------------------------------------------------------

/// Assembled spreads, zoomable (scroll) and pannable (drag), labels toggleable.
pub fn show_result() {
    let list = ASSEMBLED.with(|a| a.borrow().clone());
    if list.is_empty() {
        return;
    }
    let (win, header, content) = tk::modal_window(app().window.get(), "Result", 1200, 800);
    let index = Rc::new(Cell::new(0usize));
    let labels = Rc::new(Cell::new(true));
    let zoom = Rc::new(Cell::new(1.0f64));
    let pan = Rc::new(Cell::new((0.0f64, 0.0f64)));

    let (l2, i2, z2, p2) = (list.clone(), index.clone(), zoom.clone(), pan.clone());
    let lb = labels.clone();
    let area = drawing(move |cr, w, h| {
        let a = &l2[i2.get()];
        let (iw, ih) = (a.image.width() as f64, a.image.height() as f64);
        let fit = ((w - 24.0) / iw).min((h - 24.0) / ih).max(0.01);
        let k = fit * z2.get();
        let (px, py) = p2.get();
        let (x, y) = ((w - iw * k) / 2.0 + px, (h - ih * k) / 2.0 + py);
        cr.save();
        cr.translate(x, y);
        cr.scale(k, k);
        cr.surface(&a.image, 0.0, 0.0, k < 0.5);
        cr.paint();
        cr.restore();
        if lb.get() {
            cr.save();
            cr.translate(x, y);
            paint_labels(cr, a, k);
            cr.restore();
        }
    })
    .expand();
    let titles: Vec<String> = list.iter().map(|a| a.title()).collect();
    let refs: Vec<&str> = titles.iter().map(|s| s.as_str()).collect();
    let (i3, z3, p3) = (index.clone(), zoom.clone(), pan.clone());
    let pick = tk::dropdown(&refs, 0, move |i| {
        i3.set(i);
        z3.set(1.0);
        p3.set((0.0, 0.0));
        area.redraw();
    });
    if list.len() > 1 {
        tk::header_start(header, pick);
    }
    let lb = labels.clone();
    let lab = tk::check("File names", true, move |v| {
        lb.set(v);
        area.redraw();
    });
    tk::header_end(header, lab);
    let (z4, p4) = (zoom.clone(), pan.clone());
    let reset = tk::icon_button("zoom-original-symbolic", "Fit", move || {
        z4.set(1.0);
        p4.set((0.0, 0.0));
        area.redraw();
    });
    tk::header_end(header, reset);

    let z5 = zoom.clone();
    let p5 = pan.clone();
    input::on_scroll(area, move |_dx, dy, _m| {
        let z = (z5.get() * (-dy * 0.15).exp()).clamp(0.5, 12.0);
        let r = z / z5.get();
        let (px, py) = p5.get();
        p5.set((px * r, py * r));
        z5.set(z);
        area.redraw();
        true
    });
    let p6 = pan.clone();
    let origin = Rc::new(Cell::new((0.0, 0.0)));
    let o1 = origin.clone();
    let p7 = pan.clone();
    input::on_drag(
        area,
        1,
        input::Drag {
            begin: Box::new(move |_, _, _, _| o1.set(p6.get())),
            update: Box::new(move |dx, dy| {
                let (ox, oy) = origin.get();
                p7.set((ox + dx, oy + dy));
                area.redraw();
            }),
            end: Box::new(|_, _| {}),
        },
    );
    let hint = tk::label("Scroll to zoom, drag to pan")
        .class("dim-label")
        .class("caption")
        .margins(6, 0, 8, 0);
    tk::add(content, area);
    tk::add(content, hint);
    tk::close_on_escape(win);
    tk::present(win);
}
