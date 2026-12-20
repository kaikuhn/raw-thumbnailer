//! Fujifilm RAF.
//!
//! Header layout (big-endian):
//! ```text
//! 0x00  16 B  "FUJIFILMCCD-RAW "
//! 0x54   4 B  offset of the embedded JPEG preview
//! 0x58   4 B  length of the JPEG preview
//! ```
//! The JPEG carries EXIF data in APP1 with the orientation and a small
//! thumbnail in IFD1.

use super::{RawFormat, make_preview};
use crate::error::{Error, Result};
use crate::preview::Preview;
use crate::{jpeg, tiff};

const MAGIC: &[u8] = b"FUJIFILMCCD-RAW ";
const JPEG_OFFSET_POS: usize = 0x54;

pub struct Raf;

fn be_u32(data: &[u8], pos: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(pos..pos + 4)?.try_into().ok()?))
}

fn malformed(reason: &'static str) -> Error {
    Error::Malformed {
        format: "RAF",
        reason,
    }
}

impl RawFormat for Raf {
    fn name(&self) -> &'static str {
        "RAF"
    }

    fn mime_types(&self) -> &'static [&'static str] {
        &["image/x-fuji-raf"]
    }

    fn detect(&self, data: &[u8]) -> bool {
        data.starts_with(MAGIC)
    }

    fn previews(&self, data: &[u8]) -> Result<Vec<Preview>> {
        let off = be_u32(data, JPEG_OFFSET_POS).ok_or(malformed("header too short"))? as usize;
        let len = be_u32(data, JPEG_OFFSET_POS + 4).ok_or(malformed("header too short"))? as usize;
        let end = off
            .checked_add(len)
            .ok_or(malformed("invalid JPEG length"))?;
        let jpeg_data = data
            .get(off..end)
            .ok_or(malformed("JPEG outside of file"))?;

        // EXIF inside the JPEG: orientation and optional thumbnail (IFD1).
        let exif = jpeg::exif_tiff_offset(jpeg_data).and_then(|t| tiff::scan(data, off + t));
        let orientation = exif.as_ref().map(|e| e.orientation).unwrap_or_default();

        let mut previews: Vec<Preview> = make_preview(data, off..end, orientation)
            .into_iter()
            .collect();
        if let Some(exif) = exif {
            previews.extend(
                exif.jpegs
                    .into_iter()
                    .filter(|r| r.start != off)
                    .filter_map(|r| make_preview(data, r, orientation)),
            );
        }
        Ok(previews)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_magic() {
        assert!(Raf.detect(b"FUJIFILMCCD-RAW 0201FF..."));
        assert!(!Raf.detect(b"FUJIFILM"));
    }

    #[test]
    fn short_header_is_error() {
        assert!(Raf.previews(MAGIC).is_err());
    }

    #[test]
    fn jpeg_out_of_bounds_is_error() {
        let mut d = MAGIC.to_vec();
        d.resize(0x5c, 0);
        d[0x54..0x58].copy_from_slice(&0x100u32.to_be_bytes());
        d[0x58..0x5c].copy_from_slice(&0xffff_ffffu32.to_be_bytes());
        assert!(Raf.previews(&d).is_err());
    }
}
