#![allow(dead_code)]

use std::path::PathBuf;

pub const RAF: &str = "DSCF8243.RAF";
pub const ARW: &str = "KAI02439.ARW";

/// Nautilus sizes: normal, large, x-large, xx-large.
pub const GNOME_SIZES: [u32; 4] = [128, 256, 512, 1024];

pub fn fixture(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/files")
        .join(name);
    assert!(p.exists(), "test image missing: {}", p.display());
    p
}

pub fn read(name: &str) -> Vec<u8> {
    std::fs::read(fixture(name)).unwrap()
}

/// Unique temporary directory under target/, removed on drop.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Reads a PNG and returns `(width, height, color type, pixels)`.
pub fn decode_png(path: &std::path::Path) -> (u32, u32, png::ColorType, Vec<u8>) {
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut r = dec.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    (info.width, info.height, info.color_type, buf)
}

/// Sets the Orientation tag (0x0112) in IFD0 of the TIFF header at `base`.
pub fn patch_orientation(data: &mut [u8], base: usize, value: u16) {
    let le = &data[base..base + 2] == b"II";
    let u16_at = |d: &[u8], p: usize| {
        let b = [d[p], d[p + 1]];
        if le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        }
    };
    let u32_at = |d: &[u8], p: usize| {
        let b = [d[p], d[p + 1], d[p + 2], d[p + 3]];
        if le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        }
    };
    let ifd0 = base + u32_at(data, base + 4) as usize;
    let n = u16_at(data, ifd0) as usize;
    for i in 0..n {
        let e = ifd0 + 2 + i * 12;
        if u16_at(data, e) == 0x0112 {
            let v = if le {
                value.to_le_bytes()
            } else {
                value.to_be_bytes()
            };
            data[e + 8..e + 10].copy_from_slice(&v);
            return;
        }
    }
    panic!("no Orientation tag in IFD0");
}

/// Position of the EXIF TIFF header in the embedded RAF JPEG.
pub fn raf_exif_base(data: &[u8]) -> usize {
    let off = u32::from_be_bytes(data[0x54..0x58].try_into().unwrap()) as usize;
    off + raw_thumbnailer::jpeg::exif_tiff_offset(&data[off..]).unwrap()
}

/// Simple deterministic PRNG (xorshift64) for reproducible tests.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}
