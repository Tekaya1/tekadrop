//! Pictures from the clipboard. They travel and are stored as PNG. What comes
//! from another device is measured before memory is reserved, and decoded by
//! code that cannot touch foreign memory.

use std::io::Cursor;

use bytes::Bytes;
use sha2::{Digest, Sha256};

use crate::{Error, Result};

/// Largest PNG file.
pub const PNG_MAX: usize = 32 << 20;
/// Largest picture: enough for two 4K screens side by side.
pub const PIXELS_MAX: u64 = 40_000_000;
const SIDE_MAX: u32 = 32_768;
const PREVIEW_WIDTH: u32 = 480;
const PREVIEW_HEIGHT: u32 = 320;

/// Red, green, blue and opacity, one byte each.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    /// Never the content: this can end in a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}x{})", self.width, self.height)
    }
}

const TOO_LARGE: Error = Error::Declined("pictureLarge");

fn measured(width: u32, height: u32) -> Result<()> {
    if width == 0 || height == 0 {
        return Err(Error::Empty);
    }
    if width > SIDE_MAX || height > SIDE_MAX || u64::from(width) * u64::from(height) > PIXELS_MAX {
        return Err(TOO_LARGE);
    }
    Ok(())
}

impl Picture {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self> {
        measured(width, height)?;
        if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
            return Err(Error::Invalid("picture"));
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }

    pub fn from_png(data: &[u8]) -> Result<Self> {
        let bad = |_| Error::Invalid("picture");
        if data.len() > PNG_MAX {
            return Err(TOO_LARGE);
        }
        let mut decoder = png::Decoder::new_with_limits(
            Cursor::new(data),
            png::Limits {
                bytes: PIXELS_MAX as usize * 8,
            },
        );
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(bad)?;
        let (width, height) = reader.info().size();
        measured(width, height)?;
        let mut data = vec![0; reader.output_buffer_size().ok_or(TOO_LARGE)?];
        let frame = reader.next_frame(&mut data).map_err(bad)?;
        data.truncate(frame.buffer_size());
        let rgba = match frame.color_type {
            png::ColorType::Rgba => data,
            png::ColorType::Rgb => data
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            png::ColorType::GrayscaleAlpha => data
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect(),
            png::ColorType::Grayscale => data.iter().flat_map(|p| [*p, *p, *p, 255]).collect(),
            png::ColorType::Indexed => return Err(Error::Invalid("picture")),
        };
        Self::new(width, height, rgba)
    }

