//! End-to-end pipeline: detect language, index (SCIP), parse, link,
//! classify, build the matrix, compute impact; reclassify an analysis.

mod history;
mod indexer;
mod lens;
mod multi;
mod process;
mod progress;
mod reclassify;
pub mod scip_cache;
mod snapshot;
#[cfg(test)]
pub(crate) mod test_support;

pub use crate::lang::{DEFAULT_NODE_HEAP_MB, discover_tsconfigs, node_options, ts_index_args};
pub use crate::lang::{SCIP_JAVA_VERSION, SCIP_TS_VERSION};
pub use history::{history, impact};
pub use indexer::{ensure_index, ensure_index_with_progress};
pub use lens::{LensData, LensView, lens_cells};
pub use multi::{analyze_many, expand_roots};
pub use reclassify::{reclassify, rules_stamp, rules_stamp_of};
pub use snapshot::{MAX_SNAPSHOTS, analyze_snapshot, impact_at, impact_in_snapshot, snapshot};
pub use structure_git::{is_scip_index, resolve_base, resolve_commit, worktree_fingerprint};

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use anyhow::{Context, bail};

use crate::bridge;
use crate::classify::{RuleSet, classify};
use crate::impact::ImpactIndex;
use crate::ir::{Graph, Language};
use crate::layers::Layers;
use crate::link::LinkStats;
use crate::matrix;
use crate::metrics::Metrics;
use crate::model::{Classification, Matrix, Progress};
use model_scip as scip;

pub const DEFAULT_INDEXER_TIMEOUT_SECS: u64 = 600;

#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Always re-run the indexer.
    pub reindex: bool,
    /// Re-run the indexer when a source file is newer than `index.scip`.
    /// When false, a stale index is reused with a warning.
    pub reindex_if_stale: bool,
    pub use_scip: bool,
    /// Indexer wall-clock limit in seconds; 0 = no limit.
    pub indexer_timeout_secs: u64,
    /// Snapshots: always run the indexer, never build the index from SCIP
    /// documents cached by earlier analyses (see [`scip_cache`]). Indexer
    /// failures are errors rather than tree-sitter-only fallbacks.
    pub exact: bool,
}

/// Timeout from `STRUCTURE_INDEXER_TIMEOUT` (seconds, 0 = none), else the default.
pub fn default_indexer_timeout() -> u64 {
    std::env::var("STRUCTURE_INDEXER_TIMEOUT")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(DEFAULT_INDEXER_TIMEOUT_SECS)
}

