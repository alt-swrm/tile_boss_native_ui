//! Extra CSS on top of the Adwaita (or system GTK) theme.

pub const CSS: &str = r#"
.photo-tile { border-radius: 10px; padding: 3px; border: 2px solid transparent; }
.photo-tile.selected { border-color: @theme_selected_bg_color; }
.canvas-card { border-radius: 12px; }
.pill { border-radius: 999px; padding: 2px 10px; font-size: smaller; }
.badge-warn { background: alpha(@warning_color, 0.2); color: @warning_color; }
.badge-error { background: alpha(@error_color, 0.2); color: @error_color; }
.badge-ok { background: alpha(@success_color, 0.2); color: @success_color; }
.side-panel { padding: 12px; }
.spread-thumb { border-radius: 8px; padding: 2px; border: 2px solid transparent; }
.spread-thumb.selected { border-color: @theme_selected_bg_color; }
.numeric { font-feature-settings: "tnum"; }
"#;
