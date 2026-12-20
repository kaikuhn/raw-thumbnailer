//! Minimal, robust TIFF/EXIF IFD reader.
//!
//! Many RAW formats (ARW, NEF, DNG, CR2, PEF, …) are TIFF containers. This
//! reader only collects what thumbnails need: embedded JPEG streams,
//! orientation and manufacturer. All accesses are bounds-checked and guarded
//! against IFD cycles, since input files are untrusted.

use std::ops::Range;

use crate::orientation::Orientation;

const TAG_COMPRESSION: u16 = 0x0103;
const TAG_MAKE: u16 = 0x010f;
const TAG_STRIP_OFFSETS: u16 = 0x0111;
const TAG_ORIENTATION: u16 = 0x0112;
const TAG_STRIP_BYTE_COUNTS: u16 = 0x0117;
const TAG_SUB_IFDS: u16 = 0x014a;
const TAG_JPEG_OFFSET: u16 = 0x0201;
const TAG_JPEG_LENGTH: u16 = 0x0202;

const TYPE_SHORT: u16 = 3;
const TYPE_LONG: u16 = 4;
const TYPE_IFD: u16 = 13;

/// Upper limits against crafted files.
const MAX_IFDS: usize = 64;
const MAX_ENTRIES: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endian {
    Little,
    Big,
}

/// Detects a TIFF header (`II*\0` / `MM\0*`).
pub fn endian(header: &[u8]) -> Option<Endian> {
    match header.get(..4)? {
        [b'I', b'I', 0x2a, 0x00] => Some(Endian::Little),
        [b'M', b'M', 0x00, 0x2a] => Some(Endian::Big),
        _ => None,
    }
}

/// Result of a TIFF scan. All ranges are absolute within the whole file.
#[derive(Debug, Default, Clone)]
pub struct TiffInfo {
    pub make: Option<String>,
    /// Orientation from IFD0.
    pub orientation: Orientation,
    /// Candidates for embedded JPEGs (guaranteed to start with `FF D8`).
    pub jpegs: Vec<Range<usize>>,
}

struct Reader<'a> {
    file: &'a [u8],
    /// Absolute position of the TIFF header; IFD offsets are relative to it.
    base: usize,
    endian: Endian,
}

#[derive(Clone, Copy)]
struct Entry {
    tag: u16,
    typ: u16,
    count: u32,
    /// Position of the 4-byte value/offset field (absolute).
    value_pos: usize,
}

impl<'a> Reader<'a> {
    fn u16_at(&self, pos: usize) -> Option<u16> {
        let b: [u8; 2] = self.file.get(pos..pos.checked_add(2)?)?.try_into().ok()?;
        Some(match self.endian {
            Endian::Little => u16::from_le_bytes(b),
            Endian::Big => u16::from_be_bytes(b),
        })
    }

    fn u32_at(&self, pos: usize) -> Option<u32> {
        let b: [u8; 4] = self.file.get(pos..pos.checked_add(4)?)?.try_into().ok()?;
        Some(match self.endian {
            Endian::Little => u32::from_le_bytes(b),
            Endian::Big => u32::from_be_bytes(b),
        })
    }

    /// TIFF-relative offset → absolute file position.
    fn abs(&self, rel: u32) -> Option<usize> {
        self.base.checked_add(rel as usize)
    }

    /// Absolute position of an entry's data.
    fn data_pos(&self, e: &Entry, elem_size: usize) -> Option<usize> {
        let total = elem_size.checked_mul(e.count as usize)?;
        if total <= 4 {
            Some(e.value_pos)
        } else {
            self.abs(self.u32_at(e.value_pos)?)
        }
    }

    /// `i`-th value of a SHORT/LONG/IFD entry.
    fn value(&self, e: &Entry, i: u32) -> Option<u32> {
        if i >= e.count {
            return None;
        }
        match e.typ {
            TYPE_SHORT => {
                let p = self.data_pos(e, 2)? + 2 * i as usize;
                self.u16_at(p).map(u32::from)
            }
            TYPE_LONG | TYPE_IFD => {
                let p = self.data_pos(e, 4)? + 4 * i as usize;
                self.u32_at(p)
            }
            _ => None,
        }
    }

