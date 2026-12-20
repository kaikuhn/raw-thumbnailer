//! Fast thumbnails for camera RAW files (Nautilus / GNOME thumbnailer).
//!
//! Instead of developing the RAW data, the JPEG preview embedded by the
//! camera is used:
//!
//! 1. Open the file via `mmap` (only the pages needed are read).
//! 2. Detect the format ([`formats`]) and list all embedded JPEGs.
//! 3. Pick the smallest preview that is large enough ([`preview::select`]).
//! 4. Decode the JPEG with IDCT scaling (down to 1/8, which skips most of the work).
//! 5. Resize to the target size with SIMD and apply the orientation.
//! 6. Write a PNG with fast compression.
//!
//! ```no_run
//! raw_thumbnailer::generate("photo.ARW".as_ref(), "thumb.png".as_ref(), 256).unwrap();
//! ```

pub mod error;
pub mod formats;
pub mod jpeg;
pub mod orientation;
pub mod preview;
pub mod tiff;

use std::fs::File;
use std::io::{BufWriter, Write};
use std::ops::Deref;
use std::path::Path;

use fast_image_resize as fir;

pub use error::{Error, Result};
pub use formats::RawFormat;
pub use preview::Preview;

/// Largest allowed edge length (GNOME uses at most 1024).
pub const MAX_SIZE: u32 = 8192;

/// Finished thumbnail as an RGB8 buffer (rows without padding).
#[derive(Debug, Clone)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// File contents, either memory-mapped or (if mmap fails, e.g. on some FUSE
/// file systems) read completely.
pub enum FileData {
    Mapped(memmap2::Mmap),
    Owned(Vec<u8>),
}

impl Deref for FileData {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Self::Mapped(m) => m,
            Self::Owned(v) => v,
        }
    }
}

/// Opens a file for reading.
pub fn load(path: &Path) -> Result<FileData> {
    let io = |source| Error::Io {
        path: path.to_owned(),
        source,
    };
    let file = File::open(path).map_err(io)?;
    // SAFETY: The mapping is read-only. If the file is truncated externally
    // while being read, SIGBUS may occur; for a short-lived thumbnailer that
    // GNOME runs in a sandbox this is acceptable and only aborts this process.
    // No madvise(RANDOM): the preview JPEG is read sequentially, and kernel
    // readahead makes cold-cache reads ~25 % faster for large previews.
    match unsafe { memmap2::Mmap::map(&file) } {
        Ok(m) => Ok(FileData::Mapped(m)),
        Err(_) => std::fs::read(path).map(FileData::Owned).map_err(io),
    }
}

/// Detects the format and lists all embedded previews.
pub fn previews(data: &[u8]) -> Result<(&'static dyn RawFormat, Vec<Preview>)> {
    let format = formats::detect(data).ok_or(Error::UnsupportedFormat)?;
    Ok((format, format.previews(data)?))
}

/// Target size that fits `(w, h)` into a `size`×`size` square while keeping
/// the aspect ratio. Never upscales.
pub fn fit(w: u32, h: u32, size: u32) -> (u32, u32) {
    let max = w.max(h);
    if max <= size {
        return (w, h);
    }
    let scale = |v: u32| {
        ((u64::from(v) * u64::from(size) + u64::from(max) / 2) / u64::from(max)).max(1) as u32
    };
    (scale(w), scale(h))
}

/// Creates a thumbnail from the contents of a RAW file.
pub fn thumbnail_from_bytes(data: &[u8], size: u32) -> Result<Thumbnail> {
    if size == 0 || size > MAX_SIZE {
        return Err(Error::InvalidSize(size));
    }
    let (_, list) = previews(data)?;
    let mut candidates = list;

    // If the selected preview is broken, try the next best one.
    loop {
        let p = preview::select(&candidates, size)
            .ok_or(Error::NoPreview)?
            .clone();
        match render(&data[p.range.clone()], &p, size) {
            Ok(t) => return Ok(t),
            Err(e) if candidates.len() <= 1 => return Err(e),
            Err(_) => candidates.retain(|c| c.range != p.range),
        }
    }
}