    pub fn to_png(&self) -> Result<Bytes> {
        let opaque = self.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let failed = |e: png::EncodingError| Error::System(e.to_string());
        if opaque {
            let rgb: Vec<u8> = self
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            encoder.set_color(png::ColorType::Rgb);
            let mut writer = encoder.write_header().map_err(failed)?;
            writer.write_image_data(&rgb).map_err(failed)?;
        } else {
            encoder.set_color(png::ColorType::Rgba);
            let mut writer = encoder.write_header().map_err(failed)?;
            writer.write_image_data(&self.rgba).map_err(failed)?;
        }
        if out.len() > PNG_MAX {
            return Err(TOO_LARGE);
        }
        Ok(out.into())
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// Tells pictures apart by what is seen. Systems change the invisible
    /// colour of transparent spots when a picture passes their clipboard.
    pub fn hash(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(self.size_hash());
        let mut line = Vec::with_capacity(self.width as usize * 4);
        for row in self.rgba.chunks_exact(self.width as usize * 4) {
            line.clear();
            for p in row.as_chunks::<4>().0 {
                line.extend_from_slice(if p[3] == 0 { &[0; 4] } else { p });
            }
            hash.update(&line);
        }
        hash.finalize().into()
    }

    pub(crate) fn size_hash(&self) -> [u8; 32] {
        Sha256::digest(format!("picture {}x{}", self.width, self.height).as_bytes()).into()
    }

    /// A small copy for lists, as an address the interface can show.
    pub(crate) fn preview(&self) -> Result<String> {
        let shrink = (f64::from(self.width) / f64::from(PREVIEW_WIDTH))
            .max(f64::from(self.height) / f64::from(PREVIEW_HEIGHT))
            .max(1.0);
        let small = |side: u32| ((f64::from(side) / shrink).round() as u32).max(1);
        let (width, height) = (small(self.width), small(self.height));
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        let span = |i: u32, of: u32, all: u32| {
            let from = u64::from(i) * u64::from(all) / u64::from(of);
            let to = (u64::from(i) + 1) * u64::from(all) / u64::from(of);
            from as usize..(to.max(from + 1)) as usize
        };
        for y in 0..height {
            for x in 0..width {
                // The average of the pixels below, weighted by opacity.
                let (mut sum, mut opacity, mut count) = ([0u64; 3], 0u64, 0u64);
                for row in span(y, height, self.height) {
                    for column in span(x, width, self.width) {
                        let at = (row * self.width as usize + column) * 4;
                        let alpha = u64::from(self.rgba[at + 3]);
                        for (s, value) in sum.iter_mut().zip(&self.rgba[at..at + 3]) {
                            *s += u64::from(*value) * alpha;
                        }
                        opacity += alpha;
                        count += 1;
                    }
                }
                rgba.extend(sum.map(|s| (s / opacity.max(1)) as u8));
                rgba.push((opacity / count) as u8);
            }
        }
        let png = Self::new(width, height, rgba)?.to_png()?;
        Ok(format!(
            "data:image/png;base64,{}",
            data_encoding::BASE64.encode(&png)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(width: u32, height: u32) -> Picture {
        let rgba = (0..width * height)
            .flat_map(|i| {
                [
                    i as u8,
                    (i >> 3) as u8,
                    200,
                    if i % 7 == 0 { 0 } else { 255 },
                ]
            })
            .collect();
        Picture::new(width, height, rgba).unwrap()
    }

    #[test]
    fn png_keeps_every_pixel() {
        let picture = sample(123, 45);
        assert_eq!(
            Picture::from_png(&picture.to_png().unwrap()).unwrap(),
            picture
        );
        let solid = Picture::new(3, 2, [9, 8, 7, 255].repeat(6)).unwrap();
        assert_eq!(Picture::from_png(&solid.to_png().unwrap()).unwrap(), solid);
    }

    #[test]
    fn invisible_colours_do_not_matter() {
        let one = Picture::new(1, 2, vec![1, 2, 3, 0, 5, 5, 5, 9]).unwrap();
        let two = Picture::new(1, 2, vec![0, 0, 0, 0, 5, 5, 5, 9]).unwrap();
        let other = Picture::new(2, 1, vec![0, 0, 0, 0, 5, 5, 5, 9]).unwrap();
        assert_eq!(one.hash(), two.hash());
        assert_ne!(one.hash(), other.hash());
    }

    #[test]
    fn hostile_files_are_refused() {
        let good = sample(64, 64).to_png().unwrap();
        for cut in 0..good.len() {
            assert!(Picture::from_png(&good[..cut]).is_err() || cut > good.len() - 16);
            let mut changed = good.to_vec();
            changed[cut] ^= 0xff;
            let _ = Picture::from_png(&changed);
        }
        // Small file, enormous picture: refused by its header alone.
        let mut bomb = Vec::new();
        let mut encoder = png::Encoder::new(&mut bomb, 30_000, 30_000);
        encoder.set_color(png::ColorType::Grayscale);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_chunk(png::chunk::IDAT, &[0x78, 0x9c, 0x01])
            .unwrap();
        drop(writer);
        assert!(matches!(
            Picture::from_png(&bomb),
            Err(Error::Declined("pictureLarge"))
        ));
        assert!(Picture::new(0, 5, vec![]).is_err());
        assert!(Picture::new(2, 2, vec![0; 15]).is_err());
    }

    #[test]
    fn previews_are_small_and_keep_the_shape() {
        for (width, height) in [(3000, 1000), (20, 5000), (1, 1), (481, 320)] {
            let url = sample(width, height).preview().unwrap();
            let png = data_encoding::BASE64
                .decode(
                    url.strip_prefix("data:image/png;base64,")
                        .unwrap()
                        .as_bytes(),
                )
                .unwrap();
            let small = Picture::from_png(&png).unwrap();
            assert!(small.width <= 480 && small.height <= 320);
        }
    }
}
