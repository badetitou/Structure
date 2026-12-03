//! classify + matrix on a ~3 000-entity Model. Target: under 100 ms.

mod synthetic;

use criterion::{Criterion, criterion_group, criterion_main};
use structure_model::{Language, Lens, builtin_rules, builtin_rules_for, classify, matrix};

fn bench(c: &mut Criterion) {
    // 40 domains, 600 classes with 4 methods: about 3 000 entities.
    let model = synthetic::java_model(40, 600, 4);
    let rules = builtin_rules(Language::Java).expect("builtin rules");
    c.bench_function("classify+matrix 3k entities", |b| {
        b.iter(|| {
            let cls = classify(&model, &rules, Lens::LayerDomain).expect("classify");
            matrix(&model, &cls).expect("matrix")
        })
    });
}

/// A real project's Model (Rust and TypeScript), built once: the directory in
/// `STRUCTURE_BENCH_PROJECT` (skipped when unset). Per-entity languages must
/// stay within the order of magnitude of the single-language run above.
fn bench_project(c: &mut Criterion) {
    let Some(dir) = std::env::var_os("STRUCTURE_BENCH_PROJECT") else {
        return;
    };
    let opts = model_factory::BuildOptions {
        scip: false,
        ..Default::default()
    };
    let model = model_factory::build(std::path::Path::new(&dir), &opts, &|_| {})
        .expect("project builds")
        .model;
    let rules = builtin_rules_for(&model).expect("builtin rules");
    eprintln!(
        "project model: {} entities, languages {:?}",
        model.entity_count(),
        model.languages()
    );
    c.bench_function("classify+matrix project (per-entity languages)", |b| {
        b.iter(|| {
            let cls = classify(&model, &rules, Lens::LayerDomain).expect("classify");
            matrix(&model, &cls).expect("matrix")
        })
    });
}

criterion_group!(benches, bench, bench_project);
criterion_main!(benches);
