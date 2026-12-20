//! Embedded preview descriptions and selection of the best match.

use std::ops::Range;

use crate::orientation::Orientation;

/// A JPEG embedded in a RAW file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// Byte range of the JPEG stream within the file.
    pub range: Range<usize>,
    /// Width according to the JPEG SOF header (before applying orientation).
    pub width: u32,
    /// Height according to the JPEG SOF header (before applying orientation).
    pub height: u32,
    /// EXIF orientation to apply.
    pub orientation: Orientation,
}

impl Preview {
    pub fn max_side(&self) -> u32 {
        self.width.max(self.height)
    }

    pub fn len(&self) -> usize {
        self.range.len()
    }

    pub fn is_empty(&self) -> bool {
        self.range.is_empty()
    }

    fn aspect(&self) -> f64 {
        self.width as f64 / self.height as f64
    }
}

/// Maximum relative deviation of the aspect ratio from the largest preview.
///
/// Small EXIF thumbnails (usually 160×120, 4:3) contain black bars on 3:2
/// sensors. Such previews are only used if nothing else is available.
const MAX_ASPECT_DEVIATION: f64 = 0.03;

/// Picks the cheapest preview that is large enough for `size` (longest edge).
///
/// Criteria, in this order:
/// 1. Aspect ratio matches the largest preview (no letterbox bars).
/// 2. Longest edge ≥ `size`, so no upscaling is needed.
/// 3. Among those, the one with the fewest bytes, because entropy decoding
///    cost scales with the compressed size, not the output size.
///
/// If no preview is large enough, the largest one is used.
pub fn select(previews: &[Preview], size: u32) -> Option<&Preview> {
    let largest = previews
        .iter()
        .max_by_key(|p| (u64::from(p.width) * u64::from(p.height), p.len()))?;
    let ref_aspect = largest.aspect();

    let clean =
        |p: &&Preview| ((p.aspect() - ref_aspect) / ref_aspect).abs() <= MAX_ASPECT_DEVIATION;

    previews
        .iter()
        .filter(clean)
        .filter(|p| p.max_side() >= size)
        .min_by_key(|p| p.len())
        .or(Some(largest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(w: u32, h: u32, len: usize) -> Preview {
        Preview {
            range: 0..len,
            width: w,
            height: h,
            orientation: Orientation::Normal,
        }
    }

    #[test]
    fn empty_list_yields_none() {
        assert!(select(&[], 256).is_none());
    }

    #[test]
    fn picks_smallest_sufficient() {
        let v = [p(160, 120, 10), p(1616, 1080, 300), p(7008, 4672, 2000)];
        assert_eq!(select(&v, 256).unwrap().width, 1616);
        assert_eq!(select(&v, 1024).unwrap().width, 1616);
        assert_eq!(select(&v, 2048).unwrap().width, 7008);
    }

    #[test]
    fn skips_letterboxed_thumbnail() {
        // 160x120 is 4:3, the sensor 3:2 → not used even for 128.
        let v = [p(160, 120, 10), p(1616, 1080, 300)];
        assert_eq!(select(&v, 128).unwrap().width, 1616);
    }

    #[test]
    fn uses_small_thumbnail_if_aspect_matches() {
        let v = [p(160, 107, 10), p(1616, 1080, 300)];
        assert_eq!(select(&v, 128).unwrap().width, 160);
    }

    #[test]
    fn falls_back_to_largest() {
        let v = [p(160, 120, 10), p(640, 480, 50)];
        assert_eq!(select(&v, 4096).unwrap().width, 640);
    }

    #[test]
    fn only_letterboxed_available() {
        let v = [p(160, 120, 10)];
        assert_eq!(select(&v, 128).unwrap().width, 160);
    }

    #[test]
    fn portrait_uses_max_side() {
        let v = [p(1080, 1616, 300), p(4672, 7008, 2000)];
        assert_eq!(select(&v, 1500).unwrap().height, 1616);
    }
}
