//! Robustness against corrupt or malicious input: must never panic, only
//! return `Ok` or `Err`.

mod common;

use common::*;
use raw_thumbnailer::{previews, thumbnail_from_bytes};

/// Exercises the parser and the full pipeline (small size to keep it fast).
fn exercise(data: &[u8]) {
    let _ = previews(data);
    let _ = thumbnail_from_bytes(data, 32);
}

#[test]
fn truncation_at_many_points() {
    for f in [RAF, ARW] {
        let data = read(f);
        // Dense in the header area, sparse afterwards.
        let points = (0..512)
            .chain((512..200_000).step_by(997))
            .chain((0..40).map(|i| data.len() * i / 40));
        for cut in points {
            exercise(&data[..cut.min(data.len())]);
        }
    }
}

#[test]
fn random_byte_corruption_in_headers() {
    for (seed, f) in [(1, RAF), (2, ARW)] {
        let orig = read(f);
        // Only the first 300 KB (header, IFDs, EXIF, small previews) – the
        // full pipeline over 100 MB × N iterations would be too slow.
        let head = &orig[..300_000];
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ seed);
        for _ in 0..150 {
            let mut d = head.to_vec();
            for _ in 0..1 + rng.below(16) {
                let range = if rng.below(2) == 0 { 4096 } else { d.len() };
                let i = rng.below(range);
                d[i] = rng.next() as u8;
            }
            exercise(&d);
        }
    }
}

#[test]
fn hostile_raf_headers() {
    let mut d = b"FUJIFILMCCD-RAW 0201FF159506X-S10".to_vec();
    d.resize(0x100, 0);
    for (off, len) in [
        (0u32, 0u32),
        (0x60, 0xffff_ffff),
        (0xffff_fff0, 0x20),
        (0x5c, 0x10),
        (0, 0x100),
    ] {
        d[0x54..0x58].copy_from_slice(&off.to_be_bytes());
        d[0x58..0x5c].copy_from_slice(&len.to_be_bytes());
        exercise(&d);
    }
}

#[test]
fn hostile_tiff_headers() {
    let cases: &[&[u8]] = &[
        b"II*\0",
        b"II*\0\xff\xff\xff\xff",
        b"MM\0*\0\0\0\x08\xff\xff",
        b"II*\0\x08\0\0\0\x01\0\x0f\x01\x02\0\xff\xff\xff\xff\0\0\0\0\0\0\0\0",
    ];
    for c in cases {
        exercise(c);
    }
}

#[test]
fn empty_and_random_data() {
    exercise(b"");
    let mut rng = Rng(42);
    for len in [1, 16, 100, 4096] {
        let d: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        exercise(&d);
    }
}
