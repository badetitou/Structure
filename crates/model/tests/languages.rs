//! Per-entity languages: Rust first-class, generic tier for the rest, mixed
//! Models classified language by language. Fixtures: `tests/fixtures`.

use model_core::{EntityKind, LanguageId, Model, ModelBuilder, Provenance, Range, RelationKind};
use model_factory::{BuildOptions, build};
use std::path::Path;
use structure_model::{
    GraphOptions, Language, LanguageTier, Lens, Matrix, StructureError, builtin_rules,
    builtin_rules_for, classify, graph, matrix, parse_rules,
};

fn fixture(name: &str) -> Model {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    let opts = BuildOptions {
        scip: false,
        ..Default::default()
    };
    build(&dir, &opts, &|_| {}).expect("fixture builds").model
}

fn run(model: &Model) -> (structure_model::Classification, Matrix) {
    let rules = builtin_rules_for(model).expect("rules");
    let cls = classify(model, &rules, Lens::LayerDomain).expect("classify");
    let m = matrix(model, &cls).expect("matrix");
    (cls, m)
}

/// Cell id of the placement of `key`.
fn cell_of(m: &Matrix, key: &str) -> Option<String> {
    m.cells
        .iter()
        .find(|c| c.members.iter().any(|k| k == key))
        .map(|c| c.id.clone())
}

fn key(file: &str, rest: &str) -> String {
    format!("model rust . . {file}/{rest}")
}

#[test]
fn rust_workspace_is_classified_with_dedicated_rules() {
    let model = fixture("rust_ws");
    let (cls, m) = run(&model);

    assert_eq!(cls.languages.len(), 1);
    assert_eq!(cls.languages[0].language, Language::Rust);
    assert_eq!(cls.languages[0].tier, LanguageTier::Dedicated);
    assert_eq!(m.languages, cls.languages);
    assert_eq!(m.language, Language::Rust);

    let domain = "crates/core/src/`domain.rs`";
    let store = "crates/core/src/`store.rs`";
    let handlers = "crates/app/src/handlers/`mod.rs`";
    // Types and free functions are top-level and placed by path rules.
    for rest in ["Order#", "Status#", "Pricing#", "make_order()."] {
        assert_eq!(
            cell_of(&m, &key(domain, rest)).as_deref(),
            Some("domain:domain"),
            "{rest}"
        );
    }
    assert_eq!(
        cell_of(&m, &key(store, "Store#")).as_deref(),
        Some("infrastructure:store")
    );
    assert_eq!(
        cell_of(&m, &key(handlers, "Router#")).as_deref(),
        Some("web:handlers")
    );
    assert_eq!(
        cell_of(&m, &key(handlers, "create().")).as_deref(),
        Some("web:handlers")
    );
    assert_eq!(
        cell_of(&m, &key("crates/app/src/`main.rs`", "main().")).as_deref(),
        Some("entry:app"),
        "a crate is named after its directory"
    );
}

#[test]
fn impl_blocks_fold_into_their_type() {
    let model = fixture("rust_ws");
    let (cls, m) = run(&model);
    let store = "crates/core/src/`store.rs`";
    let domain = "crates/core/src/`domain.rs`";
    // No impl block is a member: `Type:` and `Type+1:` keys are not placed.
    assert!(
        cls.placements.keys().all(|k| !k.contains(':')
            || !k.ends_with(':') && !k.rsplit('/').next().is_some_and(|l| l.contains("+1:"))),
        "{:?}",
        cls.placements.keys().collect::<Vec<_>>()
    );
    for k in [
        key(store, "Store:"),
        key(store, "Store+1:"),
        key(domain, "Order:"),
    ] {
        assert!(cell_of(&m, &k).is_none(), "{k} is not a member");
    }
    // `impl Trait for Type` is the type's `implements` edge: Store -> Pricing.
    let from = m
        .cells
        .iter()
        .position(|c| c.id == "infrastructure:store")
        .expect("store cell");
    let to = m
        .cells
        .iter()
        .position(|c| c.id == "domain:domain")
        .expect("domain cell");
    assert!(
        m.kind_edges
            .iter()
            .any(|e| e.from == from && e.to == to && e.kind == "implements"),
        "{:?}",
        m.kind_edges
    );
    // Calls of methods count on their type: handlers -> store.
    assert!(m.kind_edges.iter().any(|e| e.kind == "call"));
}

