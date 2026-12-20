//! Sony ARW: TIFF container with Make = "SONY".
//!
//! Typical previews: IFD0 → JPEGInterchangeFormat (e.g. 1616×1080),
//! IFD1 → EXIF thumbnail (160×120), IFD2 → full-resolution JPEG.

use super::{RawFormat, make_preview};
use crate::error::{Error, Result};
use crate::preview::Preview;
use crate::tiff;

pub struct Arw;

impl RawFormat for Arw {
    fn name(&self) -> &'static str {
        "ARW"
    }

    fn mime_types(&self) -> &'static [&'static str] {
        &["image/x-sony-arw"]
    }

    fn detect(&self, data: &[u8]) -> bool {
        tiff::endian(data).is_some()
            && tiff::scan(data, 0)
                .and_then(|i| i.make)
                .is_some_and(|m| m.to_ascii_uppercase().starts_with("SONY"))
    }

    fn previews(&self, data: &[u8]) -> Result<Vec<Preview>> {
        let info = tiff::scan(data, 0).ok_or(Error::Malformed {
            format: "ARW",
            reason: "no valid TIFF header",
        })?;
        Ok(info
            .jpegs
            .into_iter()
            .filter_map(|r| make_preview(data, r, info.orientation))
            .collect())
    }
}
