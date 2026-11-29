//! Symbol tables. Only what the app uses; add entries as needed.
//!
//! `gtk` holds functions with the same signature in GTK 3 and GTK 4 and is
//! loaded from whichever GTK was picked; `gtk3`/`gdk3` and `gtk4` hold the
//! ones that differ or exist in one version only.

use crate::dynlib;

dynlib! {
    pub mod glib = ["libglib-2.0.so.0"] {
        fn g_free(p: P);
        fn g_strdup(s: S) -> *mut std::ffi::c_char;
        fn g_idle_add_full(priority: i32, f: GSourceFunc, data: P, notify: GDestroyNotify) -> u32;
        fn g_timeout_add_full(priority: i32, interval_ms: u32, f: GSourceFunc, data: P, notify: GDestroyNotify) -> u32;
        fn g_source_remove(id: u32) -> B;
        fn g_error_free(e: *mut GError);
        fn g_bytes_new(data: *const std::ffi::c_void, size: usize) -> P;
        fn g_bytes_unref(b: P);
        fn g_variant_new_string(s: S) -> P;
        fn g_variant_get_string(v: P, len: *mut usize) -> S;
        fn g_variant_new_boolean(b: B) -> P;
        fn g_variant_get_boolean(v: P) -> B;
        fn g_variant_new_int32(i: i32) -> P;
        fn g_variant_get_int32(v: P) -> i32;
        fn g_slist_free(l: *mut GSList);
        fn g_get_user_config_dir() -> S;
        fn g_get_user_data_dir() -> S;
        fn g_get_home_dir() -> S;
        fn g_get_user_special_dir(directory: i32) -> S;
        fn g_markup_escape_text(text: S, len: isize) -> *mut std::ffi::c_char;
        fn g_set_prgname(name: S);
        fn g_set_application_name(name: S);
    }
}

dynlib! {
    pub mod gobject = ["libgobject-2.0.so.0"] {
        fn g_object_ref(o: P) -> P;
        fn g_object_unref(o: P);
        fn g_object_ref_sink(o: P) -> P;
        fn g_signal_connect_data(instance: P, signal: S, handler: GCallback, data: P, destroy: GClosureNotify, flags: u32) -> Gulong;
        fn g_signal_handler_block(instance: P, id: Gulong);
        fn g_signal_handler_unblock(instance: P, id: Gulong);
        fn g_signal_handler_disconnect(instance: P, id: Gulong);
        fn g_object_set_property(o: P, name: S, v: *const GValue);
        fn g_object_get_property(o: P, name: S, v: *mut GValue);
        fn g_object_class_find_property(class: P, name: S) -> P;
        fn g_object_set_data_full(o: P, key: S, data: P, destroy: GDestroyNotify);
        fn g_object_get_data(o: P, key: S) -> P;
        fn g_type_fundamental(t: GType) -> GType;
        fn g_type_from_name(name: S) -> GType;
        fn g_type_check_instance_is_a(instance: P, t: GType) -> B;
        fn g_value_init(v: *mut GValue, t: GType) -> *mut GValue;
        fn g_value_unset(v: *mut GValue);
        fn g_value_set_boolean(v: *mut GValue, b: B);
        fn g_value_get_boolean(v: *const GValue) -> B;
        fn g_value_set_int(v: *mut GValue, i: i32);
        fn g_value_get_int(v: *const GValue) -> i32;
        fn g_value_set_uint(v: *mut GValue, i: u32);
        fn g_value_get_uint(v: *const GValue) -> u32;
        fn g_value_set_float(v: *mut GValue, f: f32);
        fn g_value_set_double(v: *mut GValue, d: f64);
        fn g_value_get_double(v: *const GValue) -> f64;
        fn g_value_set_string(v: *mut GValue, s: S);
        fn g_value_get_string(v: *const GValue) -> S;
        fn g_value_set_object(v: *mut GValue, o: P);
        fn g_value_get_object(v: *const GValue) -> P;
        fn g_value_set_enum(v: *mut GValue, e: i32);
        fn g_value_get_enum(v: *const GValue) -> i32;
        fn g_value_set_flags(v: *mut GValue, f: u32);
    }
}

dynlib! {
    pub mod gio = ["libgio-2.0.so.0"] {
        fn g_application_run(app: P, argc: i32, argv: *mut *mut std::ffi::c_char) -> i32;
        fn g_application_quit(app: P);
        fn g_simple_action_new(name: S, param_type: S) -> P;
        fn g_simple_action_new_stateful(name: S, param_type: S, state: P) -> P;
        fn g_simple_action_set_enabled(a: P, enabled: B);
        fn g_simple_action_set_state(a: P, state: P);
        fn g_action_map_add_action(map: P, action: P);
        fn g_action_map_lookup_action(map: P, name: S) -> P;
        fn g_menu_new() -> P;
        fn g_menu_append(menu: P, label: S, detailed_action: S);
        fn g_menu_append_section(menu: P, label: S, section: P);
        fn g_menu_append_submenu(menu: P, label: S, submenu: P);
        fn g_file_new_for_path(path: S) -> P;
        fn g_file_get_path(file: P) -> *mut std::ffi::c_char;
        fn g_list_model_get_n_items(list: P) -> u32;
        fn g_list_model_get_item(list: P, position: u32) -> P;
        fn g_list_store_new(item_type: GType) -> P;
        fn g_list_store_append(store: P, item: P);
        fn g_app_info_launch_default_for_uri(uri: S, ctx: P, error: *mut *mut GError) -> B;
        fn g_file_get_uri(file: P) -> *mut std::ffi::c_char;
    }
}

