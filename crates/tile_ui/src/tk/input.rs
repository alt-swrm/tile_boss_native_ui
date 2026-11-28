//! Input: modifier and key constants shared by the backends, and the
//! backend's controllers (click, drag, scroll, motion, pinch, rotate, keys).

pub use super::backend::input::*;

pub const SHIFT: u32 = 1;
pub const CTRL: u32 = 4;
pub const ALT: u32 = 8;

pub const KEY_ESCAPE: u32 = 0xff1b;
pub const KEY_DELETE: u32 = 0xffff;
pub const KEY_BACKSPACE: u32 = 0xff08;
pub const KEY_LEFT: u32 = 0xff51;
pub const KEY_UP: u32 = 0xff52;
pub const KEY_RIGHT: u32 = 0xff53;
pub const KEY_DOWN: u32 = 0xff54;
pub const KEY_RETURN: u32 = 0xff0d;

/// Lower-case a Latin keyval (so Ctrl+Shift+Z matches 'z').
pub fn lower(keyval: u32) -> u32 {
    if (b'A' as u32..=b'Z' as u32).contains(&keyval) {
        keyval + 32
    } else {
        keyval
    }
}
