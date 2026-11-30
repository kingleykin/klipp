//! Turning copied image data (PNG, TIFF or JPEG, as apps put it on the clipboard)
//! into what the history stores: a PNG plus a small PNG thumbnail.

use std::io::Cursor;

use image::{DynamicImage, ImageFormat, ImageReader, imageops::FilterType};

use crate::{Error, Result};

/// Copied image data larger than this is not read. Many apps offer only
/// uncompressed TIFF, so this allows a 4K or 5K screenshot.
pub const MAX_INPUT_BYTES: usize = 128 * 1024 * 1024;
/// Images whose PNG is larger than this are not stored.
pub const MAX_IMAGE_BYTES: usize = 25 * 1024 * 1024;
/// Images with more pixels than this are not recorded (a decoded 8K screenshot is
/// ~130 MB of RGBA; this keeps memory bounded).
pub const MAX_IMAGE_PIXELS: u64 = 50_000_000;
/// Longest side of thumbnails, in pixels (2x for a 48 pt thumbnail).
pub const THUMBNAIL_SIZE: u32 = 96;

/// An image ready to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedImage {
    pub png: Vec<u8>,
    pub thumbnail_png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

fn bad(reason: impl Into<String>) -> Error {
    Error::Image(reason.into())
}

/// Decodes `bytes` (format detected from the data), re-encodes it as PNG if
/// needed and makes a thumbnail.
pub fn prepare(bytes: &[u8]) -> Result<PreparedImage> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(bad("image is too large to keep"));
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| bad(e.to_string()))?;
    let format = reader.format().ok_or_else(|| bad("unknown image format"))?;
    let (width, height) = reader.into_dimensions().map_err(|e| bad(e.to_string()))?;
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err(bad("image has too many pixels to keep"));
    }
    let decoded = image::load_from_memory_with_format(bytes, format).map_err(|e| bad(e.to_string()))?;

    let png = if format == ImageFormat::Png {
        bytes.to_vec()
    } else {
        encode_png(&decoded)?
    };
    if png.len() > MAX_IMAGE_BYTES {
        return Err(bad("image is too large to keep"));
    }
    let thumbnail = decoded.resize(THUMBNAIL_SIZE, THUMBNAIL_SIZE, FilterType::Triangle);
    Ok(PreparedImage {
        png,
        thumbnail_png: encode_png(&thumbnail)?,
        width,
        height,
    })
}

fn encode_png(image: &DynamicImage) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|e| bad(e.to_string()))?;
    Ok(out)
}

/// Decodes a stored PNG to RGBA8 (for clipboards that take raw pixels).
pub fn png_to_rgba(png: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    let decoded =
        image::load_from_memory_with_format(png, ImageFormat::Png).map_err(|e| bad(e.to_string()))?;
    let rgba = decoded.to_rgba8();
    Ok((rgba.width(), rgba.height(), rgba.into_raw()))
}

#[cfg(test)]
pub(crate) fn test_png(width: u32, height: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(width, height, |x, y| {
        image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, 255])
    });
    encode_png(&DynamicImage::ImageRgba8(img)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepares_png_and_thumbnail() {
        let png = test_png(400, 200);
        let img = prepare(&png).unwrap();
        assert_eq!((img.width, img.height), (400, 200));
        assert_eq!(img.png, png);
        let thumb = image::load_from_memory(&img.thumbnail_png).unwrap();
        assert_eq!((thumb.width(), thumb.height()), (96, 48));
    }

    #[test]
    fn converts_tiff_to_png() {
        let img = DynamicImage::ImageRgba8(image::RgbaImage::new(10, 10));
        let mut tiff = Vec::new();
        img.write_to(&mut Cursor::new(&mut tiff), ImageFormat::Tiff)
            .unwrap();
        let prepared = prepare(&tiff).unwrap();
        assert!(prepared.png.starts_with(b"\x89PNG"));
        assert_eq!(png_to_rgba(&prepared.png).unwrap().2.len(), 10 * 10 * 4);
    }

    #[test]
    fn rejects_garbage() {
        assert!(prepare(b"definitely not an image").is_err());
    }
}