dynlib! {
    pub mod cairo = ["libcairo.so.2"] {
        fn cairo_image_surface_create(format: i32, width: i32, height: i32) -> P;
        fn cairo_image_surface_get_data(s: P) -> *mut u8;
        fn cairo_image_surface_get_stride(s: P) -> i32;
        fn cairo_image_surface_get_width(s: P) -> i32;
        fn cairo_image_surface_get_height(s: P) -> i32;
        fn cairo_surface_flush(s: P);
        fn cairo_surface_mark_dirty(s: P);
        fn cairo_surface_destroy(s: P);
        fn cairo_surface_reference(s: P) -> P;
        fn cairo_surface_status(s: P) -> i32;
        fn cairo_surface_write_to_png(s: P, filename: S) -> i32;
        fn cairo_create(target: P) -> P;
        fn cairo_destroy(cr: P);
        fn cairo_save(cr: P);
        fn cairo_restore(cr: P);
        fn cairo_translate(cr: P, x: f64, y: f64);
        fn cairo_scale(cr: P, x: f64, y: f64);
        fn cairo_rotate(cr: P, angle: f64);
        fn cairo_set_source_rgba(cr: P, r: f64, g: f64, b: f64, a: f64);
        fn cairo_set_source_rgb(cr: P, r: f64, g: f64, b: f64);
        fn cairo_set_source_surface(cr: P, s: P, x: f64, y: f64);
        fn cairo_get_source(cr: P) -> P;
        fn cairo_pattern_set_filter(p: P, filter: i32);
        fn cairo_pattern_set_extend(p: P, extend: i32);
        fn cairo_rectangle(cr: P, x: f64, y: f64, w: f64, h: f64);
        fn cairo_arc(cr: P, xc: f64, yc: f64, r: f64, a1: f64, a2: f64);
        fn cairo_move_to(cr: P, x: f64, y: f64);
        fn cairo_line_to(cr: P, x: f64, y: f64);
        fn cairo_rel_line_to(cr: P, x: f64, y: f64);
        fn cairo_curve_to(cr: P, x1: f64, y1: f64, x2: f64, y2: f64, x3: f64, y3: f64);
        fn cairo_close_path(cr: P);
        fn cairo_new_path(cr: P);
        fn cairo_new_sub_path(cr: P);
        fn cairo_fill(cr: P);
        fn cairo_fill_preserve(cr: P);
        fn cairo_stroke(cr: P);
        fn cairo_stroke_preserve(cr: P);
        fn cairo_paint(cr: P);
        fn cairo_paint_with_alpha(cr: P, a: f64);
        fn cairo_clip(cr: P);
        fn cairo_clip_preserve(cr: P);
        fn cairo_reset_clip(cr: P);
        fn cairo_set_line_width(cr: P, w: f64);
        fn cairo_set_dash(cr: P, dashes: *const f64, n: i32, offset: f64);
        fn cairo_set_fill_rule(cr: P, rule: i32);
        fn cairo_set_operator(cr: P, op: i32);
        fn cairo_set_line_join(cr: P, join: i32);
        fn cairo_set_line_cap(cr: P, cap: i32);
        fn cairo_push_group(cr: P);
        fn cairo_pop_group_to_source(cr: P);
        fn cairo_identity_matrix(cr: P);
        fn cairo_user_to_device(cr: P, x: *mut f64, y: *mut f64);
        fn cairo_device_to_user_distance(cr: P, x: *mut f64, y: *mut f64);
    }
}

dynlib! {
    pub mod pango = ["libpango-1.0.so.0"] {
        fn pango_layout_set_text(l: P, text: S, len: i32);
        fn pango_layout_set_markup(l: P, markup: S, len: i32);
        fn pango_layout_get_pixel_size(l: P, w: *mut i32, h: *mut i32);
        fn pango_layout_set_font_description(l: P, desc: P);
        fn pango_layout_set_width(l: P, width: i32);
        fn pango_layout_set_ellipsize(l: P, mode: i32);
        fn pango_layout_set_alignment(l: P, a: i32);
        fn pango_font_description_from_string(s: S) -> P;
        fn pango_font_description_free(d: P);
    }
}

dynlib! {
    pub mod pangocairo = ["libpangocairo-1.0.so.0"] {
        fn pango_cairo_create_layout(cr: P) -> P;
        fn pango_cairo_show_layout(cr: P, layout: P);
        fn pango_cairo_update_layout(cr: P, layout: P);
    }
}