#[test]
fn workspace_domains_follow_crate_and_module() {
    let model = fixture("rust_ws");
    let (cls, m) = run(&model);
    let tree = cls.domain_tree.expect("module domains give a tree");
    let crates: Vec<&str> = tree.iter().map(|n| n.label.as_str()).collect();
    assert_eq!(crates, ["app", "core"]);
    assert!(m.domains.contains(&"handlers".to_string()));
    assert!(m.domains.contains(&"store".to_string()));
}

#[test]
fn rust_never_unsupported_even_with_other_languages_rules() {
    // Rules written for Java say nothing about Rust: the generic tier steps
    // in and is reported as such, instead of failing.
    let model = fixture("rust_ws");
    let rules = builtin_rules(Language::Java).expect("rules");
    let cls = classify(&model, &rules, Lens::LayerDomain).expect("classify");
    assert_eq!(cls.languages[0].language, Language::Rust);
    assert_eq!(cls.languages[0].tier, LanguageTier::Generic);
    assert!(!cls.placements.is_empty());
}

#[test]
fn python_package_uses_the_generic_tier() {
    let model = fixture("py_pkg");
    let (cls, m) = run(&model);
    assert_eq!(cls.languages.len(), 1);
    assert_eq!(cls.languages[0].language, Language::Other("python".into()));
    assert_eq!(cls.languages[0].tier, LanguageTier::Generic);
    let py = |f: &str, rest: &str| format!("model python . . shop/{f}/{rest}");
    assert_eq!(
        cell_of(&m, &py("domain/`order.py`", "Order#")).as_deref(),
        Some("domain:domain")
    );
    assert_eq!(
        cell_of(&m, &py("domain/`order.py`", "make_order().")).as_deref(),
        Some("domain:domain")
    );
    assert_eq!(
        cell_of(&m, &py("store/`repo.py`", "OrderRepo#")).as_deref(),
        Some("infrastructure:store")
    );
    assert_eq!(
        cell_of(&m, &py("api/`routes.py`", "Routes#")).as_deref(),
        Some("web:api")
    );
    // Relations are kept: the routes call the store and the domain.
    assert!(m.kind_edges.iter().any(|e| e.kind == "call"));
    // The graph view works as well.
    let cls2 = cls.clone();
    let g = graph(&model, &cls2, &GraphOptions::default()).expect("graph");
    assert_eq!(g.total_nodes, 4);
}

#[test]
fn mixed_rust_typescript_is_classified_per_language() {
    let model = fixture("mixed");
    let (cls, m) = run(&model);
    let langs: Vec<(&Language, LanguageTier)> = cls
        .languages
        .iter()
        .map(|r| (&r.language, r.tier))
        .collect();
    assert_eq!(langs.len(), 2, "{langs:?}");
    assert!(langs.contains(&(&Language::Rust, LanguageTier::Dedicated)));
    assert!(langs.contains(&(&Language::TypeScript, LanguageTier::Dedicated)));

    // Regression: Rust is never classified with the TypeScript rules. `Cache`
    // is an `infrastructure` type only Rust's rules know; the guard is `util`
    // only through TypeScript's `*Guard` rule.
    let rs = |rest: &str| key("src/`store.rs`", rest);
    let ts = "model typescript . . web/src/app/`invoice.guard.ts`/InvoiceGuard#";
    assert_eq!(
        cell_of(&m, &rs("Cache#")).map(|c| c.split(':').next().unwrap().to_string()),
        Some("infrastructure".to_string())
    );
    assert_eq!(
        cell_of(&m, ts).map(|c| c.split(':').next().unwrap().to_string()),
        Some("util".to_string())
    );
    // The Rust impl is folded here too.
    assert!(cell_of(&m, &rs("Cache:")).is_none());
    // The matrix holds the layers of both languages.
    let layers: Vec<&str> = m.layers.iter().map(|l| l.id.as_str()).collect();
    for l in ["infrastructure", "util"] {
        assert!(layers.contains(&l), "{layers:?}");
    }
}

