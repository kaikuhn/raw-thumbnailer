//! Format registry.
//!
//! Adding a new RAW format:
//! 1. Create `src/formats/<name>.rs` and implement [`RawFormat`].
//! 2. Declare the module here and add it to [`FORMATS`].
//! 3. Add the MIME type to `data/raw-thumbnailer.thumbnailer.in`.
//!
//! For TIFF-based formats (NEF, DNG, PEF, ORF, …) [`crate::tiff::scan`] does
//! the actual work; use `arw.rs` as a template.

mod arw;
mod raf;

pub use arw::Arw;
pub use raf::Raf;

use std::ops::Range;

use crate::error::Result;
use crate::jpeg;
use crate::orientation::Orientation;
use crate::preview::Preview;

pub trait RawFormat: Sync {
    /// Short name, e.g. `"ARW"`.
    fn name(&self) -> &'static str;

    /// MIME types as defined by shared-mime-info.
    fn mime_types(&self) -> &'static [&'static str];

    /// Detects the format from the file contents (not the extension).
    fn detect(&self, data: &[u8]) -> bool;

    /// Returns all embedded JPEG previews.
    fn previews(&self, data: &[u8]) -> Result<Vec<Preview>>;
}

/// All supported formats in detection order. Specific formats must come
/// before generic ones.
pub static FORMATS: &[&dyn RawFormat] = &[&Raf, &Arw];

/// Detects the format of a file.
pub fn detect(data: &[u8]) -> Option<&'static dyn RawFormat> {
    FORMATS.iter().copied().find(|f| f.detect(data))
}

/// Creates a [`Preview`] from a byte range if it holds a JPEG with a
/// readable SOF header.
pub(crate) fn make_preview(
    data: &[u8],
    range: Range<usize>,
    orientation: Orientation,
) -> Option<Preview> {
    let (width, height) = jpeg::dimensions(data.get(range.clone())?)?;
    Some(Preview {
        range,
        width,
        height,
        orientation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_unique() {
        let mut names: Vec<_> = FORMATS.iter().map(|f| f.name()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), FORMATS.len());
    }

    #[test]
    fn unknown_data_not_detected() {
        assert!(detect(b"").is_none());
        assert!(detect(&[0u8; 512]).is_none());
        assert!(detect(b"\xff\xd8\xff\xe0 plain jpeg").is_none());
    }
}