dynlib! {
    /// Same signature in GTK 3 and GTK 4.
    pub mod gtk = ["libgtk-4.so.1", "libgtk-3.so.0"] {
        fn gtk_get_major_version() -> u32;
        fn gtk_get_minor_version() -> u32;
        fn gtk_get_micro_version() -> u32;
        fn gtk_application_new(id: S, flags: u32) -> P;
        fn gtk_application_window_new(app: P) -> P;
        fn gtk_application_set_accels_for_action(app: P, action: S, accels: *const S);
        fn gtk_application_get_active_window(app: P) -> P;
        fn gtk_widget_show(w: P);
        fn gtk_widget_hide(w: P);
        fn gtk_widget_set_visible(w: P, v: B);
        fn gtk_widget_get_visible(w: P) -> B;
        fn gtk_widget_is_visible(w: P) -> B;
        fn gtk_widget_set_sensitive(w: P, v: B);
        fn gtk_widget_get_sensitive(w: P) -> B;
        fn gtk_widget_set_hexpand(w: P, v: B);
        fn gtk_widget_set_vexpand(w: P, v: B);
        fn gtk_widget_set_halign(w: P, a: i32);
        fn gtk_widget_set_valign(w: P, a: i32);
        fn gtk_widget_set_margin_start(w: P, m: i32);
        fn gtk_widget_set_margin_end(w: P, m: i32);
        fn gtk_widget_set_margin_top(w: P, m: i32);
        fn gtk_widget_set_margin_bottom(w: P, m: i32);
        fn gtk_widget_set_size_request(w: P, width: i32, height: i32);
        fn gtk_widget_set_tooltip_text(w: P, text: S);
        fn gtk_widget_queue_draw(w: P);
        fn gtk_widget_queue_resize(w: P);
        fn gtk_widget_grab_focus(w: P) -> B;
        fn gtk_widget_has_focus(w: P) -> B;
        fn gtk_widget_get_allocated_width(w: P) -> i32;
        fn gtk_widget_get_allocated_height(w: P) -> i32;
        fn gtk_widget_get_style_context(w: P) -> P;
        fn gtk_widget_set_name(w: P, name: S);
        fn gtk_widget_set_can_focus(w: P, v: B);
        fn gtk_widget_insert_action_group(w: P, name: S, group: P);
        fn gtk_widget_get_scale_factor(w: P) -> i32;
        fn gtk_widget_set_opacity(w: P, o: f64);
        fn gtk_widget_get_parent(w: P) -> P;
        fn gtk_widget_get_mapped(w: P) -> B;
        fn gtk_widget_get_realized(w: P) -> B;
        fn gtk_style_context_add_class(ctx: P, class: S);
        fn gtk_style_context_remove_class(ctx: P, class: S);
        fn gtk_box_new(orientation: i32, spacing: i32) -> P;
        fn gtk_box_set_homogeneous(b: P, v: B);
        fn gtk_box_set_spacing(b: P, s: i32);
        fn gtk_label_new(text: S) -> P;
        fn gtk_label_set_text(l: P, text: S);
        fn gtk_label_set_markup(l: P, markup: S);
        fn gtk_label_set_xalign(l: P, x: f32);
        fn gtk_label_set_yalign(l: P, y: f32);
        fn gtk_label_set_ellipsize(l: P, mode: i32);
        fn gtk_label_set_selectable(l: P, v: B);
        fn gtk_label_set_justify(l: P, j: i32);
        fn gtk_label_set_max_width_chars(l: P, n: i32);
        fn gtk_label_set_width_chars(l: P, n: i32);
        fn gtk_label_set_mnemonic_widget(l: P, w: P);
        fn gtk_button_new() -> P;
        fn gtk_button_new_with_label(label: S) -> P;
        fn gtk_button_set_label(b: P, label: S);
        fn gtk_toggle_button_new() -> P;
        fn gtk_toggle_button_new_with_label(label: S) -> P;
        fn gtk_toggle_button_set_active(b: P, v: B);
        fn gtk_toggle_button_get_active(b: P) -> B;
        fn gtk_check_button_new_with_label(label: S) -> P;
        fn gtk_switch_new() -> P;
        fn gtk_switch_set_active(s: P, v: B);
        fn gtk_switch_get_active(s: P) -> B;
        fn gtk_spin_button_new_with_range(min: f64, max: f64, step: f64) -> P;
        fn gtk_spin_button_set_value(s: P, v: f64);
        fn gtk_spin_button_get_value(s: P) -> f64;
        fn gtk_spin_button_set_digits(s: P, d: u32);
        fn gtk_spin_button_set_increments(s: P, step: f64, page: f64);
        fn gtk_spin_button_set_range(s: P, min: f64, max: f64);
        fn gtk_spin_button_set_numeric(s: P, v: B);
        fn gtk_spin_button_update(s: P);
        fn gtk_scale_new_with_range(orientation: i32, min: f64, max: f64, step: f64) -> P;
        fn gtk_scale_set_draw_value(s: P, v: B);
        fn gtk_scale_set_digits(s: P, d: i32);
        fn gtk_scale_add_mark(s: P, value: f64, pos: i32, markup: S);
        fn gtk_range_set_value(r: P, v: f64);
        fn gtk_range_get_value(r: P) -> f64;
        fn gtk_range_set_range(r: P, min: f64, max: f64);
        fn gtk_range_set_increments(r: P, step: f64, page: f64);
        fn gtk_entry_new() -> P;
        fn gtk_entry_set_placeholder_text(e: P, text: S);
        fn gtk_progress_bar_new() -> P;
        fn gtk_progress_bar_set_fraction(p: P, f: f64);
        fn gtk_progress_bar_set_text(p: P, text: S);
        fn gtk_progress_bar_set_show_text(p: P, v: B);
        fn gtk_progress_bar_pulse(p: P);
        fn gtk_scrolled_window_set_policy(s: P, h: i32, v: i32);
        fn gtk_scrolled_window_set_propagate_natural_height(s: P, v: B);
        fn gtk_scrolled_window_set_propagate_natural_width(s: P, v: B);
        fn gtk_scrolled_window_get_vadjustment(s: P) -> P;
        fn gtk_scrolled_window_get_hadjustment(s: P) -> P;
        fn gtk_scrolled_window_set_min_content_height(s: P, h: i32);
        fn gtk_scrolled_window_set_min_content_width(s: P, w: i32);
        fn gtk_adjustment_set_value(a: P, v: f64);
        fn gtk_adjustment_get_value(a: P) -> f64;
        fn gtk_adjustment_get_upper(a: P) -> f64;
        fn gtk_adjustment_get_lower(a: P) -> f64;
        fn gtk_adjustment_get_page_size(a: P) -> f64;
        fn gtk_paned_new(orientation: i32) -> P;
        fn gtk_paned_set_position(p: P, pos: i32);
        fn gtk_paned_get_position(p: P) -> i32;
        fn gtk_stack_new() -> P;
        fn gtk_stack_add_titled(stack: P, child: P, name: S, title: S);
        fn gtk_stack_set_visible_child_name(stack: P, name: S);
        fn gtk_stack_get_visible_child_name(stack: P) -> S;
        fn gtk_stack_set_transition_type(stack: P, t: i32);
        fn gtk_stack_switcher_new() -> P;
        fn gtk_stack_switcher_set_stack(sw: P, stack: P);
        fn gtk_header_bar_new() -> P;
        fn gtk_header_bar_pack_start(h: P, child: P);
        fn gtk_header_bar_pack_end(h: P, child: P);
        fn gtk_window_set_title(w: P, title: S);
        fn gtk_window_set_default_size(w: P, width: i32, height: i32);
        fn gtk_window_set_titlebar(w: P, titlebar: P);
        fn gtk_window_present(w: P);
        fn gtk_window_set_transient_for(w: P, parent: P);
        fn gtk_window_set_modal(w: P, v: B);
        fn gtk_window_close(w: P);
        fn gtk_window_set_icon_name(w: P, name: S);
        fn gtk_window_set_resizable(w: P, v: B);
        fn gtk_window_set_destroy_with_parent(w: P, v: B);
        fn gtk_window_get_default_size(w: P, width: *mut i32, height: *mut i32);
        fn gtk_window_maximize(w: P);
        fn gtk_window_is_maximized(w: P) -> B;
        fn gtk_list_box_new() -> P;
        fn gtk_list_box_set_selection_mode(b: P, mode: i32);
        fn gtk_list_box_insert(b: P, child: P, pos: i32);
        fn gtk_list_box_select_row(b: P, row: P);
        fn gtk_list_box_unselect_all(b: P);
        fn gtk_list_box_set_placeholder(b: P, w: P);
        fn gtk_list_box_get_row_at_index(b: P, i: i32) -> P;
        fn gtk_list_box_row_new() -> P;
        fn gtk_list_box_row_get_index(r: P) -> i32;
        fn gtk_list_box_row_set_activatable(r: P, v: B);
        fn gtk_list_box_row_set_selectable(r: P, v: B);
        fn gtk_flow_box_new() -> P;
        fn gtk_flow_box_insert(b: P, w: P, pos: i32);
        fn gtk_flow_box_set_selection_mode(b: P, mode: i32);
        fn gtk_flow_box_set_max_children_per_line(b: P, n: u32);
        fn gtk_flow_box_set_min_children_per_line(b: P, n: u32);
        fn gtk_flow_box_set_homogeneous(b: P, v: B);
        fn gtk_flow_box_set_column_spacing(b: P, s: u32);
        fn gtk_flow_box_set_row_spacing(b: P, s: u32);
        fn gtk_flow_box_set_activate_on_single_click(b: P, v: B);
        fn gtk_flow_box_get_child_at_index(b: P, i: i32) -> P;
        fn gtk_flow_box_child_get_index(c: P) -> i32;
        fn gtk_flow_box_select_child(b: P, c: P);
        fn gtk_flow_box_unselect_all(b: P);
        fn gtk_drawing_area_new() -> P;
        fn gtk_overlay_new() -> P;
        fn gtk_overlay_add_overlay(o: P, w: P);
        fn gtk_revealer_new() -> P;
        fn gtk_revealer_set_reveal_child(r: P, v: B);
        fn gtk_revealer_set_transition_type(r: P, t: i32);
        fn gtk_frame_new(label: S) -> P;
        fn gtk_separator_new(orientation: i32) -> P;
        fn gtk_menu_button_new() -> P;
        fn gtk_menu_button_set_menu_model(b: P, model: P);
        fn gtk_menu_button_set_popover(b: P, popover: P);
        fn gtk_menu_button_get_popover(b: P) -> P;
        fn gtk_popover_popup(p: P);
        fn gtk_popover_popdown(p: P);
        fn gtk_image_set_pixel_size(i: P, size: i32);
        fn gtk_css_provider_new() -> P;
        fn gtk_settings_get_default() -> P;
        fn gtk_spinner_new() -> P;
        fn gtk_spinner_start(s: P);
        fn gtk_spinner_stop(s: P);
        fn gtk_event_controller_set_propagation_phase(c: P, phase: i32);
        fn gtk_gesture_single_set_button(g: P, button: u32);
        fn gtk_gesture_single_get_current_button(g: P) -> u32;
        fn gtk_gesture_drag_get_start_point(g: P, x: *mut f64, y: *mut f64) -> B;
        fn gtk_gesture_drag_get_offset(g: P, x: *mut f64, y: *mut f64) -> B;
        fn gtk_gesture_set_state(g: P, state: i32) -> B;
        fn gtk_gesture_get_bounding_box_center(g: P, x: *mut f64, y: *mut f64) -> B;
        fn gtk_gesture_zoom_get_scale_delta(g: P) -> f64;
        fn gtk_gesture_rotate_get_angle_delta(g: P) -> f64;
        fn gtk_file_chooser_native_new(title: S, parent: P, action: i32, accept: S, cancel: S) -> P;
        fn gtk_native_dialog_show(d: P);
        fn gtk_native_dialog_destroy(d: P);
        fn gtk_native_dialog_set_modal(d: P, v: B);
        fn gtk_file_chooser_set_select_multiple(c: P, v: B);
        fn gtk_file_chooser_add_filter(c: P, filter: P);
        fn gtk_file_chooser_set_current_name(c: P, name: S);
        fn gtk_file_chooser_get_file(c: P) -> P;
        fn gtk_file_filter_new() -> P;
        fn gtk_file_filter_get_type() -> GType;
        fn gtk_file_filter_add_pattern(f: P, pattern: S);
        fn gtk_file_filter_add_mime_type(f: P, mime: S);
        fn gtk_file_filter_set_name(f: P, name: S);
        fn gtk_text_view_new() -> P;
        fn gtk_text_view_get_buffer(v: P) -> P;
        fn gtk_text_view_set_editable(v: P, e: B);
        fn gtk_text_view_set_monospace(v: P, m: B);
        fn gtk_text_view_set_wrap_mode(v: P, m: i32);
        fn gtk_text_buffer_set_text(b: P, text: S, len: i32);
    }
    optional {
        fn gtk_scrolled_window_set_overlay_scrolling(s: P, v: B);
    }
}

