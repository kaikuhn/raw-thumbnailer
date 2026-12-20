//! Tests the binary the way Nautilus invokes it: `raw-thumbnailer %i %o %s`.

mod common;

use std::process::{Command, Output};

use common::*;

fn run(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_raw-thumbnailer"))
        .args(args)
        .output()
        .unwrap()
}

macro_rules! args {
    ($($a:expr),* $(,)?) => { &[$(std::ffi::OsStr::new(&$a)),*] as &[&std::ffi::OsStr] };
}

#[test]
fn gnome_invocation() {
    let tmp = TempDir::new("cli");
    for f in [RAF, ARW] {
        for size in GNOME_SIZES {
            let out = tmp.join(&format!("{f}-{size}.png"));
            let o = run(args![fixture(f), out, size.to_string()]);
            assert!(
                o.status.success(),
                "{f} {size}: {}",
                String::from_utf8_lossy(&o.stderr)
            );
            assert!(o.stdout.is_empty() && o.stderr.is_empty());
            let (w, h, _, _) = decode_png(&out);
            assert_eq!(w.max(h), size);
        }
    }
}

#[test]
fn size_option_and_default() {
    let tmp = TempDir::new("cli");
    let out = tmp.join("a.png");
    assert!(run(args![fixture(ARW), out, "-s", "100"]).status.success());
    assert_eq!(decode_png(&out).0, 100);
    assert!(run(args![fixture(ARW), out]).status.success());
    assert_eq!(decode_png(&out).0, 256);
}

#[test]
fn file_uri_input() {
    let tmp = TempDir::new("cli uri ä");
    let src = tmp.join("with spaces.ARW");
    std::fs::copy(fixture(ARW), &src).unwrap();
    let uri = format!(
        "file://{}",
        src.to_str()
            .unwrap()
            .replace('%', "%25")
            .replace(' ', "%20")
            .replace('ä', "%C3%A4")
    );
    let out = tmp.join("u.png");
    let o = run(args![uri, out, "128"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(out.exists());
}

#[test]
fn list_mode() {
    let o = run(args!["--list", fixture(ARW)]);
    assert!(o.status.success());
    let s = String::from_utf8(o.stdout).unwrap();
    assert!(s.contains("Format: ARW"));
    assert!(s.contains("1616x1080"));
    assert!(s.contains("7008x4672"));
}

#[test]
fn help_and_version() {
    let o = run(args!["--help"]);
    assert!(o.status.success());
    assert!(String::from_utf8_lossy(&o.stdout).contains("Usage"));
    let o = run(args!["-V"]);
    assert!(String::from_utf8_lossy(&o.stdout).contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn usage_errors_exit_2() {
    for a in [
        args![],
        args!["input-only"],
        args!["a", "b", "notanumber"],
        args!["a", "b", "1", "2"],
        args!["--bogus", "a", "b"],
        args!["-s"],
        args!["a", "b", "-s", "1", "2"],
    ] {
        let o = run(a);
        assert_eq!(o.status.code(), Some(2), "{a:?}");
    }
}

#[test]
fn runtime_errors_exit_1_without_output() {
    let tmp = TempDir::new("cli");
    let out = tmp.join("o.png");
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    for (input, size) in [("/does/not/exist.ARW", "128"), (manifest, "128")] {
        let o = run(args![input, out, size]);
        assert_eq!(o.status.code(), Some(1), "{input}");
        assert!(!o.stderr.is_empty());
        assert!(!out.exists());
    }
    let o = run(args![fixture(ARW), out, "0"]);
    assert_eq!(o.status.code(), Some(1));
}
