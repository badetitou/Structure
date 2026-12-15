//! Models of in-memory sources: tree-sitter extraction with syntactic
//! relations, then the language's enricher. No filesystem and no indexer, so
//! this is the route for the browser extension and for tests. A project on
//! disk goes through `model-factory` instead (SCIP included).
//!
//! Body fingerprints are on: without SCIP there are no call edges, and
//! refactoring detection (`model-refactor`) matches renamed and moved
//! callables by their bodies.
//!
//! [`Sources`] keeps the parsed tree-sitter fragments, so the model of
//! another revision (a pull request's base) re-parses only the files that
//! differ ([`Sources::with_changes`]).

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::error::StructureError;
use model_core::{Model, ModelBuilder};
use model_treesitter::{ExtractOptions, Extractor, FragmentSet};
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

/// Whether `path` is a source of `language` for in-memory models.
fn is_source_of(language: &Language, path: &str) -> bool {
    match language {
        Language::Java => path.ends_with(".java"),
        Language::TypeScript => path.ends_with(".ts") || path.ends_with(".tsx"),
        Language::Pharo => model_lang_pharo::is_tonel_source(path),
        Language::Rust => path.ends_with(".rs"),
        Language::Other(id) => *id == "python" && path.ends_with(".py"),
    }
}

/// The in-memory sources of one language and their tree-sitter fragments
/// (none for Pharo, read by its own frontend when the model is built).
#[derive(Clone)]
pub struct Sources {
    language: Language,
    /// The sources of `language`, by path.
    files: BTreeMap<String, String>,
    /// `None` for a language without a tree-sitter grammar (Pharo).
    extractor: Option<Arc<Extractor>>,
    fragments: FragmentSet,
}

impl Sources {
    /// Parses the files of `language` among `files` (`(path relative to the
    /// project, content)`); files of other languages are ignored.
    pub fn new(language: Language, files: &[(String, String)]) -> Result<Sources, StructureError> {
        let extractor = match language {
            Language::Pharo => None,
            _ => Some(Arc::new(
                Extractor::new(&extract_options()).map_err(failed)?,
            )),
        };
        let mut s = Sources {
            language,
            files: BTreeMap::new(),
            extractor,
            fragments: FragmentSet::new(),
        };
        for (path, content) in files {
            s.put(path, content.clone())?;
        }
        Ok(s)
    }

    pub fn language(&self) -> &Language {
        &self.language
    }

    /// The sources kept (those of the language), in path order.
    pub fn files(&self) -> impl Iterator<Item = (&str, &str)> {
        self.files.iter().map(|(p, c)| (p.as_str(), c.as_str()))
    }

    /// The sources of another revision: each `(path, Some(content))`
    /// replaces or adds a file, each `(path, None)` removes one. Only the
    /// files named are parsed; paths of other languages are ignored.
    pub fn with_changes(
        &self,
        changes: &[(String, Option<String>)],
    ) -> Result<Sources, StructureError> {
        let mut s = self.clone();
        for (path, content) in changes {
            match content {
                Some(c) => s.put(path, c.clone())?,
                None => {
                    s.files.remove(path);
                    s.fragments.remove(path);
                }
            }
        }
        Ok(s)
    }

    fn put(&mut self, path: &str, content: String) -> Result<(), StructureError> {
        if !is_source_of(&self.language, path) {
            return Ok(());
        }
        if let Some(x) = &self.extractor {
            match x.fragment(path, content.as_bytes()).map_err(failed)? {
                Some(f) => {
                    self.fragments.insert(f);
                }
                None => {
                    self.fragments.remove(path);
                }
            }
        }
        self.files.insert(path.to_string(), content);
        Ok(())
    }

    /// The model of these sources: the fragments composed, then the
    /// language's enricher (or Pharo's frontend).
    pub fn model(&self) -> Result<Model, StructureError> {
        let mut b = ModelBuilder::new();
        let mut warnings = Vec::new();
        let files: Vec<(&str, &str)> = self.files().collect();
        if self.extractor.is_some() {
            self.fragments.compose(&mut b, extract_options().relations);
        }
        match self.language {
            Language::Java => {
                model_lang_java::enrich_sources(&mut b, &files, &[]).map_err(failed)?;
            }
            Language::TypeScript => {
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
                let owned: Vec<(String, String)> = self
                    .files
                    .iter()
                    .map(|(p, s)| (p.clone(), s.clone()))
                    .collect();
                let pharo = model_lang_pharo::PharoOptions { fingerprints: true };
                model_lang_pharo::extract_sources_with(&mut b, &owned, &pharo, &mut warnings);
            }
            // Tree-sitter extraction alone: no enricher for these languages.
            Language::Rust | Language::Other(_) => {}
        }
        Ok(b.build())
    }
}

/// The model of `files` (`(path relative to the project, content)`) read as
/// `language`; files of other languages are ignored.
pub fn model_from_sources(
    language: Language,
    files: &[(String, String)],
) -> Result<Model, StructureError> {
    Sources::new(language, files)?.model()
}
