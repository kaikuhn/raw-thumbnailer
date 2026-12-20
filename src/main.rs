//! CLI for the GNOME thumbnailer interface:
//! `Exec=raw-thumbnailer %i %o %s` (or `%u` for URIs).

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
Usage: raw-thumbnailer [-s SIZE] INPUT OUTPUT [SIZE]

Creates a PNG thumbnail from the embedded preview of a camera RAW file.

  INPUT     path or file:// URI of the RAW file
  OUTPUT    path of the PNG output file
  SIZE      maximum edge length in pixels (default: 256)

Options:
  -s, --size SIZE   same as SIZE
  -l, --list        list embedded previews (INPUT only)
  -h, --help        show this help
  -V, --version     show version";

struct Args {
    input: PathBuf,
    output: Option<PathBuf>,
    size: u32,
    list: bool,
}

fn parse_size(s: &str) -> Result<u32, String> {
    s.parse().map_err(|_| format!("invalid size: {s}"))
}

/// Converts a `file://` URI into a path (with percent-decoding).
fn uri_to_path(s: &str) -> Result<PathBuf, String> {
    let Some(rest) = s.strip_prefix("file://") else {
        return Ok(PathBuf::from(s));
    };
    // "file://host/path" → only the local host is supported.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return Err(format!("only local file:// URIs are supported: {s}"));
    }
    let b = rest.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%'
            && let (Some(h), Some(l)) = (
                b.get(i + 1).and_then(|&c| hex(c)),
                b.get(i + 2).and_then(|&c| hex(c)),
            )
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Ok(PathBuf::from(std::ffi::OsString::from_vec(out)))
    }
    #[cfg(not(unix))]
    Ok(PathBuf::from(String::from_utf8_lossy(&out).into_owned()))
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut positional = Vec::new();
    let mut size = None;
    let mut list = false;
    let mut it = std::env::args_os().skip(1);

    while let Some(a) = it.next() {
        match a.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(None);
            }
            Some("-V" | "--version") => {
                println!("raw-thumbnailer {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            Some("-l" | "--list") => list = true,
            Some("-s" | "--size") => {
                let v = it.next().ok_or("-s requires a value")?;
                size = Some(parse_size(&v.to_string_lossy())?);
            }
            Some("--") => positional.extend(it.by_ref()),
            Some(s) if s.starts_with('-') && s.len() > 1 => {
                return Err(format!("unknown option: {s}"));
            }
            _ => positional.push(a),
        }
    }

    let mut pos = positional.into_iter();
    let input = pos.next().ok_or("missing INPUT")?;
    let input = match input.to_str() {
        Some(s) => uri_to_path(s)?,
        None => PathBuf::from(input),
    };
    let output = pos.next().map(PathBuf::from);
    if let Some(s) = pos.next() {
        if size.is_some() {
            return Err("SIZE given twice".into());
        }
        size = Some(parse_size(&s.to_string_lossy())?);
    }
    if pos.next().is_some() {
        return Err("too many arguments".into());
    }
    if output.is_none() && !list {
        return Err("missing OUTPUT".into());
    }
    Ok(Some(Args {
        input,
        output,
        size: size.unwrap_or(256),
        list,
    }))
}

fn list(args: &Args) -> raw_thumbnailer::Result<()> {
    let data = raw_thumbnailer::load(&args.input)?;
    let (format, previews) = raw_thumbnailer::previews(&data)?;
    println!("Format: {}", format.name());
    for p in &previews {
        println!(
            "  {:>5}x{:<5} {:>10} bytes @ {:<10} {:?}",
            p.width,
            p.height,
            p.len(),
            p.range.start,
            p.orientation
        );
    }
    if let Some(p) = raw_thumbnailer::preview::select(&previews, args.size) {
        println!("selected for {} px: {}x{}", args.size, p.width, p.height);
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(Some(a)) => a,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("raw-thumbnailer: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };

    let result = if args.list {
        list(&args)
    } else {
        raw_thumbnailer::generate(&args.input, args.output.as_deref().unwrap(), args.size)
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("raw-thumbnailer: {}: {e}", args.input.display());
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_decoding() {
        let ok = |s| uri_to_path(s).unwrap();
        assert_eq!(ok("/a/b.ARW"), PathBuf::from("/a/b.ARW"));
        assert_eq!(ok("file:///a/b%20c.RAF"), PathBuf::from("/a/b c.RAF"));
        assert_eq!(ok("file://localhost/x%C3%A4.ARW"), PathBuf::from("/xä.ARW"));
        assert_eq!(ok("file:///100%"), PathBuf::from("/100%"));
        assert!(uri_to_path("file://server/share/x.ARW").is_err());
    }
}