dynlib! {
    /// GTK 3 only (or with a GTK 3 signature).
    pub mod gtk3 = ["libgtk-3.so.0"] {
        fn gtk_container_add(c: P, w: P);
        fn gtk_container_remove(c: P, w: P);
        fn gtk_container_get_children(c: P) -> *mut GSList;
        fn gtk_container_set_border_width(c: P, w: u32);
        fn gtk_widget_destroy(w: P);
        fn gtk_widget_show_all(w: P);
        fn gtk_widget_get_toplevel(w: P) -> P;
        fn gtk_widget_add_events(w: P, events: i32);
        fn gtk_widget_translate_coordinates(src: P, dest: P, x: i32, y: i32, dx: *mut i32, dy: *mut i32) -> B;
        fn gtk_widget_set_no_show_all(w: P, v: B);
        fn gtk_box_pack_start(b: P, child: P, expand: B, fill: B, padding: u32);
        fn gtk_box_pack_end(b: P, child: P, expand: B, fill: B, padding: u32);
        fn gtk_box_reorder_child(b: P, child: P, pos: i32);
        fn gtk_label_set_line_wrap(l: P, v: B);
        fn gtk_button_new_from_icon_name(name: S, size: i32) -> P;
        fn gtk_button_set_relief(b: P, relief: i32);
        fn gtk_button_set_image(b: P, image: P);
        fn gtk_button_set_always_show_image(b: P, v: B);
        fn gtk_image_new_from_icon_name(name: S, size: i32) -> P;
        fn gtk_entry_get_text(e: P) -> S;
        fn gtk_entry_set_text(e: P, text: S);
        fn gtk_scrolled_window_new(h: P, v: P) -> P;
        fn gtk_paned_pack1(p: P, child: P, resize: B, shrink: B);
        fn gtk_paned_pack2(p: P, child: P, resize: B, shrink: B);
        fn gtk_header_bar_set_custom_title(h: P, w: P);
        fn gtk_header_bar_set_show_close_button(h: P, v: B);
        fn gtk_header_bar_set_title(h: P, title: S);
        fn gtk_header_bar_set_subtitle(h: P, title: S);
        fn gtk_window_new(kind: i32) -> P;
        fn gtk_combo_box_text_new() -> P;
        fn gtk_combo_box_text_append_text(c: P, text: S);
        fn gtk_combo_box_text_remove_all(c: P);
        fn gtk_combo_box_set_active(c: P, i: i32);
        fn gtk_combo_box_get_active(c: P) -> i32;
        fn gtk_popover_new(relative_to: P) -> P;
        fn gtk_css_provider_load_from_data(p: P, data: S, len: isize, error: *mut *mut GError) -> B;
        fn gtk_style_context_add_provider_for_screen(screen: P, provider: P, priority: u32);
        fn gtk_gesture_drag_new(w: P) -> P;
        fn gtk_gesture_multi_press_new(w: P) -> P;
        fn gtk_gesture_zoom_new(w: P) -> P;
        fn gtk_gesture_rotate_new(w: P) -> P;
        fn gtk_event_controller_scroll_new(w: P, flags: u32) -> P;
        fn gtk_event_controller_motion_new(w: P) -> P;
        fn gtk_event_controller_key_new(w: P) -> P;
        fn gtk_get_current_event_state(state: *mut u32) -> B;
        fn gtk_icon_theme_get_default() -> P;
        fn gtk_icon_theme_append_search_path(theme: P, path: S);
        fn gtk_file_chooser_get_files(c: P) -> *mut GSList;
        fn gtk_file_chooser_set_current_folder(c: P, folder: S) -> B;
        fn gtk_window_set_type_hint(w: P, hint: i32);
        fn gtk_render_background(ctx: P, cr: P, x: f64, y: f64, w: f64, h: f64);
        fn gtk_widget_draw(w: P, cr: P);
        fn gtk_style_context_get_color(ctx: P, state: i32, color: *mut Rgba3);
        fn gtk_style_context_lookup_color(ctx: P, name: S, color: *mut Rgba3) -> B;
        fn gtk_widget_get_state_flags(w: P) -> i32;
    }
}

