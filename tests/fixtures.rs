//! Integration tests with real camera files from `tests/files`.
//!
//! Reference values (offsets, lengths, sizes) come from `exiftool` and `exiv2 -pp`.

mod common;

use common::*;
use raw_thumbnailer::orientation::Orientation;
use raw_thumbnailer::{Error, fit, previews, thumbnail_from_bytes};

/// (start, length, width, height), sorted by start.
fn summary(data: &[u8]) -> (&'static str, Vec<(usize, usize, u32, u32)>) {
    let (fmt, list) = previews(data).unwrap();
    let mut v: Vec<_> = list
        .iter()
        .map(|p| (p.range.start, p.len(), p.width, p.height))
        .collect();
    v.sort();
    (fmt.name(), v)
}

#[test]
fn raf_previews_match_exiftool() {
    let data = read(RAF);
    let (fmt, list) = summary(&data);
    assert_eq!(fmt, "RAF");
    // Large JPEG from the RAF header; thumbnail from EXIF IFD1 (exiftool
    // reports the absolute file offset).
    assert_eq!(
        list,
        vec![(148, 4_882_168, 4416, 2944), (4064, 9419, 160, 120)]
    );
}

#[test]
fn arw_previews_match_exiftool() {
    let data = read(ARW);
    let (fmt, list) = summary(&data);
    assert_eq!(fmt, "ARW");
    assert_eq!(
        list,
        vec![
            (44_134, 12_795, 160, 120),       // IFD1 ThumbnailImage
            (192_674, 286_463, 1616, 1080),   // IFD0 PreviewImage
            (479_232, 2_155_652, 7008, 4672), // IFD2 JpgFromRaw
        ]
    );
}

#[test]
fn orientation_is_normal() {
    for f in [RAF, ARW] {
        let data = read(f);
        let (_, list) = previews(&data).unwrap();
        assert!(
            list.iter().all(|p| p.orientation == Orientation::Normal),
            "{f}"
        );
    }
}

#[test]
fn selection_avoids_letterboxed_thumbnail() {
    let data = read(ARW);
    let (_, list) = previews(&data).unwrap();
    let pick = |s| raw_thumbnailer::preview::select(&list, s).unwrap().width;
    assert_eq!(pick(128), 1616);
    assert_eq!(pick(1024), 1616);
    assert_eq!(pick(2048), 7008);

    let data = read(RAF);
    let (_, list) = previews(&data).unwrap();
    assert_eq!(
        raw_thumbnailer::preview::select(&list, 128).unwrap().width,
        4416
    );
}

/// Rough plausibility check: the image is neither empty nor uniform, and the
/// top and bottom rows are not black letterbox bars.
fn assert_plausible(t: &raw_thumbnailer::Thumbnail, ctx: &str) {
    assert_eq!(t.rgb.len(), (t.width * t.height * 3) as usize, "{ctx}");
    let mean = t.rgb.iter().map(|&v| v as u64).sum::<u64>() / t.rgb.len() as u64;
    assert!((20..235).contains(&mean), "{ctx}: mean {mean}");

    let var = t
        .rgb
        .iter()
        .map(|&v| (v as i64 - mean as i64).pow(2))
        .sum::<i64>()
        / t.rgb.len() as i64;
    assert!(var > 100, "{ctx}: variance {var} – image too uniform");

    let row = (t.width * 3) as usize;
    for (name, r) in [
        ("top", &t.rgb[..row]),
        ("bottom", &t.rgb[t.rgb.len() - row..]),
    ] {
        let m = r.iter().map(|&v| v as u32).sum::<u32>() / row as u32;
        assert!(m > 8, "{ctx}: {name} row is black (letterbox?)");
    }
}

#[test]
fn thumbnails_for_all_gnome_sizes() {
    for f in [RAF, ARW] {
        let data = read(f);
        for size in GNOME_SIZES {
            let t = thumbnail_from_bytes(&data, size).unwrap();
            let ctx = format!("{f} @ {size}");
            assert_eq!(t.width.max(t.height), size, "{ctx}");
            assert!(t.width > t.height, "{ctx}: landscape expected");
            // Aspect ratio ≈ 3:2 (previews deviate slightly, e.g. 1616×1080).
            let expected_h = t.width as f64 / 1.5;
            assert!(
                (t.height as f64 - expected_h).abs() <= 1.5,
                "{ctx}: {}x{}",
                t.width,
                t.height
            );
            assert_plausible(&t, &ctx);
        }
    }
}

#[test]
fn tiny_and_odd_sizes() {
    let data = read(ARW);
    for size in [1, 2, 7, 100, 333, 1617] {
        let t = thumbnail_from_bytes(&data, size).unwrap();
        assert_eq!(t.width.max(t.height), size, "size {size}");
        assert!(t.height >= 1);
    }
}

#[test]
fn large_size_uses_full_resolution_preview() {
    let data = read(ARW);
    let t = thumbnail_from_bytes(&data, 4000).unwrap();
    assert_eq!((t.width, t.height), fit(7008, 4672, 4000));
}

