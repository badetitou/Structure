//! Source-backed decorators, the impact API and the serializable view types.

use model_core::Model;
use model_factory::{BuildOptions, build};
use std::path::Path;
use structure_model::{
    Direction, GraphOptions, Language, Lens, Propagation, ViewGraph, builtin_rules,
    builtin_rules_for, classify, classify_with, graph, impact, matrix, model_from_sources,
};

fn dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mixed")
}

fn mixed() -> Model {
    let opts = BuildOptions {
        scip: false,
        ..Default::default()
    };
    build(&dir(), &opts, &|_| {}).expect("fixture builds").model
}

const COMPONENT: &str = "model typescript . . web/src/app/`invoice.component.ts`/InvoiceComponent#";

fn layer(cls: &structure_model::Classification, key: &str) -> Option<String> {
    cls.placements
        .get(key)
        .map(|p| p.layer.as_str().to_string())
}

#[test]
fn decorators_come_from_the_source_reader() {
    let model = mixed();
    let rules = builtin_rules_for(&model).unwrap();
    let without = classify(&model, &rules, Lens::LayerDomain).unwrap();
    let root = dir();
    let with = classify_with(&model, &rules, Lens::LayerDomain, &|file| {
        std::fs::read_to_string(root.join(file)).ok()
    })
    .unwrap();
    assert_eq!(layer(&with, COMPONENT).as_deref(), Some("ui"));
    assert_ne!(layer(&without, COMPONENT), layer(&with, COMPONENT));
    // A reader that finds nothing is the same as no reader.
    let none = classify_with(&model, &rules, Lens::LayerDomain, &|_| None).unwrap();
    assert_eq!(none, without);
}

fn java_chain() -> (Model, structure_model::Classification) {
    let files: Vec<(String, String)> = [
        (
            "p/A.java",
            "package p; class A { void a() { new B().b(); } }",
        ),
        (
            "p/B.java",
            "package p; class B { void b() { new C().c(); } }",
        ),
        ("p/C.java", "package p; class C { void c() {} }"),
    ]
    .iter()
    .map(|(p, s)| (p.to_string(), s.to_string()))
    .collect();
    let model = model_from_sources(Language::Java, &files).unwrap();
    let rules = builtin_rules(Language::Java).unwrap();
    let cls = classify(&model, &rules, Lens::LayerDomain).unwrap();
    (model, cls)
}

#[test]
fn impact_reports_cells_and_entities_with_distance() {
    let (model, cls) = java_chain();
    let c = "model java . . p/C#";
    let method = "model java . . p/C#c().";
    let p = Propagation {
        direction: Direction::Callers,
        max_depth: None,
    };
    let keys = [method.to_string(), c.to_string(), "nope".to_string()];
    let r = impact(&model, &cls, &keys, &p).unwrap();
    assert_eq!(r.changed_entities, [c]);
    assert_eq!(r.unplaced_keys, ["nope"]);
    let reached: Vec<(&str, u32)> = r
        .reached
        .iter()
        .map(|e| (e.key.as_str(), e.distance))
        .collect();
    assert_eq!(
        reached,
        [("model java . . p/B#", 1), ("model java . . p/A#", 2)]
    );
    // Deterministic, and no cell is both changed and impacted.
    assert_eq!(r, impact(&model, &cls, &keys, &p).unwrap());
    for cell in &r.impacted_cells {
        assert!(!r.changed_cells.contains(&cell.id));
    }
    let depth1 = Propagation {
        max_depth: Some(1),
        ..p
    };
    assert_eq!(
        impact(&model, &cls, &keys, &depth1).unwrap().reached.len(),
        1
    );
}

#[test]
fn view_types_round_trip_through_json() {
    let (model, cls) = java_chain();
    let _ = matrix(&model, &cls).unwrap();
    let g = graph(&model, &cls, &GraphOptions::default()).unwrap();
    let json = serde_json::to_string(&g).unwrap();
    let back: ViewGraph = serde_json::from_str(&json).unwrap();
    assert_eq!(g, back);
}

#[cfg(feature = "ts")]
#[test]
fn rules_classification_and_views_export_to_typescript() {
    use ts_rs::{Config, TS};
    let out = std::env::temp_dir().join(format!("structure-model-ts-{}", std::process::id()));
    let cfg = Config::new().with_large_int("number").with_out_dir(&out);
    structure_model::RuleSet::export_all(&cfg).unwrap();
    structure_model::Classification::export_all(&cfg).unwrap();
    ViewGraph::export_all(&cfg).unwrap();
    structure_model::ImpactResult::export_all(&cfg).unwrap();
    for f in ["RuleSet", "Classification", "ViewGraph", "ImpactResult"] {
        assert!(out.join(format!("{f}.ts")).exists(), "{f}.ts");
    }
    let _ = std::fs::remove_dir_all(&out);
}
