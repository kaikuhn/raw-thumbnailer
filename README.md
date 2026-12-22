# raw-thumbnailer

[![CI](https://github.com/kaikuhn/raw-thumbnailer/actions/workflows/ci.yml/badge.svg)](https://github.com/kaikuhn/raw-thumbnailer/actions/workflows/ci.yml)
[![codecov](https://codecov.io/gh/kaikuhn/raw-thumbnailer/graph/badge.svg)](https://codecov.io/gh/kaikuhn/raw-thumbnailer)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A fast thumbnailer for camera RAW files in Nautilus/GNOME, written in Rust.
Currently supports **Fujifilm RAF** and **Sony ARW**.

> **Note:** This project was developed with the help of AI (Claude by Anthropic).
> The code was reviewed and tested, but please keep this in mind and report any
> issues you find.

Instead of developing the RAW data, it uses the JPEG preview embedded by the camera:

1. Open the file via `mmap`, so only the pages needed are read.
2. Detect the format from the file contents and list all embedded JPEGs.
3. Pick the *smallest* preview that is large enough for the requested size.
   160×120 EXIF thumbnails with black letterbox bars are skipped.
4. Decode the JPEG with IDCT scaling (1/2, 1/4, 1/8).
5. Resize to the target size with SIMD (`fast_image_resize`, Lanczos3) and apply the EXIF orientation.
6. Write a PNG with fast compression.

| File                            | 128 px | 256 px | 512 px | 1024 px |
|---------------------------------|-------:|-------:|-------:|--------:|
| RAF (X-S10, 4.8 MB preview)     |  51 ms |  51 ms |  52 ms |   56 ms |
| ARW (ILCE-7M4, 7040×4688)       |   4 ms |   4 ms |   5 ms |   12 ms |

Measured with `cargo bench`. RAF files only contain a full-size preview, so its
entropy decoding dominates the runtime.

## Installation

Prebuilt binaries are available for `x86_64` and `aarch64` Linux and need
glibc 2.35 or newer (any current distribution).

### Quick install

```sh
curl -fsSL https://raw.githubusercontent.com/kaikuhn/raw-thumbnailer/main/dist/get.sh | sh
```

The [script](dist/get.sh) downloads the latest release for your architecture into a
temporary directory, verifies its checksum and runs the bundled `install.sh`
(asking for `sudo`). `VERSION=v0.1.0` installs a specific release, `PREFIX=/usr`
changes the location, e.g. `curl -fsSL … | PREFIX=/usr sh`.

Then regenerate existing thumbnails:

```sh
rm -rf ~/.cache/thumbnails/* && nautilus -q
```

To uninstall:

```sh
sudo rm /usr/local/bin/raw-thumbnailer /usr/local/share/thumbnailers/raw-thumbnailer.thumbnailer
```

### Manual install

Download the archive for your architecture from the [Releases](../../releases) page:

```sh
tar xzf raw-thumbnailer-v*-x86_64-linux.tar.gz
cd raw-thumbnailer-v*-x86_64-linux
sudo ./install.sh                 # → /usr/local/bin + /usr/local/share/thumbnailers
rm -rf ~/.cache/thumbnails/* && nautilus -q
```

`sudo PREFIX=/usr ./install.sh` installs elsewhere, `sudo ./install.sh --uninstall`
removes it again. The script warns if another thumbnailer already handles the same
file types.

Optionally verify the download: `sha256sum -c raw-thumbnailer-*.tar.gz.sha256`.

## Building from source

Requires Rust 1.88 or newer.

```sh
make                    # cargo build --release
sudo make install       # → /usr/local/bin + /usr/local/share/thumbnailers
make clean-cache        # delete cached/failed thumbnails and quit Nautilus
```

Paths can be changed with `PREFIX`, `BINDIR`, `DATADIR` and `DESTDIR`.

If another `.thumbnailer` file in `/usr/share/thumbnailers` or
`/usr/local/share/thumbnailers` already handles `image/x-fuji-raf` or
`image/x-sony-arw`, remove it. Otherwise it is undefined which thumbnailer is used.

## Usage

```sh
raw-thumbnailer INPUT OUTPUT [SIZE]       # how Nautilus calls it: %i %o %s
raw-thumbnailer -s 512 photo.RAF out.png
raw-thumbnailer --list photo.ARW          # list embedded previews
```

`INPUT` may also be a `file://` URI. Exit codes: `0` success, `1` processing error
(no output file is left behind), `2` invalid arguments.

As a library:

```rust
raw_thumbnailer::generate("photo.ARW".as_ref(), "thumb.png".as_ref(), 256)?;

let data = raw_thumbnailer::load(path)?;
let thumb = raw_thumbnailer::thumbnail_from_bytes(&data, 256)?; // RGB8 buffer
```

## Adding a format

1. Create `src/formats/<name>.rs` and implement `RawFormat`
   (`name`, `mime_types`, `detect`, `previews`).
2. Declare the module in `src/formats/mod.rs` and add it to `FORMATS`.
3. Add the MIME type to `data/raw-thumbnailer.thumbnailer.in`.
4. Put a sample file in `tests/files/` and extend `tests/fixtures.rs`.

TIFF-based formats (NEF, DNG, PEF, ORF, …) need very little code, because
`tiff::scan` already handles IFD chains, SubIFDs, `JPEGInterchangeFormat` and JPEG
strips. Example:

```rust
pub struct Nef;

impl RawFormat for Nef {
    fn name(&self) -> &'static str { "NEF" }
    fn mime_types(&self) -> &'static [&'static str] { &["image/x-nikon-nef"] }
    fn detect(&self, data: &[u8]) -> bool {
        tiff::scan(data, 0).and_then(|i| i.make).is_some_and(|m| m.starts_with("NIKON"))
    }
    fn previews(&self, data: &[u8]) -> Result<Vec<Preview>> {
        let info = tiff::scan(data, 0).ok_or(Error::Malformed { format: "NEF", reason: "no TIFF header" })?;
        Ok(info.jpegs.into_iter().filter_map(|r| make_preview(data, r, info.orientation)).collect())
    }
}
```

## Tests

```sh
cargo test        # unit and integration tests
cargo bench       # Criterion benchmarks
make lint         # rustfmt + clippy -D warnings
make coverage     # HTML coverage report in the browser (needs cargo-llvm-cov)
```

CI uploads coverage to [Codecov](https://codecov.io/gh/kaikuhn/raw-thumbnailer),
which shows uncovered lines per file.

| Location               | Covers |
|------------------------|--------|
| `src/*` (`#[cfg(test)]`) | TIFF parser on synthetic files (LE/BE, cycles, out-of-bounds, truncation), JPEG headers, all 8 orientations, preview selection, PNG round trip |
| `tests/fixtures.rs`    | Real camera files: offsets and sizes checked against exiftool, all GNOME sizes, image plausibility, orientation via byte patching, fallback on broken or truncated previews |
| `tests/robustness.rs`  | Truncation at hundreds of positions, random byte corruption, hostile RAF/TIFF headers – must never panic |
| `tests/cli.rs`         | Invocation as done by Nautilus, `-s`, `file://` URIs with special characters, `--list`, exit codes, no output on error |
| `benches/thumbnail.rs` | Parsing, thumbnail per size, end-to-end including file I/O |

Sample files live in `tests/files/`.

## Releasing

1. Bump `version` in `Cargo.toml` and commit.
2. `git tag v0.2.0 && git push origin v0.2.0`

The [release workflow](.github/workflows/release.yml) tests and builds both
architectures and publishes a GitHub release with the archives and checksums.

## License

[MIT](LICENSE)
