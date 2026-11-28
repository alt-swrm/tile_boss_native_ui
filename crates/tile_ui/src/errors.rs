//! Error messages with copyable details.

use crate::app::app;
use crate::tk;

/// Show an error: a short title, the message, and the full text to copy.
pub fn show(title: &str, detail: &str) {
    let first = detail.lines().next().unwrap_or("").to_string();
    let extra = (detail.len() > first.len() || detail.len() > 120).then(|| {
        let v = tk::text_view(detail);
        tk::scrolled(v).size(-1, 140)
    });
    tk::alert(
        app().window.get(),
        title,
        &first,
        &[("close", "Close", tk::Appearance::Default)],
        extra,
        |_| {},
    );
}
