//! classify + matrix on a ~3 000-entity Model. Target: under 100 ms.

mod synthetic;

use criterion::{Criterion, criterion_group, criterion_main};
use structure_model::{Language, Lens, builtin_rules, classify, matrix};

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

criterion_group!(benches, bench);
criterion_main!(benches);
