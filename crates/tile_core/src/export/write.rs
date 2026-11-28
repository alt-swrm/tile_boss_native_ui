use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;

use image::RgbImage;
use image::codecs::jpeg::{JpegEncoder, PixelDensity};

use super::{ExportError, ExportSettings, OutputFormat, Result};

/// Encode `img` with the print DPI recorded in the file.
pub fn write_tile(img: &RgbImage, path: &Path, settings: &ExportSettings) -> Result<()> {
    let display = || path.to_string_lossy().into_owned();
    let io_err = |source| ExportError::Write {
        path: display(),
        source,
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(io_err)?;
    }
    let file = File::create(path).map_err(io_err)?;
    let mut w = BufWriter::new(file);
    match settings.format {
        OutputFormat::Jpeg => {
            let mut enc =
                JpegEncoder::new_with_quality(&mut w, settings.jpeg_quality.clamp(1, 100));
            enc.set_pixel_density(PixelDensity::dpi(settings.dpi.min(u16::MAX as u32) as u16));
            enc.encode_image(img).map_err(|e| ExportError::Encode {
                path: display(),
                message: e.to_string(),
            })?;
        }
        OutputFormat::Png => {
            let mut enc = png::Encoder::new(&mut w, img.width(), img.height());
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let ppm = (settings.dpi as f64 / 0.0254).round() as u32;
            enc.set_pixel_dims(Some(png::PixelDimensions {
                xppu: ppm,
                yppu: ppm,
                unit: png::Unit::Meter,
            }));
            let encode_err = |e: png::EncodingError| ExportError::Encode {
                path: display(),
                message: e.to_string(),
            };
            let mut writer = enc.write_header().map_err(encode_err)?;
            writer.write_image_data(img.as_raw()).map_err(encode_err)?;
            writer.finish().map_err(encode_err)?;
        }
    }
    Ok(())
}
