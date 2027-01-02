//! #3290: `.ame` parser & validator regression benchmarks.
//!
//! Covers small, medium, and large single-file apps plus a multi-file app so
//! parser/lowering regressions surface before they reach the frame budget.

use ame_ui::lang::{compile, compile_with_sources};
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};

fn single_file_source(rows: usize) -> String {
    let mut source = String::from(
        "app Bench {\n  window { title: \"Bench\" size: 800, 600 min_size: 320, 240 }\n  view {\n    VStack(spacing: 4) {\n",
    );
    for index in 0..rows {
        source.push_str(&format!(
            "      Text(\"row {index} some representative interface copy\")\n"
        ));
    }
    source.push_str("    }\n  }\n}\n");
    source
}

const MULTI_ROOT: &str = "import \"rows.ame\";\napp MultiBench {\n  window { title: \"Multi\" size: 320, 240 min_size: 200, 160 }\n  view { ImportedRows() }\n}\n";

fn multi_file_module(rows: usize) -> String {
    let mut module = String::from("component ImportedRows() {\n  VStack(spacing: 4) {\n");
    for index in 0..rows {
        module.push_str(&format!("    Text(\"imported row {index}\")\n"));
    }
    module.push_str("  }\n}\n");
    module
}

fn bench_parse(c: &mut Criterion) {
    let mut group = c.benchmark_group("parser");
    for (name, rows) in [("small", 8usize), ("medium", 120), ("large", 900)] {
        let source = single_file_source(rows);
        group.throughput(Throughput::Bytes(source.len() as u64));
        group.bench_with_input(
            BenchmarkId::new("single_file", name),
            &source,
            |b, source| {
                b.iter(|| compile("bench.ame", source).expect("benchmark source compiles"));
            },
        );
    }
    let module = multi_file_module(200);
    group.throughput(Throughput::Bytes((MULTI_ROOT.len() + module.len()) as u64));
    group.bench_function("multi_file/medium", |b| {
        b.iter(|| {
            compile_with_sources("main.ame", MULTI_ROOT, &[("rows.ame", module.as_str())])
                .expect("multi-file benchmark source compiles")
        });
    });
    group.finish();
}

criterion_group!(benches, bench_parse);
criterion_main!(benches);