dynlib! {
    pub mod gdk3 = ["libgdk-3.so.0"] {
        fn gdk_screen_get_default() -> P;
        fn gdk_window_get_width(w: P) -> i32;
    }
}

dynlib! {
    /// GTK 4 only (or with a GTK 4 signature).
    pub mod gtk4 = ["libgtk-4.so.1"] {
        fn gtk_window_new() -> P;
        fn gtk_window_set_child(w: P, child: P);
        fn gtk_window_destroy(w: P);
        fn gtk_widget_add_css_class(w: P, class: S);
        fn gtk_widget_remove_css_class(w: P, class: S);
        fn gtk_widget_add_controller(w: P, c: P);
        fn gtk_widget_get_root(w: P) -> P;
        fn gtk_widget_translate_coordinates(src: P, dest: P, x: f64, y: f64, dx: *mut f64, dy: *mut f64) -> B;
        fn gtk_widget_get_first_child(w: P) -> P;
        fn gtk_widget_get_next_sibling(w: P) -> P;
        fn gtk_widget_get_width(w: P) -> i32;
        fn gtk_widget_get_height(w: P) -> i32;
        fn gtk_widget_unparent(w: P);
        fn gtk_widget_set_focusable(w: P, v: B);
        fn gtk_box_append(b: P, child: P);
        fn gtk_box_prepend(b: P, child: P);
        fn gtk_box_remove(b: P, child: P);
        fn gtk_label_set_wrap(l: P, v: B);
        fn gtk_button_new_from_icon_name(name: S) -> P;
        fn gtk_button_set_icon_name(b: P, name: S);
        fn gtk_button_set_has_frame(b: P, v: B);
        fn gtk_button_set_child(b: P, child: P);
        fn gtk_check_button_set_active(b: P, v: B);
        fn gtk_check_button_get_active(b: P) -> B;
        fn gtk_image_new_from_icon_name(name: S) -> P;
        fn gtk_editable_get_text(e: P) -> S;
        fn gtk_editable_set_text(e: P, text: S);
        fn gtk_scrolled_window_new() -> P;
        fn gtk_scrolled_window_set_child(s: P, child: P);
        fn gtk_paned_set_start_child(p: P, child: P);
        fn gtk_paned_set_end_child(p: P, child: P);
        fn gtk_paned_set_resize_start_child(p: P, v: B);
        fn gtk_paned_set_resize_end_child(p: P, v: B);
        fn gtk_paned_set_shrink_start_child(p: P, v: B);
        fn gtk_paned_set_shrink_end_child(p: P, v: B);
        fn gtk_header_bar_set_title_widget(h: P, w: P);
        fn gtk_header_bar_set_show_title_buttons(h: P, v: B);
        fn gtk_list_box_row_set_child(r: P, child: P);
        fn gtk_list_box_remove(b: P, child: P);
        fn gtk_flow_box_remove(b: P, child: P);
        fn gtk_flow_box_child_get_child(c: P) -> P;
        fn gtk_drawing_area_set_draw_func(a: P, f: DrawFunc, data: P, destroy: GDestroyNotify);
        fn gtk_drawing_area_set_content_width(a: P, w: i32);
        fn gtk_drawing_area_set_content_height(a: P, h: i32);
        fn gtk_overlay_set_child(o: P, child: P);
        fn gtk_revealer_set_child(r: P, child: P);
        fn gtk_frame_set_child(f: P, child: P);
        fn gtk_menu_button_set_icon_name(b: P, name: S);
        fn gtk_menu_button_set_label(b: P, label: S);
        fn gtk_popover_new() -> P;
        fn gtk_popover_set_child(p: P, child: P);
        fn gtk_string_list_new(strings: *const S) -> P;
        fn gtk_drop_down_new(model: P, expression: P) -> P;
        fn gtk_drop_down_set_selected(d: P, i: u32);
        fn gtk_drop_down_get_selected(d: P) -> u32;
        fn gtk_style_context_add_provider_for_display(display: P, provider: P, priority: u32);
        fn gdk_display_get_default() -> P;
        fn gtk_icon_theme_get_for_display(display: P) -> P;
        fn gtk_icon_theme_add_search_path(theme: P, path: S);
        fn gtk_gesture_drag_new() -> P;
        fn gtk_gesture_click_new() -> P;
        fn gtk_gesture_zoom_new() -> P;
        fn gtk_gesture_rotate_new() -> P;
        fn gtk_event_controller_scroll_new(flags: u32) -> P;
        fn gtk_event_controller_motion_new() -> P;
        fn gtk_event_controller_key_new() -> P;
        fn gtk_event_controller_get_current_event_state(c: P) -> u32;
        fn gtk_file_chooser_get_files(c: P) -> P;
        fn gtk_file_chooser_set_current_folder(c: P, folder: P, error: *mut *mut GError) -> B;
        fn gtk_snapshot_new() -> P;
        fn gtk_snapshot_free_to_paintable(s: P, size: P) -> P;
        fn gtk_widget_paintable_new(w: P) -> P;
        fn gdk_paintable_snapshot(p: P, snapshot: P, w: f64, h: f64);
        fn gtk_snapshot_free_to_node(s: P) -> P;
        fn gtk_native_get_renderer(n: P) -> P;
        fn gsk_renderer_render_texture(r: P, node: P, viewport: P) -> P;
        fn gdk_texture_save_to_png(t: P, filename: S) -> B;
        fn gsk_render_node_unref(n: P);
        fn gtk_window_set_hide_on_close(w: P, v: B);
    }
    optional {
        // 4.10+
        fn gtk_file_dialog_new() -> P;
        fn gtk_file_dialog_set_title(d: P, title: S);
        fn gtk_file_dialog_set_initial_folder(d: P, folder: P);
        fn gtk_file_dialog_set_initial_name(d: P, name: S);
        fn gtk_file_dialog_set_filters(d: P, filters: P);
        fn gtk_file_dialog_set_default_filter(d: P, filter: P);
        fn gtk_file_dialog_set_accept_label(d: P, label: S);
        fn gtk_file_dialog_open(d: P, parent: P, cancellable: P, cb: GAsyncReadyCallback, data: P);
        fn gtk_file_dialog_open_finish(d: P, res: P, error: *mut *mut GError) -> P;
        fn gtk_file_dialog_open_multiple(d: P, parent: P, cancellable: P, cb: GAsyncReadyCallback, data: P);
        fn gtk_file_dialog_open_multiple_finish(d: P, res: P, error: *mut *mut GError) -> P;
        fn gtk_file_dialog_save(d: P, parent: P, cancellable: P, cb: GAsyncReadyCallback, data: P);
        fn gtk_file_dialog_save_finish(d: P, res: P, error: *mut *mut GError) -> P;
        fn gtk_file_dialog_select_folder(d: P, parent: P, cancellable: P, cb: GAsyncReadyCallback, data: P);
        fn gtk_file_dialog_select_folder_finish(d: P, res: P, error: *mut *mut GError) -> P;
        fn gtk_widget_set_cursor_from_name(w: P, name: S);
        fn gtk_css_provider_load_from_data(p: P, data: S, len: isize);
        // 4.12+
        fn gtk_css_provider_load_from_string(p: P, s: S);
    }
}

