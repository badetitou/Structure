//! One `(root, language)` unit built as a `model_core::Model` by
//! `model-factory` (detection, SCIP indexing and reuse, tree-sitter
//! extraction, enrichers, linking, document cache), then read into the
//! classifier's graph by `structure-model`.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, bail};
use model_factory::BuildOptions;
use model_factory::index::{IndexOptions, Reindex};
use structure_ir::ir::{Graph, Language};

use super::Options;
use crate::model::Progress;

/// The `model-detect` id of a Structure language.
pub(super) fn model_language(lang: Language) -> &'static str {
    match lang {
        Language::Java => "java",
        Language::TypeScript => "typescript",
        Language::Pharo => "pharo",
    }
}

/// The graph of a unit, with its model and what the build reported.
pub(super) struct Built {
    pub graph: Graph,
    /// The model the graph was read from (kept for impacts).
    pub model: Arc<structure_model::Model>,
    pub warnings: Vec<String>,
    /// For the metrics phase: what the indexer step did.
    pub note: String,
}

/// Builds the model of `root`'s `lang` sources and reads its graph.
/// `from_cache`: a clean checkout without its own index composes the SCIP
/// index from cached documents (see `BuildOptions::from_cache`).
pub(super) fn build(
    root: &Path,
    lang: Language,
    opts: &Options,
    from_cache: bool,
    progress: &dyn Fn(Progress),
) -> anyhow::Result<Built> {
    let reindex = if opts.reindex {
        Reindex::Always
    } else if opts.reindex_if_stale {
        Reindex::IfStale
    } else {
        Reindex::Never
    };
    let build_opts = BuildOptions {
        scip: opts.use_scip,
        index: IndexOptions {
            reindex,
            timeout_secs: opts.indexer_timeout_secs,
            ..Default::default()
        },
        from_cache: from_cache && !opts.exact,
        languages: Some(vec![model_language(lang).to_string()]),
        ..Default::default()
    };
    let build = model_factory::build(root, &build_opts, &|p: model_factory::Progress| {
        progress(Progress {
            step: p.step.to_string(),
            pct: p.pct,
            detail: p.detail,
        })
    })
    .with_context(|| format!("building the model of {}", root.display()))?;

    let warnings = build.warnings.clone();
    let note = if !opts.use_scip {
        "skipped (--no-scip)".to_string()
    } else if build.indexes.is_empty() {
        "no index (tree-sitter only)".to_string()
    } else {
        let reused = build
            .indexes
            .iter()
            .map(|i| format!("{} {:?}", i.indexer, i.origin))
            .collect::<Vec<_>>()
            .join(", ");
        format!("indexes: {reused}")
    };
    if opts.exact && opts.use_scip && build.indexes.is_empty() {
        bail!(
            "no SCIP index for {} (snapshot analysis is exact)",
            root.display()
        );
    }
    let graph = structure_model::to_graph_with(&build.model, &|file| {
        std::fs::read_to_string(root.join(file)).ok()
    })
    .map_err(|e| anyhow::anyhow!("{e}"))
    .with_context(|| format!("reading the model of {}", root.display()))?;
    Ok(Built {
        graph,
        model: Arc::new(build.model),
        warnings,
        note,
    })
}
