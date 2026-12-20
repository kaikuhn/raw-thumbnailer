//! EXIF orientation (tag 0x0112) and how to apply it to RGB buffers.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Orientation {
    #[default]
    Normal = 1,
    FlipH = 2,
    Rotate180 = 3,
    FlipV = 4,
    Transpose = 5,
    Rotate90 = 6,
    Transverse = 7,
    Rotate270 = 8,
}

impl Orientation {
    /// Invalid values are treated as `Normal`.
    pub fn from_exif(v: u32) -> Self {
        match v {
            2 => Self::FlipH,
            3 => Self::Rotate180,
            4 => Self::FlipV,
            5 => Self::Transpose,
            6 => Self::Rotate90,
            7 => Self::Transverse,
            8 => Self::Rotate270,
            _ => Self::Normal,
        }
    }

    /// Does this orientation swap width and height?
    pub fn swaps_dimensions(self) -> bool {
        matches!(
            self,
            Self::Transpose | Self::Rotate90 | Self::Transverse | Self::Rotate270
        )
    }

    /// Applies the orientation to an RGB8 image. Returns `(buffer, width, height)`.
    pub fn apply(self, src: Vec<u8>, w: u32, h: u32) -> (Vec<u8>, u32, u32) {
        if self == Self::Normal {
            return (src, w, h);
        }
        let (w, h) = (w as usize, h as usize);
        let (dw, dh) = if self.swaps_dimensions() {
            (h, w)
        } else {
            (w, h)
        };
        let mut dst = vec![0u8; src.len()];

        for y in 0..h {
            let row = &src[y * w * 3..(y + 1) * w * 3];
            for x in 0..w {
                // Destination coordinate of source pixel (x, y).
                let (dx, dy) = match self {
                    Self::Normal => (x, y),
                    Self::FlipH => (w - 1 - x, y),
                    Self::Rotate180 => (w - 1 - x, h - 1 - y),
                    Self::FlipV => (x, h - 1 - y),
                    Self::Transpose => (y, x),
                    Self::Rotate90 => (h - 1 - y, x),
                    Self::Transverse => (h - 1 - y, w - 1 - x),
                    Self::Rotate270 => (y, w - 1 - x),
                };
                let d = (dy * dw + dx) * 3;
                dst[d..d + 3].copy_from_slice(&row[x * 3..x * 3 + 3]);
            }
        }
        (dst, dw as u32, dh as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 3×2 image, each pixel stores its index in the first channel.
    ///   0 1 2
    ///   3 4 5
    fn img() -> Vec<u8> {
        (0..6u8).flat_map(|i| [i, 0, 0]).collect()
    }

    fn firsts(v: &[u8]) -> Vec<u8> {
        v.chunks(3).map(|c| c[0]).collect()
    }

    fn run(o: Orientation) -> (Vec<u8>, u32, u32) {
        let (b, w, h) = o.apply(img(), 3, 2);
        (firsts(&b), w, h)
    }

    #[test]
    fn all_orientations() {
        assert_eq!(run(Orientation::Normal), (vec![0, 1, 2, 3, 4, 5], 3, 2));
        assert_eq!(run(Orientation::FlipH), (vec![2, 1, 0, 5, 4, 3], 3, 2));
        assert_eq!(run(Orientation::Rotate180), (vec![5, 4, 3, 2, 1, 0], 3, 2));
        assert_eq!(run(Orientation::FlipV), (vec![3, 4, 5, 0, 1, 2], 3, 2));
        // Transpose: mirrored along the main diagonal.
        assert_eq!(run(Orientation::Transpose), (vec![0, 3, 1, 4, 2, 5], 2, 3));
        // 90° clockwise.
        assert_eq!(run(Orientation::Rotate90), (vec![3, 0, 4, 1, 5, 2], 2, 3));
        assert_eq!(run(Orientation::Transverse), (vec![5, 2, 4, 1, 3, 0], 2, 3));
        // 90° counter-clockwise.
        assert_eq!(run(Orientation::Rotate270), (vec![2, 5, 1, 4, 0, 3], 2, 3));
    }

    #[test]
    fn from_exif_values() {
        assert_eq!(Orientation::from_exif(6), Orientation::Rotate90);
        assert_eq!(Orientation::from_exif(0), Orientation::Normal);
        assert_eq!(Orientation::from_exif(99), Orientation::Normal);
    }
}
