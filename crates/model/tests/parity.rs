//! Parity of the Model route with the hand-written golden oracles: a Model
//! built by model-factory (tree-sitter only) is classified with the built-in
//! Java rules and compared class by class with `tests/golden`. Skipped when
//! the fixture is absent (see `STRUCTURE_FIXTURES`).

use std::path::PathBuf;
use structure_model::{Language, Lens, builtin_rules, classify};

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixtures() -> PathBuf {
    std::env::var_os("STRUCTURE_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| workspace().join("fixtures"))
}

/// (classes matching the oracle's layer, classes compared).
fn agreement(fixture: &str, golden: &str) -> Option<(usize, usize)> {
    let root = fixtures().join(fixture);
    if !root.is_dir() {
        eprintln!("skipping {fixture}: fixture not found");
        return None;
    }
    let opts = model_factory::BuildOptions {
        scip: false,
        cache: None,
        ..Default::default()
    };
    let build = model_factory::build(&root, &opts, &|_| {}).expect("model build");
    let rules = builtin_rules(Language::Java).unwrap();
    let cls = classify(&build.model, &rules, Lens::LayerDomain).unwrap();
    let text = std::fs::read_to_string(workspace().join("tests/golden").join(golden)).unwrap();
    let oracle: toml::Value = toml::from_str(&text).unwrap();
    let (mut ok, mut total) = (0, 0);
    for c in oracle["class"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        // Nested classes are written with '.' in the oracle, as in the Model key.
        let want = format!("{}#", name.replace('.', "/"));
        let Some((_, p)) = cls.placements.iter().find(|(k, _)| k.ends_with(&want)) else {
            continue;
        };
        total += 1;
        if p.layer.as_str() == c["layer"].as_str().unwrap() {
            ok += 1;
        }
    }
    Some((ok, total))
}

#[test]
fn jpetstore_layers_match_the_oracle() {
    // The oracle has one nested class, which the Model names differently.
    if let Some((ok, total)) = agreement("jpetstore-6", "jpetstore.toml") {
        assert!(total >= 25, "matched {total} classes");
        assert_eq!(ok, total, "{} layer(s) differ from the oracle", total - ok);
    }
}

#[test]
fn spring_realworld_layers_match_the_oracle_but_dto_fallback() {
    // Known gap: `Article` and `User` are DTO-like in the oracle (fallback
    // layer `model`); the Model's methods (`update`, `toSlug`) keep the
    // fallback from applying. Tracked in docs/model-substrate.md.
    if let Some((ok, total)) = agreement("spring-boot-realworld-example-app", "realworld-java.toml")
    {
        assert!(total >= 20, "matched {total} classes");
        assert!(
            total - ok <= 2,
            "{} layer(s) differ from the oracle",
            total - ok
        );
    }
}
