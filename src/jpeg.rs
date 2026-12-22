//! JPEG helpers: header parsing without decoding, and scaled decoding.

use crate::error::Result;

/// Iterates over marker segments up to the start of scan (SOS).
/// Yields `(marker, payload)`; `payload` excludes the 2 length bytes.
fn segments(data: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut pos = if data.starts_with(&[0xff, 0xd8]) {
        2
    } else {
        usize::MAX
    };
    std::iter::from_fn(move || {
        loop {
            if *data.get(pos)? != 0xff {
                return None;
            }
            // Skip 0xFF fill bytes.
            while data.get(pos + 1) == Some(&0xff) {
                pos += 1;
            }
            let marker = *data.get(pos + 1)?;
            pos += 2;
            match marker {
                0x01 | 0xd0..=0xd7 => continue,
                0xd9 | 0xda => return None,
                _ => {}
            }
            let len = u16::from_be_bytes([*data.get(pos)?, *data.get(pos + 1)?]) as usize;
            if len < 2 {
                return None;
            }
            let payload = data.get(pos + 2..pos + len)?;
            pos += len;
            return Some((marker, payload));
        }
    })
}

/// Image size from the SOF header, without decoding the image.
pub fn dimensions(data: &[u8]) -> Option<(u32, u32)> {
    segments(data)
        .find(|(m, _)| matches!(m, 0xc0..=0xcf) && !matches!(m, 0xc4 | 0xc8 | 0xcc))
        .and_then(|(_, p)| {
            let h = u16::from_be_bytes([*p.get(1)?, *p.get(2)?]) as u32;
            let w = u16::from_be_bytes([*p.get(3)?, *p.get(4)?]) as u32;
            (w > 0 && h > 0).then_some((w, h))
        })
}

/// Offset of the TIFF header in the APP1 EXIF segment, relative to the JPEG start.
pub fn exif_tiff_offset(data: &[u8]) -> Option<usize> {
    segments(data)
        .find(|(m, p)| *m == 0xe1 && p.starts_with(b"Exif\0\0"))
        .map(|(_, p)| p.as_ptr() as usize - data.as_ptr() as usize + 6)
}

/// Decoded RGB8 image.
pub struct Decoded {
    pub rgb: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Decodes a JPEG to RGB8 using IDCT scaling (1/8, 1/4, 1/2) so that the
/// result is at least `min_w`×`min_h` but as small as possible. For large
/// previews this skips most of the work.
pub fn decode_scaled(data: &[u8], min_w: u32, min_h: u32) -> Result<Decoded> {
    let mut dec = jpeg_decoder::Decoder::new(data);
    let clamp = |v: u32| v.clamp(1, u16::MAX as u32) as u16;
    let (w, h) = dec.scale(clamp(min_w), clamp(min_h))?;
    let pixels = dec.decode()?;
    let info = dec.info().expect("info is set after decode()");

    use jpeg_decoder::PixelFormat as P;
    let rgb = match info.pixel_format {
        P::RGB24 => pixels,
        P::L8 => pixels.iter().flat_map(|&l| [l, l, l]).collect(),
        // 16 bit (lossless JPEG only), big-endian → high byte.
        P::L16 => pixels
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[hi, _]| [hi, hi, hi])
            .collect(),
        // Practically never found in RAW previews; simple conversion without
        // color management. jpeg-decoder already returns non-inverted CMYK.
        P::CMYK32 => pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[c, m, y, k]| {
                let k = 255 - k as u32;
                let f = |v: u8| ((255 - v as u32) * k / 255) as u8;
                [f(c), f(m), f(y)]
            })
            .collect(),
    };

    Ok(Decoded {
        rgb,
        width: w as u32,
        height: h as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal JPEG header: SOI, APP1(Exif), SOF0, SOS.
    fn header(w: u16, h: u16) -> Vec<u8> {
        let mut v = vec![0xff, 0xd8];
        v.extend([0xff, 0xe1, 0x00, 0x0a]);
        v.extend(b"Exif\0\0II");
        v.extend([0xff, 0xff]); // fill byte before the next marker
        v.extend([0xff, 0xc0, 0x00, 0x0b, 8]);
        v.extend(h.to_be_bytes());
        v.extend(w.to_be_bytes());
        v.extend([1, 1, 0x11, 0]);
        v.extend([0xff, 0xda, 0x00, 0x02]);
        v
    }

    #[test]
    fn reads_sof_dimensions() {
        assert_eq!(dimensions(&header(4416, 2944)), Some((4416, 2944)));
    }

    #[test]
    fn finds_exif() {
        let h = header(1, 1);
        let off = exif_tiff_offset(&h).unwrap();
        assert_eq!(&h[off..off + 2], b"II");
    }

    #[test]
    fn garbage_is_rejected() {
        assert_eq!(dimensions(b""), None);
        assert_eq!(dimensions(b"\xff\xd8"), None);
        assert_eq!(dimensions(b"not a jpeg"), None);
        assert_eq!(dimensions(&[0xff, 0xd8, 0xff, 0xc0, 0x00, 0x01]), None);
        assert_eq!(exif_tiff_offset(b"\xff\xd8\xff\xda"), None);
    }

    #[test]
    fn truncation_never_panics() {
        let h = header(100, 100);
        for cut in 0..h.len() {
            let _ = dimensions(&h[..cut]);
            let _ = exif_tiff_offset(&h[..cut]);
        }
    }

    #[test]
    fn decode_garbage_errors() {
        assert!(decode_scaled(&header(16, 16), 8, 8).is_err());
    }
}