impl Default for Options {
    fn default() -> Self {
        Options {
            reindex: false,
            reindex_if_stale: true,
            use_scip: true,
            indexer_timeout_secs: default_indexer_timeout(),
            exact: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Analysis {
    /// Shared with the analyses [`reclassify`] makes from this one.
    pub graph: Arc<Graph>,
    /// The analysed roots, in matrix order: the project itself, or the root
    /// of each analysis unit after [`expand_roots`] (named as in
    /// `matrix.projects`): a root holding several languages appears once
    /// per language, next to itself.
    pub roots: Vec<PathBuf>,
    pub classification: Classification,
    pub matrix: Matrix,
    pub link_stats: Option<LinkStats>,
    /// Cross-project linker runs worth reporting, in registry order (see
    /// [`crate::linker::run`]): HTTP only with several roots, GWT RPC when the
    /// graph has RPC calls.
    pub remote_links: Vec<crate::linker::LinkerRun>,
    pub metrics: Metrics,
    pub warnings: Vec<String>,
    /// Declared layers of the rules used (merged across roots, see
    /// [`analyze_many`]); the matrix only lists the ones it places symbols in.
    pub layers: Layers,
    /// Built from `graph` on the first impact (see [`Analysis::impact_index`]);
    /// shared with every analysis holding the same `graph` ([`reclassify`]).
    impact_index: Arc<OnceLock<ImpactIndex>>,
    /// Non-default lenses built from this analysis (see [`Analysis::lens`]);
    /// never shared with a reclassified analysis.
    lenses: Arc<lens::LensCache>,
}

impl Analysis {
    /// Stats of the HTTP linker, if it ran (several roots).
    pub fn http_stats(&self) -> Option<&crate::http_link::HttpLinkStats> {
        crate::linker::http_stats(&self.remote_links)
    }

    /// Stats of the GWT RPC linker, if the graph had RPC calls.
    pub fn rpc_stats(&self) -> Option<&crate::rpc_link::RpcLinkStats> {
        crate::linker::rpc_stats(&self.remote_links)
    }

    /// Index shared by every impact computed on this analysis, built on first
    /// use. `graph` must not change once it is built.
    pub fn impact_index(&self) -> &ImpactIndex {
        self.impact_index
            .get_or_init(|| ImpactIndex::new(&self.graph))
    }
}

/// The languages of `root`, in registry priority order: those whose marker
/// files are there. When several match, those without a single source file
/// are left out (e.g. a `package.json` kept for tooling next to a `pom.xml`),
/// unless none has any (then the first one stays). Error when no marker matches.
pub fn detect_languages(root: &Path) -> anyhow::Result<Vec<Language>> {
    let found: Vec<Language> = crate::lang::all()
        .iter()
        .filter(|f| f.detect(root))
        .map(|f| f.language())
        .collect();
    match found.as_slice() {
        [] => {
            let markers: Vec<&str> = crate::lang::all().iter().map(|f| f.markers()).collect();
            bail!(
                "cannot detect language in {}: expected {}",
                root.display(),
                markers.join(" or ")
            )
        }
        [_] => Ok(found),
        [first, ..] => {
            let with_sources: Vec<Language> = found
                .iter()
                .copied()
                .filter(|&l| crate::lang::has_sources(root, l))
                .collect();
            Ok(if with_sources.is_empty() {
                vec![*first]
            } else {
                with_sources
            })
        }
    }
}

/// The first of [`detect_languages`].
pub fn detect_language(root: &Path) -> anyhow::Result<Language> {
    detect_languages(root)?
        .into_iter()
        .next()
        .with_context(|| format!("cannot detect language in {}", root.display()))
}

/// `<git-common-dir>/structure` of the repository containing `root`, shared
/// by all its worktrees (snapshots, SCIP document cache).
pub(super) fn structure_dir(root: &Path) -> anyhow::Result<std::path::PathBuf> {
    let common = crate::impact::git(root, &["rev-parse", "--git-common-dir"])?;
    Ok(root.join(common.trim()).join("structure"))
}

/// Cache key of the indexer whose documents a language reuses.
pub(super) use crate::lang::scip_cache_tag;

fn project_name(root: &Path) -> String {
    let canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    canon
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project".into())
}

/// One root through the whole pipeline. A root holding several languages is
/// analysed as one unit per language, merged as [`analyze_many`] merges roots.
pub fn analyze(
    root: &Path,
    opts: &Options,
    progress: &dyn Fn(Progress),
) -> anyhow::Result<Analysis> {
    if !root.is_dir() {
        bail!("not a directory: {}", root.display());
    }
    let units = multi::units(std::slice::from_ref(&root.to_path_buf()))?;
    multi::analyze_units(&units, opts, progress, false)
}

/// `root` analysed as [`analyze_many`] analyses one root (an undetectable
/// root is expanded to its sub-projects), the root itself named `name`
/// instead of after its directory: a commit snapshot is checked out in a
/// directory named after the commit, but its projects must keep the names
/// the working tree gives them. With `from_cache` (a clean checkout without
/// its own SCIP index), the SCIP index is first composed from cached
/// documents.
pub(super) fn analyze_as(
    root: &Path,
    name: &str,
    opts: &Options,
    progress: &dyn Fn(Progress),
    from_cache: bool,
) -> anyhow::Result<Analysis> {
    if !root.is_dir() {
        bail!("not a directory: {}", root.display());
    }
    let roots = multi::expand_roots(std::slice::from_ref(&root.to_path_buf()))?;
    let units = multi::units_named(&roots, |r| {
        if r == root {
            name.to_string()
        } else {
            project_name(r)
        }
    })?;
    multi::analyze_units(&units, opts, progress, from_cache)
}

/// Error when a unit of `roots` (expanded as [`analyze_many`] does) has an
/// unreadable or invalid [`PROJECT_RULES`] file, or when `roots` hold no
/// project: the checks an analysis would fail on before anything is indexed.
pub fn check_rules(roots: &[PathBuf]) -> anyhow::Result<()> {
    for unit in multi::units(&multi::expand_roots(roots)?)? {
        rules_for(&unit.root, unit.language)?;
    }
    Ok(())
}

/// One `(root, language)` unit through the whole pipeline.
fn analyze_unit(
    unit: &multi::Unit,
    opts: &Options,
    progress: &dyn Fn(Progress),
    from_cache: bool,
) -> anyhow::Result<Analysis> {
    let started = Instant::now();
    let step = |s: &str, pct: u8| {
        progress(Progress {
            step: s.into(),
            pct,
            detail: None,
        })
    };
    let root = unit.root.as_path();
    if !root.is_dir() {
        bail!("not a directory: {}", root.display());
    }
    let lang = unit.language;
    let mut warnings: Vec<String> = Vec::new();
    let mut metrics = Metrics::default();
    let ran_indexer = std::cell::Cell::new(false);

    step("indexing", 5);
    let t = Instant::now();
    let exts = crate::lang::pure(lang).extensions();
    let tag = scip_cache_tag(lang);
    let reuse = opts.use_scip
        && !opts.reindex
        && !opts.exact
        && from_cache
        && !root.join(&unit.index).is_file();
    let composed = if reuse {
        // The cache is only a shortcut: on error, index as usual.
        scip_cache::compose(root, exts, &tag).unwrap_or_else(|e| {
            warnings.push(format!("cannot reuse cached SCIP documents: {e:#}"));
            None
        })
    } else {
        None
    };
    let index_path = if composed.is_some() || !opts.use_scip {
        None
    } else {
        ensure_index_with_progress(
            root,
            lang,
            &unit.index,
            opts,
            &mut |w| warnings.push(w),
            &mut |pct, detail| {
                ran_indexer.set(true);
                progress(Progress {
                    step: "indexing".into(),
                    pct,
                    detail: Some(detail),
                })
            },
        )?
    };
    if let Some(p) = &index_path
        && let Err(e) = scip_cache::store(root, p, exts, &tag)
    {
        warnings.push(format!("cannot cache SCIP documents: {e:#}"));
    }

    let note = match (
        opts.use_scip,
        &composed,
        index_path.is_some(),
        ran_indexer.get(),
    ) {
        (false, ..) => "skipped (--no-scip)".to_string(),
        (true, Some((_, c)), ..) => format!("cached documents for {}/{} files", c.covered, c.total),
        (true, None, false, _) => "no index (tree-sitter only)".into(),
        (true, None, true, true) => "ran indexer".into(),
        (true, None, true, false) => format!("reused {}", unit.index),
    };
    metrics.phase("indexer", t, Some(&note));

    step("parsing", 35);
    let t = Instant::now();
    let parsed = crate::lang::frontend(lang)
        .parse_project(root, &mut warnings)
        .with_context(|| format!("parsing {}", root.display()))?;
    metrics.parse_stats = parsed.stats;
    let graph = parsed.graph;
    metrics.phase("parse", t, None);

    step("linking", 60);
    let t = Instant::now();
    let loaded = match composed {
        Some((idx, coverage)) => {
            warnings.push(coverage.warning());
            Some(Ok(idx))
        }
        None => index_path.map(|p| {
            scip::load(&p).map_err(|e| anyhow::anyhow!("cannot read {}: {e:#}", p.display()))
        }),
    };
    metrics.phase("scip load", t, None);
    let t = Instant::now();
    let (mut graph, link_stats) = match loaded {
        Some(Ok(idx)) => {
            metrics.scip_documents = idx.documents.len();
            metrics.scip_occurrences = idx
                .documents
                .iter()
                .map(|d| d.definitions.len() + d.references.len())
                .sum();
            let (g, st) = bridge::link(graph, &idx, lang);
            (g, Some(st))
        }
        Some(Err(e)) => {
            if opts.exact {
                return Err(e);
            }
            warnings.push(format!("{e}; using tree-sitter only"));
            (graph, None)
        }
        None => (graph, None),
    };
    let remote_links = crate::linker::run(&mut graph, false);
    metrics.phase("link", t, None);
    metrics.record_edges(&graph);

    step("classifying", 80);
    let t = Instant::now();
    let rules = rules_for(root, lang)?;
    let classification = classify(&graph, &rules, crate::lang::pure(lang).module_separator());
    metrics.phase("classify", t, None);

    step("building matrix", 95);
    let layers = rules.layers();
    let t = Instant::now();
    let elapsed = started.elapsed().as_millis() as u64;
    let mut matrix = matrix::build(&graph, &classification, &layers, &unit.name, elapsed);
    matrix.warnings = warnings.clone();
    metrics.phase("matrix", t, None);
    step("done", 100);

    Ok(Analysis {
        graph: Arc::new(graph),
        roots: vec![root.to_path_buf()],
        classification,
        matrix,
        link_stats,
        remote_links,
        metrics,
        warnings,
        layers,
        impact_index: Default::default(),
        lenses: Default::default(),
    })
}

/// Path of a project's own rules, relative to its root.
pub const PROJECT_RULES: &str = ".structure/rules.toml";

/// The language's default rules, with the project's [`PROJECT_RULES`] merged
/// on top when present ([`RuleSet::merge`]: its rules first, its layers
/// replacing or added by id). An unreadable, unparsable or invalid project
/// file is an error naming its path.
fn rules_for(root: &Path, lang: Language) -> anyhow::Result<RuleSet> {
    let rules = {
        let (toml, name) = crate::lang::pure(lang).default_rules();
        RuleSet::from_embedded(toml, name)?
    };
    let custom = root.join(PROJECT_RULES);
    if !custom.is_file() {
        return Ok(rules);
    }
    let text = std::fs::read_to_string(&custom)
        .with_context(|| format!("reading {}", custom.display()))?;
    let user = RuleSet::parse(&text).with_context(|| format!("invalid {}", custom.display()))?;
    let rules = rules.merge(user);
    rules
        .validate()
        .with_context(|| format!("invalid {}", custom.display()))?;
    Ok(rules)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradle_settings_detected_as_java() {
        for f in ["settings.gradle", "settings.gradle.kts"] {
            let dir =
                std::env::temp_dir().join(format!("structure-detect-{}-{f}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(f), "").unwrap();
            assert!(matches!(detect_language(&dir).unwrap(), Language::Java));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn build_gradle_kts_detected_as_java() {
        let dir = std::env::temp_dir().join(format!("structure-detect-kts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("build.gradle.kts"), "").unwrap();
        assert!(matches!(detect_language(&dir).unwrap(), Language::Java));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detect_language_error_lists_gradle_files() {
        let dir = std::env::temp_dir().join(format!("structure-detect-err-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let msg = detect_language(&dir).unwrap_err().to_string();
        assert!(msg.contains("settings.gradle"), "{msg}");
        assert!(msg.contains("settings.gradle.kts"), "{msg}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
