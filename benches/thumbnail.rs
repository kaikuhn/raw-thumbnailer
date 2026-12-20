//! `cargo bench` – measures parsing and full thumbnail generation.

use std::path::PathBuf;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};

const FILES: [&str; 2] = ["DSCF8243.RAF", "KAI02439.ARW"];

fn load(name: &str) -> raw_thumbnailer::FileData {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/files")
        .join(name);
    raw_thumbnailer::load(&p).unwrap()
}

fn bench(c: &mut Criterion) {
    let mut g = c.benchmark_group("previews");
    for f in FILES {
        let data = load(f);
        g.bench_function(f, |b| b.iter(|| raw_thumbnailer::previews(&data).unwrap()));
    }
    g.finish();

    let mut g = c.benchmark_group("thumbnail");
    g.sample_size(20);
    for f in FILES {
        let data = load(f);
        for size in [128, 256, 512, 1024] {
            g.bench_with_input(BenchmarkId::new(f, size), &size, |b, &s| {
                b.iter(|| raw_thumbnailer::thumbnail_from_bytes(&data, s).unwrap())
            });
        }
    }
    g.finish();

    let mut g = c.benchmark_group("end_to_end");
    g.sample_size(20);
    let out = std::env::temp_dir().join("raw-thumbnailer-bench.png");
    for f in FILES {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/files")
            .join(f);
        g.bench_function(f, |b| {
            b.iter(|| raw_thumbnailer::generate(&p, &out, 256).unwrap())
        });
    }
    g.finish();
    let _ = std::fs::remove_file(out);
}

criterion_group!(benches, bench);
criterion_main!(benches);
