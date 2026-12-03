//! `analyze` on a Rust workspace and a Python package with no rules file
//! (tree-sitter only, no indexer run). Fixtures are `structure-model`'s.

use std::path::PathBuf;

use structure_core::ir::Language;
use structure_core::model::LanguageTier;
use structure_core::pipeline::{self, Options};

fn analyze(name: &str) -> structure_core::pipeline::Analysis {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../model/tests/fixtures")
        .join(name);
    assert!(!dir.join(".structure").exists(), "no rules file");
    let opts = Options {
        use_scip: false,
        ..Options::default()
    };
    pipeline::analyze(&dir, &opts, &|_| {}).expect("analysis")
}

#[test]
fn rust_workspace_has_dedicated_cells() {
    let a = analyze("rust_ws");
    assert_eq!(a.matrix.language, Language::Rust);
    assert_eq!(a.matrix.languages.len(), 1);
    assert_eq!(a.matrix.languages[0].tier, LanguageTier::Dedicated);
    let cells: Vec<&str> = a.matrix.cells.iter().map(|c| c.id.as_str()).collect();
    for c in ["domain:domain", "infrastructure:store", "web:handlers"] {
        assert!(cells.contains(&c), "{cells:?}");
    }
}

#[test]
fn python_package_has_generic_cells() {
    let a = analyze("py_pkg");
    assert_eq!(a.matrix.language, Language::Other("python".into()));
    assert_eq!(a.matrix.languages[0].tier, LanguageTier::Generic);
    let cells: Vec<&str> = a.matrix.cells.iter().map(|c| c.id.as_str()).collect();
    for c in ["domain:domain", "infrastructure:store", "web:api"] {
        assert!(cells.contains(&c), "{cells:?}");
    }
}

#[test]
fn mixed_root_reports_both_languages() {
    let a = analyze("mixed");
    let langs: Vec<&Language> = a.matrix.languages.iter().map(|r| &r.language).collect();
    assert!(langs.contains(&&Language::Rust) && langs.contains(&&Language::TypeScript));
    assert_eq!(a.matrix.projects.len(), 2);
}