    fn ascii(&self, e: &Entry) -> Option<String> {
        let start = self.data_pos(e, 1)?;
        let bytes = self.file.get(start..start.checked_add(e.count as usize)?)?;
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        Some(String::from_utf8_lossy(&bytes[..end]).trim().to_owned())
    }

    /// Reads the entries of an IFD and the offset of the next IFD.
    fn ifd(&self, rel: u32) -> Option<(Vec<Entry>, u32)> {
        let pos = self.abs(rel)?;
        let n = self.u16_at(pos)? as usize;
        if n == 0 || n > MAX_ENTRIES {
            return None;
        }
        let entries = (0..n)
            .map(|i| {
                let p = pos + 2 + i * 12;
                Some(Entry {
                    tag: self.u16_at(p)?,
                    typ: self.u16_at(p + 2)?,
                    count: self.u32_at(p + 4)?,
                    value_pos: p + 8,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let next = self.u32_at(pos + 2 + n * 12).unwrap_or(0);
        Some((entries, next))
    }

    fn push_jpeg(&self, out: &mut Vec<Range<usize>>, rel_off: u32, len: u32) {
        let Some(start) = self.abs(rel_off) else {
            return;
        };
        let Some(end) = start.checked_add(len as usize) else {
            return;
        };
        if len < 4 || end > self.file.len() || self.file[start..start + 2] != [0xff, 0xd8] {
            return;
        }
        if !out.iter().any(|r| r.start == start) {
            out.push(start..end);
        }
    }
}

/// Scans a TIFF container whose header is located at `base` in `file`.
///
/// Walks the IFD chain starting at IFD0 as well as all SubIFDs. Returns
/// `None` if there is no valid TIFF header at `base`.
pub fn scan(file: &[u8], base: usize) -> Option<TiffInfo> {
    let endian = endian(file.get(base..)?)?;
    let r = Reader { file, base, endian };
    let ifd0 = r.u32_at(base + 4)?;

    let mut info = TiffInfo::default();
    let mut queue = vec![(ifd0, true)];
    let mut visited = Vec::new();

    while let Some((off, is_ifd0)) = queue.pop() {
        if off == 0 || visited.contains(&off) || visited.len() >= MAX_IFDS {
            continue;
        }
        visited.push(off);
        let Some((entries, next)) = r.ifd(off) else {
            continue;
        };

        let find = |tag| entries.iter().find(|e| e.tag == tag);
        let val = |tag| find(tag).and_then(|e| r.value(e, 0));

        if is_ifd0 {
            info.make = find(TAG_MAKE).and_then(|e| r.ascii(e));
            if let Some(o) = val(TAG_ORIENTATION) {
                info.orientation = Orientation::from_exif(o);
            }
        }

        // JPEGInterchangeFormat / -Length (e.g. Sony preview, EXIF thumbnail).
        if let (Some(o), Some(l)) = (val(TAG_JPEG_OFFSET), val(TAG_JPEG_LENGTH)) {
            r.push_jpeg(&mut info.jpegs, o, l);
        }

        // JPEG-compressed image in exactly one strip.
        if matches!(val(TAG_COMPRESSION), Some(6 | 7))
            && let (Some(so), Some(sc)) = (find(TAG_STRIP_OFFSETS), find(TAG_STRIP_BYTE_COUNTS))
            && so.count == 1
            && sc.count == 1
            && let (Some(o), Some(l)) = (r.value(so, 0), r.value(sc, 0))
        {
            r.push_jpeg(&mut info.jpegs, o, l);
        }

        if let Some(e) = find(TAG_SUB_IFDS) {
            for i in 0..e.count.min(MAX_IFDS as u32) {
                if let Some(sub) = r.value(e, i) {
                    queue.push((sub, false));
                }
            }
        }

        // Next IFD in the chain (IFD1, IFD2, …) — not IFD0.
        queue.push((next, false));
    }

    Some(info)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Builds a little-endian TIFF structure for tests.
    pub struct TiffBuilder {
        pub buf: Vec<u8>,
    }

    impl TiffBuilder {
        pub fn new() -> Self {
            Self {
                buf: b"II\x2a\x00\0\0\0\0".to_vec(),
            }
        }

        /// Appends an IFD; `entries` = (tag, type, count, value). Returns its offset.
        pub fn ifd(&mut self, entries: &[(u16, u16, u32, u32)], next: u32) -> u32 {
            let off = self.buf.len() as u32;
            self.buf.extend((entries.len() as u16).to_le_bytes());
            for &(tag, typ, count, val) in entries {
                self.buf.extend(tag.to_le_bytes());
                self.buf.extend(typ.to_le_bytes());
                self.buf.extend(count.to_le_bytes());
                self.buf.extend(val.to_le_bytes());
            }
            self.buf.extend(next.to_le_bytes());
            off
        }

        pub fn set_ifd0(&mut self, off: u32) {
            self.buf[4..8].copy_from_slice(&off.to_le_bytes());
        }

        pub fn append(&mut self, data: &[u8]) -> u32 {
            let off = self.buf.len() as u32;
            self.buf.extend_from_slice(data);
            off
        }
    }

    const FAKE_JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xd9, 0, 0];

    #[test]
    fn rejects_non_tiff() {
        assert!(scan(b"hello world", 0).is_none());
        assert!(scan(b"", 0).is_none());
        assert!(scan(b"II*\0", 10).is_none());
    }

    #[test]
    fn endian_detection() {
        assert_eq!(endian(b"II\x2a\x00"), Some(Endian::Little));
        assert_eq!(endian(b"MM\x00\x2a"), Some(Endian::Big));
        assert_eq!(endian(b"MM\x2a\x00"), None);
    }

    #[test]
    fn collects_jpeg_and_orientation() {
        let mut t = TiffBuilder::new();
        let jpg = t.append(FAKE_JPEG);
        let make = t.append(b"SONY\0");
        let ifd0 = t.ifd(
            &[
                (TAG_MAKE, 2, 5, make),
                (TAG_ORIENTATION, TYPE_SHORT, 1, 6),
                (TAG_JPEG_OFFSET, TYPE_LONG, 1, jpg),
                (TAG_JPEG_LENGTH, TYPE_LONG, 1, FAKE_JPEG.len() as u32),
            ],
            0,
        );
        t.set_ifd0(ifd0);
        let info = scan(&t.buf, 0).unwrap();
        assert_eq!(info.make.as_deref(), Some("SONY"));
        assert_eq!(info.orientation, Orientation::Rotate90);
        assert_eq!(
            info.jpegs,
            vec![jpg as usize..jpg as usize + FAKE_JPEG.len()]
        );
    }

    #[test]
    fn follows_chain_subifds_and_strips() {
        let mut t = TiffBuilder::new();
        let j1 = t.append(FAKE_JPEG);
        let j2 = t.append(FAKE_JPEG);
        let j3 = t.append(FAKE_JPEG);
        let len = FAKE_JPEG.len() as u32;
        let sub = t.ifd(
            &[
                (TAG_COMPRESSION, TYPE_SHORT, 1, 7),
                (TAG_STRIP_OFFSETS, TYPE_LONG, 1, j3),
                (TAG_STRIP_BYTE_COUNTS, TYPE_LONG, 1, len),
            ],
            0,
        );
        let ifd1 = t.ifd(
            &[
                (TAG_JPEG_OFFSET, TYPE_LONG, 1, j2),
                (TAG_JPEG_LENGTH, TYPE_LONG, 1, len),
            ],
            0,
        );
        let ifd0 = t.ifd(
            &[
                (TAG_SUB_IFDS, TYPE_LONG, 1, sub),
                (TAG_JPEG_OFFSET, TYPE_LONG, 1, j1),
                (TAG_JPEG_LENGTH, TYPE_LONG, 1, len),
            ],
            ifd1,
        );
        t.set_ifd0(ifd0);
        let mut starts: Vec<_> = scan(&t.buf, 0)
            .unwrap()
            .jpegs
            .iter()
            .map(|r| r.start as u32)
            .collect();
        starts.sort();
        assert_eq!(starts, vec![j1, j2, j3]);
    }

    #[test]
    fn uncompressed_strip_is_ignored() {
        let mut t = TiffBuilder::new();
        let j = t.append(FAKE_JPEG);
        let ifd0 = t.ifd(
            &[
                (TAG_COMPRESSION, TYPE_SHORT, 1, 1),
                (TAG_STRIP_OFFSETS, TYPE_LONG, 1, j),
                (TAG_STRIP_BYTE_COUNTS, TYPE_LONG, 1, FAKE_JPEG.len() as u32),
            ],
            0,
        );
        t.set_ifd0(ifd0);
        assert!(scan(&t.buf, 0).unwrap().jpegs.is_empty());
    }

    #[test]
    fn survives_cycles() {
        let mut t = TiffBuilder::new();
        // IFD points to itself as next IFD and as SubIFD.
        let off = t.buf.len() as u32;
        t.ifd(&[(TAG_SUB_IFDS, TYPE_LONG, 1, off)], off);
        t.set_ifd0(off);
        assert!(scan(&t.buf, 0).unwrap().jpegs.is_empty());
    }

    #[test]
    fn rejects_out_of_bounds_and_non_jpeg() {
        let mut t = TiffBuilder::new();
        let not_jpeg = t.append(&[1, 2, 3, 4, 5, 6]);
        let ifd1 = t.ifd(
            &[
                (TAG_JPEG_OFFSET, TYPE_LONG, 1, not_jpeg),
                (TAG_JPEG_LENGTH, TYPE_LONG, 1, 6),
            ],
            0,
        );
        let ifd0 = t.ifd(
            &[
                (TAG_JPEG_OFFSET, TYPE_LONG, 1, 0xffff_fff0),
                (TAG_JPEG_LENGTH, TYPE_LONG, 1, 0xffff),
            ],
            ifd1,
        );
        t.set_ifd0(ifd0);
        assert!(scan(&t.buf, 0).unwrap().jpegs.is_empty());
    }

    #[test]
    fn truncated_ifd_does_not_panic() {
        let mut t = TiffBuilder::new();
        let ifd0 = t.ifd(&[(TAG_ORIENTATION, TYPE_SHORT, 1, 3)], 0);
        t.set_ifd0(ifd0);
        for cut in 0..t.buf.len() {
            let _ = scan(&t.buf[..cut], 0);
        }
    }

    #[test]
    fn big_endian() {
        // MM, IFD0 at 8, one entry Orientation=8.
        let mut b = b"MM\x00\x2a\x00\x00\x00\x08".to_vec();
        b.extend([0, 1]);
        b.extend(TAG_ORIENTATION.to_be_bytes());
        b.extend(TYPE_SHORT.to_be_bytes());
        b.extend(1u32.to_be_bytes());
        b.extend([0, 8, 0, 0]);
        b.extend(0u32.to_be_bytes());
        assert_eq!(scan(&b, 0).unwrap().orientation, Orientation::Rotate270);
    }

    #[test]
    fn nonzero_base() {
        let mut t = TiffBuilder::new();
        let ifd0 = t.ifd(&[(TAG_ORIENTATION, TYPE_SHORT, 1, 3)], 0);
        t.set_ifd0(ifd0);
        let mut file = vec![0xaa; 100];
        file.extend(&t.buf);
        assert_eq!(
            scan(&file, 100).unwrap().orientation,
            Orientation::Rotate180
        );
    }
}