dynlib! {
    pub mod adw = ["libadwaita-1.so.0"] {
        fn adw_get_major_version() -> u32;
        fn adw_get_minor_version() -> u32;
        fn adw_get_micro_version() -> u32;
        fn adw_application_new(id: S, flags: u32) -> P;
        fn adw_application_window_new(app: P) -> P;
        fn adw_application_window_set_content(w: P, content: P);
        fn adw_window_new() -> P;
        fn adw_window_set_content(w: P, content: P);
        fn adw_header_bar_new() -> P;
        fn adw_header_bar_pack_start(h: P, child: P);
        fn adw_header_bar_pack_end(h: P, child: P);
        fn adw_header_bar_set_title_widget(h: P, w: P);
        fn adw_header_bar_set_show_end_title_buttons(h: P, v: B);
        fn adw_header_bar_set_show_start_title_buttons(h: P, v: B);
        fn adw_window_title_new(title: S, subtitle: S) -> P;
        fn adw_window_title_set_subtitle(w: P, s: S);
        fn adw_view_stack_new() -> P;
        fn adw_view_stack_add_titled(stack: P, child: P, name: S, title: S) -> P;
        fn adw_view_stack_page_set_icon_name(page: P, name: S);
        fn adw_view_stack_set_visible_child_name(stack: P, name: S);
        fn adw_view_stack_get_visible_child_name(stack: P) -> S;
        fn adw_view_switcher_new() -> P;
        fn adw_view_switcher_set_stack(sw: P, stack: P);
        fn adw_view_switcher_set_policy(sw: P, policy: i32);
        fn adw_view_switcher_bar_new() -> P;
        fn adw_view_switcher_bar_set_stack(b: P, stack: P);
        fn adw_view_switcher_bar_set_reveal(b: P, v: B);
        fn adw_toast_overlay_new() -> P;
        fn adw_toast_overlay_set_child(o: P, child: P);
        fn adw_toast_overlay_add_toast(o: P, toast: P);
        fn adw_toast_new(title: S) -> P;
        fn adw_toast_set_timeout(t: P, seconds: u32);
        fn adw_toast_set_button_label(t: P, label: S);
        fn adw_toast_set_action_name(t: P, name: S);
        fn adw_preferences_group_new() -> P;
        fn adw_preferences_group_set_title(g: P, title: S);
        fn adw_preferences_group_set_description(g: P, d: S);
        fn adw_preferences_group_add(g: P, child: P);
        fn adw_preferences_page_new() -> P;
        fn adw_preferences_page_add(p: P, group: P);
        fn adw_preferences_page_set_title(p: P, t: S);
        fn adw_preferences_page_set_icon_name(p: P, n: S);
        fn adw_preferences_window_new() -> P;
        fn adw_preferences_window_add(w: P, page: P);
        fn adw_preferences_row_set_title(r: P, title: S);
        fn adw_preferences_row_set_use_underline(r: P, v: B);
        fn adw_action_row_new() -> P;
        fn adw_action_row_set_subtitle(r: P, s: S);
        fn adw_action_row_add_suffix(r: P, w: P);
        fn adw_action_row_add_prefix(r: P, w: P);
        fn adw_action_row_set_activatable_widget(r: P, w: P);
        fn adw_action_row_set_icon_name(r: P, n: S);
        fn adw_combo_row_new() -> P;
        fn adw_combo_row_set_model(r: P, model: P);
        fn adw_combo_row_set_selected(r: P, i: u32);
        fn adw_combo_row_get_selected(r: P) -> u32;
        fn adw_expander_row_new() -> P;
        fn adw_expander_row_add_row(r: P, child: P);
        fn adw_expander_row_set_subtitle(r: P, s: S);
        fn adw_expander_row_set_expanded(r: P, v: B);
        fn adw_expander_row_add_action(r: P, w: P);
        fn adw_style_manager_get_default() -> P;
        fn adw_style_manager_set_color_scheme(m: P, scheme: i32);
        fn adw_style_manager_get_dark(m: P) -> B;
        fn adw_status_page_new() -> P;
        fn adw_status_page_set_icon_name(p: P, name: S);
        fn adw_status_page_set_title(p: P, t: S);
        fn adw_status_page_set_description(p: P, d: S);
        fn adw_status_page_set_child(p: P, child: P);
        fn adw_clamp_new() -> P;
        fn adw_clamp_set_child(c: P, child: P);
        fn adw_clamp_set_maximum_size(c: P, s: i32);
        fn adw_button_content_new() -> P;
        fn adw_button_content_set_icon_name(c: P, n: S);
        fn adw_button_content_set_label(c: P, l: S);
        fn adw_button_content_set_use_underline(c: P, v: B);
        fn adw_bin_new() -> P;
        fn adw_bin_set_child(b: P, child: P);
    }
    optional {
        // 1.1
        fn adw_preferences_group_remove(g: P, child: P);
        // 1.2
        fn adw_message_dialog_new(parent: P, heading: S, body: S) -> P;
        fn adw_message_dialog_add_response(d: P, id: S, label: S);
        fn adw_message_dialog_set_response_appearance(d: P, id: S, appearance: i32);
        fn adw_message_dialog_set_default_response(d: P, id: S);
        fn adw_message_dialog_set_close_response(d: P, id: S);
        fn adw_message_dialog_set_extra_child(d: P, child: P);
        fn adw_entry_row_new() -> P;
        fn adw_about_window_new() -> P;
        fn adw_about_window_set_application_name(w: P, s: S);
        fn adw_about_window_set_application_icon(w: P, s: S);
        fn adw_about_window_set_version(w: P, s: S);
        fn adw_about_window_set_comments(w: P, s: S);
        fn adw_about_window_set_developer_name(w: P, s: S);
        fn adw_about_window_set_debug_info(w: P, s: S);
        fn adw_about_window_set_license_type(w: P, t: i32);
        // 1.4
        fn adw_toolbar_view_new() -> P;
        fn adw_toolbar_view_add_top_bar(t: P, w: P);
        fn adw_toolbar_view_add_bottom_bar(t: P, w: P);
        fn adw_toolbar_view_set_content(t: P, w: P);
        fn adw_toolbar_view_set_top_bar_style(t: P, s: i32);
        fn adw_spin_row_new_with_range(min: f64, max: f64, step: f64) -> P;
        fn adw_spin_row_set_value(r: P, v: f64);
        fn adw_spin_row_get_value(r: P) -> f64;
        fn adw_spin_row_set_digits(r: P, d: u32);
        fn adw_switch_row_new() -> P;
        fn adw_switch_row_set_active(r: P, v: B);
        fn adw_switch_row_get_active(r: P) -> B;
        fn adw_overlay_split_view_new() -> P;
        fn adw_overlay_split_view_set_content(v: P, w: P);
        fn adw_overlay_split_view_set_sidebar(v: P, w: P);
        fn adw_overlay_split_view_set_sidebar_position(v: P, pos: i32);
        fn adw_overlay_split_view_set_show_sidebar(v: P, s: B);
        fn adw_overlay_split_view_set_collapsed(v: P, s: B);
        fn adw_overlay_split_view_set_max_sidebar_width(v: P, w: f64);
        fn adw_overlay_split_view_set_min_sidebar_width(v: P, w: f64);
        fn adw_overlay_split_view_set_sidebar_width_fraction(v: P, f: f64);
        fn adw_breakpoint_condition_parse(s: S) -> P;
        fn adw_breakpoint_new(condition: P) -> P;
        fn adw_application_window_add_breakpoint(w: P, bp: P);
        // 1.5
        fn adw_alert_dialog_new(heading: S, body: S) -> P;
        fn adw_alert_dialog_add_response(d: P, id: S, label: S);
        fn adw_alert_dialog_set_response_appearance(d: P, id: S, appearance: i32);
        fn adw_alert_dialog_set_default_response(d: P, id: S);
        fn adw_alert_dialog_set_close_response(d: P, id: S);
        fn adw_alert_dialog_set_extra_child(d: P, child: P);
        fn adw_dialog_present(d: P, parent: P);
        fn adw_dialog_close(d: P) -> B;
        fn adw_dialog_new() -> P;
        fn adw_dialog_set_child(d: P, child: P);
        fn adw_dialog_set_title(d: P, t: S);
        fn adw_dialog_set_content_width(d: P, w: i32);
        fn adw_dialog_set_content_height(d: P, h: i32);
        fn adw_dialog_force_close(d: P);
        fn adw_preferences_dialog_new() -> P;
        fn adw_preferences_dialog_add(d: P, page: P);
        fn adw_about_dialog_new() -> P;
        fn adw_about_dialog_set_application_name(w: P, s: S);
        fn adw_about_dialog_set_application_icon(w: P, s: S);
        fn adw_about_dialog_set_version(w: P, s: S);
        fn adw_about_dialog_set_comments(w: P, s: S);
        fn adw_about_dialog_set_developer_name(w: P, s: S);
        fn adw_about_dialog_set_debug_info(w: P, s: S);
        fn adw_about_dialog_set_license_type(w: P, t: i32);
        // 1.6
        fn adw_spinner_new() -> P;
        fn adw_button_row_new() -> P;
        fn adw_button_row_set_start_icon_name(r: P, n: S);
        // 1.7
        fn adw_toggle_group_new() -> P;
        fn adw_toggle_group_add(g: P, t: P);
        fn adw_toggle_group_set_active(g: P, i: u32);
        fn adw_toggle_group_get_active(g: P) -> u32;
        fn adw_toggle_new() -> P;
        fn adw_toggle_set_label(t: P, l: S);
        fn adw_toggle_set_icon_name(t: P, l: S);
        fn adw_toggle_set_tooltip(t: P, l: S);
        fn adw_toggle_group_remove_all(g: P);
    }
}