#[test]
fn never_upscales() {
    let data = read(RAF);
    let t = thumbnail_from_bytes(&data, raw_thumbnailer::MAX_SIZE).unwrap();
    assert_eq!((t.width, t.height), (4416, 2944));
}

#[test]
fn consistent_across_previews() {
    // Thumbnail from the 1616 preview vs. the 7008 preview: same content.
    let data = read(ARW);
    let small = thumbnail_from_bytes(&data, 64).unwrap();

    // Break the small preview (destroy its SOF) so the large one is used.
    let mut d2 = data.clone();
    d2[192_674 + 2..192_674 + 2000].fill(0);
    let (_, list) = previews(&d2).unwrap();
    assert!(
        list.iter().all(|p| p.width != 1616),
        "broken preview must be discarded"
    );
    let big = thumbnail_from_bytes(&d2, 64).unwrap();

    assert_eq!((small.width, small.height), (big.width, big.height));
    let diff: u64 = small
        .rgb
        .iter()
        .zip(&big.rgb)
        .map(|(a, b)| a.abs_diff(*b) as u64)
        .sum();
    let mean_diff = diff as f64 / small.rgb.len() as f64;
    assert!(mean_diff < 12.0, "mean difference {mean_diff}");
}

#[test]
fn orientation_rotates_output() {
    for (f, base_of) in [
        (ARW, (|_: &[u8]| 0) as fn(&[u8]) -> usize),
        (RAF, raf_exif_base),
    ] {
        let mut data = read(f);
        let base = base_of(&data);
        let normal = thumbnail_from_bytes(&data, 256).unwrap();

        patch_orientation(&mut data, base, 6);
        let (_, list) = previews(&data).unwrap();
        assert!(
            list.iter().all(|p| p.orientation == Orientation::Rotate90),
            "{f}"
        );
        let rot = thumbnail_from_bytes(&data, 256).unwrap();
        assert_eq!(
            (rot.width, rot.height),
            (normal.height, normal.width),
            "{f}"
        );

        // Pixel (0,0) of the rotated image = bottom-left pixel of the original.
        let bl = ((normal.height - 1) * normal.width * 3) as usize;
        assert_eq!(&rot.rgb[..3], &normal.rgb[bl..bl + 3], "{f}");

        patch_orientation(&mut data, base, 3);
        let r180 = thumbnail_from_bytes(&data, 256).unwrap();
        let mut rev: Vec<_> = normal.rgb.chunks(3).rev().flatten().copied().collect();
        rev.truncate(r180.rgb.len());
        assert_eq!(r180.rgb, rev, "{f}: 180° mismatch");
    }
}

#[test]
fn truncated_file_falls_back_to_available_preview() {
    // Truncate after the 1616 preview → JpgFromRaw missing, rest works.
    let data = read(ARW);
    let cut = &data[..479_232 + 1000];
    let (_, list) = previews(cut).unwrap();
    assert_eq!(list.iter().map(|p| p.width).max(), Some(1616));
    assert!(thumbnail_from_bytes(cut, 256).is_ok());
}

#[test]
fn raf_without_exif_thumbnail_still_works() {
    let mut data = read(RAF);
    // Destroy the EXIF identifier in the JPEG.
    let base = raf_exif_base(&data);
    data[base - 6..base].copy_from_slice(b"XXXXXX");
    let (_, list) = previews(&data).unwrap();
    assert_eq!(list.len(), 1);
    assert!(thumbnail_from_bytes(&data, 256).is_ok());
}

#[test]
fn format_by_content_not_extension() {
    let tmp = TempDir::new("ext");
    let p = tmp.join("wrong.ARW");
    std::fs::copy(fixture(RAF), &p).unwrap();
    let data = raw_thumbnailer::load(&p).unwrap();
    assert_eq!(previews(&data).unwrap().0.name(), "RAF");
}

#[test]
fn generate_writes_valid_png() {
    let tmp = TempDir::new("gen");
    for f in [RAF, ARW] {
        let out = tmp.join(&format!("{f}.png"));
        raw_thumbnailer::generate(&fixture(f), &out, 256).unwrap();
        let (w, h, ct, px) = decode_png(&out);
        assert_eq!(w.max(h), 256);
        assert_eq!(ct, png::ColorType::Rgb);
        assert_eq!(px, thumbnail_from_bytes(&read(f), 256).unwrap().rgb);
    }
}

#[test]
fn generate_leaves_no_output_on_error() {
    let tmp = TempDir::new("err");
    let out = tmp.join("out.png");
    let src = tmp.join("broken.ARW");
    std::fs::write(&src, b"II*\0garbage").unwrap();
    assert!(raw_thumbnailer::generate(&src, &out, 256).is_err());
    assert!(!out.exists());

    let missing = tmp.join("missing.RAF");
    assert!(matches!(
        raw_thumbnailer::generate(&missing, &out, 256),
        Err(Error::Io { .. })
    ));
    assert!(!out.exists());
}

#[test]
fn unwritable_output_is_io_error() {
    let r = raw_thumbnailer::generate(&fixture(ARW), "/nonexistent-dir/x.png".as_ref(), 128);
    assert!(matches!(r, Err(Error::Io { .. })));
}
