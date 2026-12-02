//! A Pango markup subset as styled runs, for toolkits without Pango
//! (Win32 labels): `b`, `i`, `small`, `big`, `tt`, and `span` with
//! `foreground="#rrggbb"`, `weight="bold"` and `size` (small, large,
//! x-small, x-large, smaller, larger). Italics are kept as plain text.

/// A piece of text in one style.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub mono: bool,
    /// Size relative to the label's.
    pub scale: f64,
    /// (r, g, b)
    pub color: Option<(u8, u8, u8)>,
}

#[derive(Clone, Copy)]
struct Style {
    bold: bool,
    mono: bool,
    scale: f64,
    color: Option<(u8, u8, u8)>,
}

/// The runs of `m`; neighbouring runs of the same style are merged and
/// empty ones dropped. Unknown tags keep the current style.
pub fn parse(m: &str) -> Vec<Run> {
    let mut stack = vec![Style {
        bold: false,
        mono: false,
        scale: 1.0,
        color: None,
    }];
    let mut out: Vec<Run> = Vec::new();
    let mut text = String::new();
    let flush = |text: &mut String, st: Style, out: &mut Vec<Run>| {
        if text.is_empty() {
            return;
        }
        let t = decode(text);
        text.clear();
        if let Some(last) = out.last_mut()
            && last.bold == st.bold
            && last.mono == st.mono
            && last.scale == st.scale
            && last.color == st.color
        {
            last.text.push_str(&t);
            return;
        }
        out.push(Run {
            text: t,
            bold: st.bold,
            mono: st.mono,
            scale: st.scale,
            color: st.color,
        });
    };
    let mut rest = m;
    while let Some(i) = rest.find('<') {
        text.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('>') else {
            text.push_str(&rest[i..]);
            rest = "";
            break;
        };
        let tag = &rest[i + 1..i + j];
        rest = &rest[i + j + 1..];
        let top = *stack.last().unwrap_or(&stack[0]);
        flush(&mut text, top, &mut out);
        if tag.starts_with('/') {
            if stack.len() > 1 {
                stack.pop();
            }
            continue;
        }
        let name = tag.split_whitespace().next().unwrap_or("");
        let mut st = top;
        match name {
            "b" => st.bold = true,
            "tt" => st.mono = true,
            "small" => st.scale *= 0.83,
            "big" => st.scale *= 1.2,
            "span" => span(tag, &mut st),
            _ => {}
        }
        if !tag.ends_with('/') {
            stack.push(st);
        }
    }
    text.push_str(rest);
    let top = *stack.last().unwrap_or(&stack[0]);
    flush(&mut text, top, &mut out);
    out
}

/// The attributes of a `span` tag.
fn span(tag: &str, st: &mut Style) {
    let mut rest = tag;
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].split_whitespace().last().unwrap_or("");
        let after = rest[eq + 1..].trim_start();
        let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else {
            break;
        };
        let Some(end) = after[1..].find(q) else {
            break;
        };
        let value = &after[1..1 + end];
        rest = &after[end + 2..];
        match key {
            "foreground" | "color" | "fgcolor" => st.color = hex(value),
            "weight" | "font_weight" => {
                st.bold = matches!(
                    value,
                    "bold" | "heavy" | "ultrabold" | "semibold" | "600" | "700" | "800" | "900"
                )
            }
            "size" | "font_size" => {
                st.scale *= match value {
                    "xx-small" => 0.6,
                    "x-small" => 0.7,
                    "small" | "smaller" => 0.83,
                    "large" | "larger" => 1.2,
                    "x-large" => 1.44,
                    "xx-large" => 1.73,
                    _ => 1.0,
                }
            }
            "font_family" | "face" if value.eq_ignore_ascii_case("monospace") => st.mono = true,
            _ => {}
        }
    }
}

/// "#rrggbb" or "#rgb".
fn hex(v: &str) -> Option<(u8, u8, u8)> {
    let h = v.strip_prefix('#')?;
    let n = |s: &str| u8::from_str_radix(s, 16).ok();
    match h.len() {
        6 => Some((n(&h[0..2])?, n(&h[2..4])?, n(&h[4..6])?)),
        3 => {
            let d = |i: usize| n(&h[i..i + 1]).map(|x| x * 17);
            Some((d(0)?, d(1)?, d(2)?))
        }
        _ => None,
    }
}

fn decode(t: &str) -> String {
    t.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// The text without markup.
pub fn plain(m: &str) -> String {
    parse(m).into_iter().map(|r| r.text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_one_run() {
        let r = parse("Across the whole spread: 300 DPI");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].text, "Across the whole spread: 300 DPI");
        assert_eq!(r[0].color, None);
    }

    #[test]
    fn coloured_span_and_entities() {
        let r = parse("<span foreground=\"#e01b24\">⚠ Low &amp; small</span>");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].text, "⚠ Low & small");
        assert_eq!(r[0].color, Some((0xe0, 0x1b, 0x24)));
    }

    #[test]
    fn mixed_runs_merge_and_nest() {
        let r = parse("a <b>bold <small>sm</small></b><b>!</b> z");
        let texts: Vec<&str> = r.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["a ", "bold ", "sm", "!", " z"]);
        assert!(r[1].bold && r[2].bold && r[2].scale < 1.0 && r[3].bold);
        assert!(!r[4].bold);
        assert_eq!(plain("x <tt>y</tt>"), "x y");
    }

    #[test]
    fn span_weight_size_and_short_hex() {
        let r = parse("<span weight='bold' size=\"large\" foreground='#f00'>T</span>");
        assert!(r[0].bold);
        assert!((r[0].scale - 1.2).abs() < 1e-9);
        assert_eq!(r[0].color, Some((255, 0, 0)));
    }
}