#[test]
fn language_scoped_rules_tune_each_language() {
    let model = fixture("mixed");
    let user = parse_rules(
        r#"
[[rule]]
layer = "web"
languages = ["rust"]
name_suffix = ["Cache"]
"#,
    )
    .expect("rules");
    let rules = builtin_rules_for(&model).expect("rules").merge(user);
    rules.validate().expect("valid");
    let cls = classify(&model, &rules, Lens::LayerDomain).expect("classify");
    let cache = key("src/`store.rs`", "Cache#");
    assert_eq!(cls.placements[&cache].layer.as_str(), "web");
    // The TypeScript side is untouched.
    let ts = "model typescript . . web/src/app/`invoice.guard.ts`/InvoiceGuard#";
    assert_eq!(cls.placements[ts].layer.as_str(), "util");
}

/// A Rust function calling a TypeScript method: the relation crosses
/// languages and stays an edge between their cells.
#[test]
fn cross_language_edges_are_kept() {
    let mut b = ModelBuilder::new();
    let rust = LanguageId::new("rust");
    let ts = LanguageId::new("typescript");
    let f = b.entity(
        "model rust . . src/`api.rs`/serve().",
        EntityKind::Function,
        "serve",
    );
    b.set_language(f, &rust);
    b.set_source(f, "src/api.rs", Range::new(1, 0, 5, 0), None);
    let c = b.entity(
        "model typescript . . web/`app.component.ts`/AppComponent#",
        EntityKind::Class,
        "AppComponent",
    );
    b.set_language(c, &ts);
    b.set_source(c, "web/app.component.ts", Range::new(1, 0, 9, 0), None);
    let m = b.entity(
        "model typescript . . web/`app.component.ts`/AppComponent#render().",
        EntityKind::Method,
        "render",
    );
    b.set_language(m, &ts);
    b.set_parent(m, Some(c));
    b.set_source(m, "web/app.component.ts", Range::new(2, 0, 4, 0), None);
    b.relate(&RelationKind::Calls, f, m, Provenance::Frontend);
    let model = b.build();

    let (cls, matrix) = run(&model);
    assert_eq!(cls.languages.len(), 2);
    let from = cell_of(&matrix, "model rust . . src/`api.rs`/serve().").expect("rust cell");
    let to = cell_of(
        &matrix,
        "model typescript . . web/`app.component.ts`/AppComponent#",
    )
    .expect("ts cell");
    assert_ne!(from, to);
    let idx = |id: &str| matrix.cells.iter().position(|c| c.id == id).expect("cell");
    assert!(
        matrix
            .kind_edges
            .iter()
            .any(|e| e.from == idx(&from) && e.to == idx(&to) && e.kind == "call"),
        "{:?}",
        matrix.kind_edges
    );
}

#[test]
fn only_a_model_without_classifiable_entity_is_unsupported() {
    let mut b = ModelBuilder::new();
    b.entity("model ruby . . lib/", EntityKind::Namespace, "lib");
    let model = b.build();
    let rules = builtin_rules(Language::Java).expect("rules");
    let err = classify(&model, &rules, Lens::LayerDomain).unwrap_err();
    assert!(
        matches!(err, StructureError::UnsupportedLanguage(_)),
        "{err}"
    );
    assert_eq!(err.code(), "STRUCTURE_LANGUAGE_UNSUPPORTED");
}

/// In-memory sources (the route of the browser extension) cover Rust and Python.
#[test]
fn in_memory_sources_cover_rust_and_python() {
    let files = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(p, s)| (p.to_string(), s.to_string()))
            .collect()
    };
    let rust = structure_model::model_from_sources(
        Language::Rust,
        &files(&[(
            "crates/a/src/store.rs",
            "pub struct S;\nimpl S { pub fn f(&self) {} }\n",
        )]),
    )
    .expect("rust model");
    let (cls, m) = run(&rust);
    assert_eq!(cls.languages[0].tier, LanguageTier::Dedicated);
    assert_eq!(
        cell_of(&m, "model rust . . crates/a/src/`store.rs`/S#").as_deref(),
        Some("infrastructure:store")
    );
    let py = structure_model::model_from_sources(
        Language::Other("python".into()),
        &files(&[(
            "pkg/store/repo.py",
            "class Repo:\n    def save(self):\n        pass\n",
        )]),
    )
    .expect("python model");
    let (cls, _) = run(&py);
    assert_eq!(cls.languages[0].tier, LanguageTier::Generic);
    assert_eq!(cls.placements.len(), 1);
}
