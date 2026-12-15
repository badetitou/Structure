//! Models of in-memory sources: tree-sitter extraction with syntactic
//! relations, then the language's enricher. No filesystem and no indexer, so
//! this is the route for the browser extension and for tests. A project on
//! disk goes through `model-factory` instead (SCIP included).
//!
//! Body fingerprints are on: without SCIP there are no call edges, and
//! refactoring detection (`model-refactor`) matches renamed and moved
//! callables by their bodies.

use crate::error::StructureError;
use model_core::{Model, ModelBuilder};
use model_treesitter::ExtractOptions;
use structure_ir::ir::Language;

/// Tree-sitter options of in-memory models: syntactic relations and body
/// fingerprints.
fn extract_options() -> ExtractOptions {
    ExtractOptions {
        fingerprints: true,
        ..ExtractOptions::default()
    }
}

fn failed(e: anyhow::Error) -> StructureError {
    StructureError::Analysis(format!("{e:#}"))
}

/// The model of `files` (`(path relative to the project, content)`) read as
/// `language`; files of other languages are ignored.
pub fn model_from_sources(
    language: Language,
    files: &[(String, String)],
) -> Result<Model, StructureError> {
    let mut b = ModelBuilder::new();
    let opts = extract_options();
    let mut warnings = Vec::new();
    let keep = |p: &str| match &language {
        Language::Java => p.ends_with(".java"),
        Language::TypeScript => p.ends_with(".ts") || p.ends_with(".tsx"),
        Language::Pharo => model_lang_pharo::is_tonel_source(p),
        Language::Rust => p.ends_with(".rs"),
        Language::Other(id) => *id == "python" && p.ends_with(".py"),
    };
    let files: Vec<(&str, &str)> = files
        .iter()
        .filter(|(p, _)| keep(p))
        .map(|(p, s)| (p.as_str(), s.as_str()))
        .collect();
    match language {
        Language::Java => {
            model_treesitter::extract_sources(&mut b, &files, &opts).map_err(failed)?;
            model_lang_java::enrich_sources(&mut b, &files, &[]).map_err(failed)?;
        }
        Language::TypeScript => {
            model_treesitter::extract_sources(&mut b, &files, &opts).map_err(failed)?;
            let prepared: Vec<_> = files
                .iter()
                .filter_map(|(p, s)| match model_lang_typescript::prepare_source(p, s) {
                    Ok(pr) => Some(pr),
                    Err(e) => {
                        warnings.push(format!("{p}: {e}"));
                        None
                    }
                })
                .collect();
            model_lang_typescript::enrich_prepared(&mut b, prepared.iter());
        }
        Language::Pharo => {
            let owned: Vec<(String, String)> = files
                .iter()
                .map(|(p, s)| (p.to_string(), s.to_string()))
                .collect();
            let pharo = model_lang_pharo::PharoOptions { fingerprints: true };
            model_lang_pharo::extract_sources_with(&mut b, &owned, &pharo, &mut warnings);
        }
        // Tree-sitter extraction alone: no enricher for these languages.
        Language::Rust | Language::Other(_) => {
            model_treesitter::extract_sources(&mut b, &files, &opts).map_err(failed)?;
        }
    }
    Ok(b.build())
}
