//! End-to-end pipeline: detect language, index (SCIP), parse, link,
//! classify, build the matrix, compute impact; reclassify an analysis.

mod history;
mod lens;
mod model_build;
mod multi;
mod reclassify;
mod snapshot;
#[cfg(test)]
pub(crate) mod test_support;

pub use history::{history, impact};
pub use lens::{LensData, LensView, lens_cells};
pub use multi::{analyze_many, expand_roots};
pub use reclassify::{reclassify, rules_stamp, rules_stamp_of};
pub use snapshot::{MAX_SNAPSHOTS, analyze_snapshot, impact_at, impact_in_snapshot, snapshot};
pub use structure_git::{is_scip_index, resolve_base, resolve_commit, worktree_fingerprint};

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use anyhow::{Context, bail};

use crate::classify::{RuleSet, classify};
use crate::highlight::Propagation;
use crate::impact::ImpactIndex;
use crate::ir::{Graph, Language};
use crate::layers::Layers;
use crate::matrix;
use crate::metrics::Metrics;
use crate::model::{Classification, LanguageReport, LanguageTier, Matrix, Progress};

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
    /// documents cached by earlier analyses (`model-factory`'s cache). Indexer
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
    /// Cross-project linker runs worth reporting, in registry order (see
    /// [`crate::linker::run`]): HTTP only with several roots, GWT RPC when the
    /// graph has RPC calls.
    pub remote_links: Vec<crate::linker::LinkerRun>,
    pub metrics: Metrics,
    pub warnings: Vec<String>,
    /// Declared layers of the rules used (merged across roots, see
    /// [`analyze_many`]); the matrix only lists the ones it places symbols in.
    pub layers: Layers,
    /// The models the graph was read from, one per project: a project's model
    /// keys are the graph ids without its `prefix` (see [`ProjectModel`]).
    pub models: Vec<ProjectModel>,
    /// Built from `graph` on the first impact (see [`Analysis::impact_index`]);
    /// shared with every analysis holding the same `graph` ([`reclassify`]).
    impact_index: Arc<OnceLock<ImpactIndex>>,
    /// Non-default lenses built from this analysis (see [`Analysis::lens`]);
    /// never shared with a reclassified analysis.
    lenses: Arc<lens::LensCache>,
}

/// The model of one project of an analysis. Graph ids of its symbols are its
/// model keys prefixed by `prefix`: empty for one project, `<name>::` in a
/// merged analysis.
#[derive(Clone)]
pub struct ProjectModel {
    pub prefix: String,
    pub model: Arc<structure_model::Model>,
}

impl std::fmt::Debug for ProjectModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectModel")
            .field("prefix", &self.prefix)
            .field("entities", &self.model.entity_count())
            .finish()
    }
}

impl Analysis {
    /// Propagation of an impact over the models and the cross-project links
    /// of this analysis (see `structure_model::reach`): the callback of
    /// [`impact::compute_with`].
    pub fn reach(
        &self,
        seeds: &[String],
        propagation: &Propagation,
    ) -> Result<std::collections::BTreeMap<String, u32>, String> {
        let projects: Vec<structure_model::Project> = self
            .models
            .iter()
            .map(|p| structure_model::Project {
                prefix: &p.prefix,
                model: &p.model,
            })
            .collect();
        let links: Vec<(String, String)> = self
            .graph
            .edges
            .iter()
            .filter(|e| e.kind.is_remote())
            .map(|e| (e.from.clone(), e.to.clone()))
            .collect();
        structure_model::reach(&projects, &links, &self.classification, seeds, propagation)
            .map_err(|e| e.to_string())
    }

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
                .filter(|l| crate::lang::has_sources(root, l))
                .cloned()
                .collect();
            Ok(if with_sources.is_empty() {
                vec![first.clone()]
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
        rules_for(&unit.root, &unit.language)?;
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
    let lang = unit.language.clone();
    let mut warnings: Vec<String> = Vec::new();
    let mut metrics = Metrics::default();

    step("building model", 5);
    let t = Instant::now();
    let reuse = !opts.reindex && !opts.exact && from_cache;
    let built = model_build::build(root, &lang, opts, reuse, progress)?;
    warnings.extend(built.warnings);
    let model = built.model;
    let mut graph = built.graph;
    metrics.phase("model", t, Some(&built.note));
    let remote_links = crate::linker::run(&mut graph, false);
    metrics.phase("link", t, None);
    metrics.record_edges(&graph);

    step("classifying", 80);
    let t = Instant::now();
    let rules = rules_for(root, &lang)?;
    let classification = classify_unit(&graph, &rules, &lang);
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
        models: vec![ProjectModel {
            prefix: String::new(),
            model,
        }],
        roots: vec![root.to_path_buf()],
        classification,
        matrix,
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

/// Classification of one unit's graph with its language's rules (see
/// [`rules_for`]), reporting the language and its tier.
pub(super) fn classify_unit(graph: &Graph, rules: &RuleSet, lang: &Language) -> Classification {
    let mut cls = classify(graph, rules, structure_lang::module_separator(lang));
    cls.languages = vec![LanguageReport {
        language: lang.clone(),
        tier: tier_of(lang),
        skipped: 0,
    }];
    cls
}

/// Dedicated when the language has a registry entry with its own rules.
fn tier_of(lang: &Language) -> LanguageTier {
    match crate::lang::pure(lang) {
        Some(f) => f.tier(),
        None => LanguageTier::Generic,
    }
}

/// The language's default rules (the generic ones when the registry has no
/// entry), with the project's [`PROJECT_RULES`] merged on top when present
/// ([`RuleSet::merge`]: its rules first, its layers replacing or added by
/// id), then restricted to `lang` (rules naming other languages are
/// dropped). An unreadable, unparsable or invalid project file is an error
/// naming its path.
fn rules_for(root: &Path, lang: &Language) -> anyhow::Result<RuleSet> {
    let rules = {
        let (toml, name) = match crate::lang::pure(lang) {
            Some(f) => f.default_rules(),
            None => structure_lang::generic_rules(),
        };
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
    Ok(rules.for_language(lang.id()))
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
