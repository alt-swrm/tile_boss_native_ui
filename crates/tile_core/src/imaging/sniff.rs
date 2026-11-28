//! What a file really is, from its first bytes (extensions lie: phone backup
//! apps happily save videos as `.jpg`).

use std::fs::File;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Jpeg,
    Png,
    Webp,
    Tiff,
    /// HEIC/HEIF photo.
    Heif,
    /// AVIF photo (not supported yet).
    Avif,
    Mp4Video,
    QuickTimeVideo,
    /// Zero length or only zero bytes at the start (incomplete copy).
    Empty,
    /// Not recognised; the decoders may still try.
    Unknown,
}

impl FileKind {
    /// Formats Tile Boss can decode.
    pub fn is_supported_photo(self) -> bool {
        matches!(
            self,
            Self::Jpeg | Self::Png | Self::Webp | Self::Tiff | Self::Heif
        )
    }

    /// Recognised as something we cannot open (decoding would only fail).
    pub fn is_known_unsupported(self) -> bool {
        !self.is_supported_photo() && self != Self::Unknown
    }

    /// Short machine-readable name used across the API.
    pub fn code(self) -> &'static str {
        match self {
            Self::Jpeg | Self::Png | Self::Webp | Self::Tiff | Self::Heif => "photo",
            Self::Avif => "unsupported-photo",
            Self::Mp4Video | Self::QuickTimeVideo => "video",
            Self::Empty => "empty",
            Self::Unknown => "unknown",
        }
    }

    /// Human description, e.g. "an MP4 video".
    pub fn describe(self) -> &'static str {
        match self {
            Self::Jpeg => "a JPEG photo",
            Self::Png => "a PNG image",
            Self::Webp => "a WebP image",
            Self::Tiff => "a TIFF image",
            Self::Heif => "a HEIC/HEIF photo",
            Self::Avif => "an AVIF photo (not supported yet)",
            Self::Mp4Video => "an MP4 video",
            Self::QuickTimeVideo => "a QuickTime video",
            Self::Empty => "empty (no image data, maybe an incomplete copy)",
            Self::Unknown => "of an unknown type",
        }
    }
}

/// Classify a header (at least the first 16 bytes when available).
pub fn sniff_bytes(h: &[u8]) -> FileKind {
    if h.is_empty() || h.iter().all(|&b| b == 0) {
        return FileKind::Empty;
    }
    if h.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return FileKind::Jpeg;
    }
    if h.starts_with(b"\x89PNG\r\n\x1a\n") {
        return FileKind::Png;
    }
    if h.len() >= 12 && &h[0..4] == b"RIFF" && &h[8..12] == b"WEBP" {
        return FileKind::Webp;
    }
    if h.starts_with(b"II*\0") || h.starts_with(b"MM\0*") {
        return FileKind::Tiff;
    }
    if h.len() >= 12 && &h[4..8] == b"ftyp" {
        return match &h[8..12] {
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" => FileKind::Heif,
            b"avif" | b"avis" => FileKind::Avif,
            // Generic HEIF brands: the compatible brands tell the codec.
            b"mif1" | b"mif2" | b"msf1" if has_compatible_brand(h, &[b"avif", b"avis"]) => {
                FileKind::Avif
            }
            b"mif1" | b"mif2" | b"msf1" => FileKind::Heif,
            b"qt  " => FileKind::QuickTimeVideo,
            _ => FileKind::Mp4Video, // isom, mp41, mp42, iso*, M4V , 3gp*…
        };
    }
    FileKind::Unknown
}

/// Whether the `ftyp` box at the start of `h` lists one of `brands` among
/// its compatible brands (as far as `h` reaches).
fn has_compatible_brand(h: &[u8], brands: &[&[u8; 4]]) -> bool {
    let size = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as usize;
    let end = size.min(h.len());
    // size, "ftyp", major brand, minor version, then compatible brands.
    h.get(16..end)
        .is_some_and(|rest| rest.as_chunks::<4>().0.iter().any(|b| brands.contains(&b)))
}

/// Read the first bytes of `path` and classify them.
pub fn sniff(path: &Path) -> std::io::Result<FileKind> {
    let mut buf = [0u8; 64];
    let mut f = File::open(path)?;
    let mut n = 0;
    while n < buf.len() {
        let read = f.read(&mut buf[n..])?;
        if read == 0 {
            break;
        }
        n += read;
    }
    Ok(sniff_bytes(&buf[..n]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_headers() {
        assert_eq!(sniff_bytes(&[0xFF, 0xD8, 0xFF, 0xE1, 0, 0]), FileKind::Jpeg);
        assert_eq!(sniff_bytes(b"\x89PNG\r\n\x1a\n...."), FileKind::Png);
        assert_eq!(sniff_bytes(b"RIFF\x10\0\0\0WEBPVP8 "), FileKind::Webp);
        assert_eq!(sniff_bytes(b"II*\0\x08\0\0\0"), FileKind::Tiff);
        // The real header from a phone backup "IMG_….jpg".
        assert_eq!(
            sniff_bytes(b"\0\0\0\x18ftypmp42\0\0\0\0isommp42"),
            FileKind::Mp4Video
        );
        assert_eq!(sniff_bytes(b"\0\0\0\x18ftypheic\0\0\0\0"), FileKind::Heif);
        assert_eq!(sniff_bytes(b"\0\0\0\x1cftypavif\0\0\0\0"), FileKind::Avif);
        // Generic brand: the compatible brands decide.
        assert_eq!(
            sniff_bytes(b"\0\0\0\x1cftypmif1\0\0\0\0mif1miafheic"),
            FileKind::Heif
        );
        assert_eq!(
            sniff_bytes(b"\0\0\0\x1cftypmif1\0\0\0\0mif1miafavif"),
            FileKind::Avif
        );
        assert_eq!(
            sniff_bytes(b"\0\0\0\x14ftypqt  \0\0\0\0"),
            FileKind::QuickTimeVideo
        );
        assert_eq!(sniff_bytes(&[0; 32]), FileKind::Empty);
        assert_eq!(sniff_bytes(&[]), FileKind::Empty);
        assert_eq!(sniff_bytes(b"hello world, not an image"), FileKind::Unknown);
    }

    #[test]
    fn codes() {
        assert!(FileKind::Jpeg.is_supported_photo());
        assert!(FileKind::Mp4Video.is_known_unsupported());
        assert!(!FileKind::Unknown.is_known_unsupported());
        assert!(FileKind::Heif.is_supported_photo());
        assert_eq!(FileKind::Heif.code(), "photo");
        assert_eq!(FileKind::Avif.code(), "unsupported-photo");
    }
}