fn render(jpeg_data: &[u8], p: &Preview, size: u32) -> Result<Thumbnail> {
    let (tw, th) = fit(p.width, p.height, size);
    let dec = jpeg::decode_scaled(jpeg_data, tw, th)?;

    let (rgb, w, h) = if (dec.width, dec.height) == (tw, th) {
        (dec.rgb, tw, th)
    } else {
        // Use the aspect ratio of the actually decoded image
        // (IDCT scaling rounds up).
        let (tw, th) = fit(dec.width, dec.height, size);
        (resize(dec, tw, th)?, tw, th)
    };

    let (rgb, width, height) = p.orientation.apply(rgb, w, h);
    Ok(Thumbnail { width, height, rgb })
}

fn resize(src: jpeg::Decoded, w: u32, h: u32) -> Result<Vec<u8>> {
    let err = |e: &dyn std::fmt::Display| Error::Resize(e.to_string());
    let src = fir::images::Image::from_vec_u8(src.width, src.height, src.rgb, fir::PixelType::U8x3)
        .map_err(|e| err(&e))?;
    let mut dst = fir::images::Image::new(w, h, fir::PixelType::U8x3);
    let opts = fir::ResizeOptions::new()
        .resize_alg(fir::ResizeAlg::Convolution(fir::FilterType::Lanczos3));
    fir::Resizer::new()
        .resize(&src, &mut dst, &opts)
        .map_err(|e| err(&e))?;
    Ok(dst.into_vec())
}

/// Encodes a thumbnail as PNG.
pub fn write_png<W: Write>(t: &Thumbnail, out: W) -> Result<()> {
    let mut enc = png::Encoder::new(out, t.width, t.height);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut w = enc.write_header()?;
    w.write_image_data(&t.rgb)?;
    w.finish()?;
    Ok(())
}

/// Full pipeline: read the RAW file, create the thumbnail, write the PNG.
///
/// On error no (partial) output file is left behind.
pub fn generate(input: &Path, output: &Path, size: u32) -> Result<()> {
    let data = load(input)?;
    let thumb = thumbnail_from_bytes(&data, size)?;
    drop(data);

    let io = |source| Error::Io {
        path: output.to_owned(),
        source,
    };
    let result = (|| {
        let file = File::create(output).map_err(io)?;
        let mut buf = BufWriter::new(file);
        write_png(&thumb, &mut buf)?;
        buf.into_inner().map_err(|e| io(e.into_error()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(output);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_aspect_and_never_upscales() {
        assert_eq!(fit(6000, 4000, 256), (256, 171));
        assert_eq!(fit(4000, 6000, 256), (171, 256));
        assert_eq!(fit(100, 50, 256), (100, 50));
        assert_eq!(fit(10000, 1, 256), (256, 1));
        assert_eq!(fit(256, 256, 256), (256, 256));
    }

    #[test]
    fn invalid_sizes() {
        assert!(matches!(
            thumbnail_from_bytes(b"", 0),
            Err(Error::InvalidSize(0))
        ));
        assert!(matches!(
            thumbnail_from_bytes(b"", MAX_SIZE + 1),
            Err(Error::InvalidSize(_))
        ));
    }

    #[test]
    fn unsupported_data() {
        assert!(matches!(
            thumbnail_from_bytes(b"xyz", 128),
            Err(Error::UnsupportedFormat)
        ));
    }

    #[test]
    fn png_roundtrip() {
        let t = Thumbnail {
            width: 2,
            height: 1,
            rgb: vec![255, 0, 0, 0, 0, 255],
        };
        let mut buf = Vec::new();
        write_png(&t, &mut buf).unwrap();
        let dec = png::Decoder::new(std::io::Cursor::new(buf));
        let mut r = dec.read_info().unwrap();
        let mut out = vec![0; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut out).unwrap();
        assert_eq!((info.width, info.height), (2, 1));
        assert_eq!(&out[..6], &t.rgb[..]);
    }
}
