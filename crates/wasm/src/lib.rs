//! Pull-request analysis fully in memory, for WebAssembly (no filesystem, git
//! or SCIP). The pure core is [`analyze_pr`]; [`wasm`] is the thin JS glue.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, bail};
use structure_classify::classify::{RuleSet, classify};
use structure_classify::layers::Layers;
use structure_classify::lens::Lens;
use structure_classify::matrix;
use structure_classify::merge::{MergedClassification, append_graph, merge_layers};
use structure_git::changes_from_diff;
use structure_git::impact::{self, FileChange};
use structure_git::patch::{BaseFile, BaseOverrides, PatchError, base_overrides, split_changes};
use structure_ir::ir::{Graph, Language};
use structure_ir::model::{
    Cell, CellSymbols, Classification, Impact, LanguageReport, LanguageTier, Matrix, Project,
    SymbolGraph,
};
use structure_ir::refactor::{BaseSource, Refactorings};
use structure_model::Sources;
use structure_model::refactor::{self, ProjectSide};

#[cfg(test)]
mod sources_ts;
mod wasm;

/// Language of a set of paths (see [`structure_lang::detect_by_paths`]).
pub use structure_lang::detect_by_paths as detect_language;

const MAX_SYMBOL_GRAPH_EDGES: usize = 50_000;

/// Refactoring steps listed at most (`steps_total` counts them all).
const MAX_REFACTORING_STEPS: usize = 500;

/// Whether some frontend reads `path` as a source.
fn is_source(path: &str) -> bool {
    structure_lang::all().iter().any(|f| f.is_source(path))
}

/// The base side of the PR rebuilt from its head sources and `diff`, or why
/// it cannot be (the caller then fetches the base sources and passes them to
/// [`analyze_pr`]).
pub fn base_from_diff(files: &[(String, String)], diff: &str) -> Result<BaseOverrides, PatchError> {
    base_overrides(files, diff, &is_source)
}

/// Where [`analyze_pr`] gets the base side of the PR from.
pub enum BaseInput<'a> {
    /// Rebuilt from the head sources and the diff ([`base_from_diff`]).
    FromDiff,
    /// The base sources, fetched (`(path, content)`).
    Files(&'a [(String, String)]),
}

/// The base of one language, resolved: the changes to apply to the head
/// sources, or the fetched sources.
enum Base<'a> {
    Changes(Vec<(String, Option<String>)>),
    Files(&'a [(String, String)]),
}

impl Base<'_> {
    fn source(&self) -> BaseSource {
        match self {
            Base::Changes(_) => BaseSource::Diff,
            Base::Files(_) => BaseSource::Fetched,
        }
    }
}

/// Result of [`analyze_pr`].
pub struct Analysis {
    pub graph: Graph,
    pub classification: Classification,
    /// Impact of the diff; `matrix` is always `Some`.
    pub impact: Impact,
}

impl Analysis {
    /// Top-level symbols of `cells`, `limit` from `offset`.
    pub fn cell_symbols(&self, cells: &[String], offset: usize, limit: usize) -> CellSymbols {
        matrix::cell_symbols(&self.graph, &self.classification, cells, offset, limit)
    }

    /// Symbol graph in the default lens; `limit` bounds the symbols (and
    /// caps the edges), `None` keeps everything.
    pub fn symbol_graph(&self, limit: Option<usize>) -> SymbolGraph {
        let (symbols, edges) = match limit {
            Some(n) => (n, MAX_SYMBOL_GRAPH_EDGES),
            None => (usize::MAX, usize::MAX),
        };
        matrix::symbol_graph_in(
            &self.graph,
            &self.classification,
            Lens::default().cell_prefix(),
            symbols,
            edges,
        )
    }
}

/// The languages of a set of paths, in registry order: those with at least
/// one source (a path counting for the first frontend of
/// [`structure_lang::all`] that accepts it, as in [`detect_language`]).
/// Fails when no path is a source.
pub fn detect_languages<'a>(
    paths: impl IntoIterator<Item = &'a str>,
) -> anyhow::Result<Vec<Language>> {
    let frontends = structure_lang::all();
    let mut seen = vec![false; frontends.len()];
    for p in paths {
        if let Some(i) = frontends.iter().position(|f| f.is_source(p)) {
            seen[i] = true;
        }
    }
    let langs: Vec<Language> = frontends
        .iter()
        .zip(seen)
        .filter(|(_, s)| *s)
        .map(|(f, _)| f.language())
        .collect();
    if langs.is_empty() {
        // The registry's own "no supported sources: expected ..." error.
        detect_language(std::iter::empty())?;
    }
    Ok(langs)
}

/// One language of the PR analysed alone.
struct Part {
    sources: Sources,
    rules: RuleSet,
    model: structure_model::Model,
    graph: Graph,
    classification: Classification,
    layers: Layers,
    matrix: Matrix,
    warnings: Vec<String>,
}

fn analyze_language(
    lang: &Language,
    project: &str,
    files: &[(String, String)],
) -> anyhow::Result<Part> {
    let warnings = Vec::new();
    let sources =
        Sources::new(lang.clone(), files).with_context(|| format!("parsing {project}"))?;
    let model = sources
        .model()
        .with_context(|| format!("parsing {project}"))?;
    let (toml, name) = match structure_lang::frontend(lang) {
        Some(f) => f.default_rules(),
        None => structure_lang::generic_rules(),
    };
    let rules = RuleSet::from_embedded(toml, name).context("loading default rules")?;
    let (graph, mut classification) = classified(lang, &model, &rules)?;
    classification.languages = vec![LanguageReport {
        language: lang.clone(),
        tier: structure_lang::frontend(lang).map_or(LanguageTier::Generic, |f| f.tier()),
        skipped: 0,
    }];
    let layers = rules.layers();
    let mut matrix = matrix::build(&graph, &classification, &layers, project, 0);
    matrix.warnings = warnings.clone();
    Ok(Part {
        sources,
        rules,
        model,
        graph,
        classification,
        layers,
        matrix,
        warnings,
    })
}

/// The graph and classification of `model` with `rules`.
fn classified(
    lang: &Language,
    model: &structure_model::Model,
    rules: &RuleSet,
) -> anyhow::Result<(Graph, Classification)> {
    let graph = structure_model::to_graph(model)?;
    let cls = classify(&graph, rules, structure_lang::module_separator(lang));
    Ok((graph, cls))
}

/// Cell of the top-level owner of graph symbol `id`; domains under `unit/`
/// in a merged analysis (as [`MergedClassification`] names them).
fn cell_in(graph: &Graph, cls: &Classification, unit: Option<&str>, id: &str) -> Option<String> {
    let top = graph.top_level_of(id)?;
    let p = cls.placements.get(&top.id)?;
    Some(match unit {
        Some(u) => Cell::id_for(&p.layer, &format!("{u}/{}", p.domain)),
        None => Cell::id_for(&p.layer, &p.domain),
    })
}

/// The refactorings of one language between its base and its head (`part`);
/// ids under `<unit>::` and domains under `<unit>/` when `unit` is set.
fn part_refactorings(
    lang: &Language,
    part: &Part,
    base: &Base<'_>,
    unit: Option<&str>,
) -> anyhow::Result<(Refactorings, refactor::Explained)> {
    let base_sources = match base {
        Base::Changes(changes) => part.sources.with_changes(changes)?,
        Base::Files(files) => Sources::new(lang.clone(), files)?,
    };
    let base_model = base_sources.model().context("building the base model")?;
    let (base_graph, base_cls) = classified(lang, &base_model, &part.rules)?;
    let report = refactor::detect(&base_model, &part.model)?;
    let explained = refactor::explained(&report, &base_model, &part.model);
    let before_cell = |key: &str| cell_in(&base_graph, &base_cls, unit, key);
    let after_cell = |key: &str| cell_in(&part.graph, &part.classification, unit, key);
    let before = ProjectSide {
        model: &base_model,
        cell: &before_cell,
    };
    let after = ProjectSide {
        model: &part.model,
        cell: &after_cell,
    };
    let prefix = unit.map_or_else(String::new, |u| format!("{u}::"));
    let mut r = refactor::project(
        &report,
        &before,
        &after,
        &prefix,
        MAX_REFACTORING_STEPS,
        base.source(),
    );
    r.scope = match base.source() {
        BaseSource::Diff => format!("{}; base rebuilt from the diff", r.scope),
        BaseSource::Fetched => format!(
            "{}; base sources fetched (the diff could not rebuild them)",
            r.scope
        ),
    };
    Ok((r, explained))
}

/// Propagation of seeds to the cells they reach (as `structure-highlight`'s).
type Reach<'a> = &'a dyn Fn(
    &[String],
    &structure_ir::highlight::Propagation,
) -> Result<BTreeMap<String, u32>, String>;

/// Head lines (by file, 0-based) explained by one unit's refactorings: the
/// exact steps' spans, and the lines of `diff` that only swap the names of a
/// rename or move. Files under `unit/` in a merged analysis.
fn explained_lines(
    diff: &str,
    explained: &refactor::Explained,
    unit: Option<&str>,
    into: &mut BTreeMap<String, BTreeSet<u32>>,
) {
    let substituted = structure_git::patch::substituted_lines(diff, &explained.renames);
    for (file, lines) in explained.lines.iter().chain(&substituted) {
        let file = match unit {
            Some(u) => format!("{u}/{file}"),
            None => file.clone(),
        };
        into.entry(file).or_default().extend(lines.iter().copied());
    }
}

/// The impact of `changes`, with the lines `explained` by refactorings taken
/// out of the changed seeds; the cells only those lines touch are
/// `refactored_cells`. `line_count` gives a file's length (a change without
/// lines covers the whole file).
#[allow(clippy::too_many_arguments)]
fn impact_without_refactorings(
    graph: &Graph,
    cls: &Classification,
    changes: &[FileChange],
    explained: &BTreeMap<String, BTreeSet<u32>>,
    line_count: &dyn Fn(&str) -> Option<u32>,
    base: &str,
    head: &str,
    reach: Reach<'_>,
) -> Impact {
    let (kept, covered) = split_changes(changes, explained, line_count);
    let mut impact = impact::compute(graph, cls, &kept, base, Some(head), reach);
    if !covered.is_empty() {
        let none = |_: &[String], _: &structure_ir::highlight::Propagation| Ok(BTreeMap::new());
        let touched = impact::compute(graph, cls, &covered, base, Some(head), &none);
        impact.refactored_cells = touched
            .changed_cells
            .into_iter()
            .filter(|c| !impact.changed_cells.contains(c))
            .collect();
    }
    let mut files: Vec<String> = changes.iter().map(|c| c.file.clone()).collect();
    files.sort();
    files.dedup();
    impact.changed_files = files;
    impact
}

/// Number of lines of the file `path` among `files`.
fn line_count(files: &[(String, String)], path: &str) -> Option<u32> {
    let (_, content) = files.iter().find(|(p, _)| p == path)?;
    u32::try_from(content.lines().count()).ok()
}

/// The propagation of an impact over the models of the PR: one entry per
/// project, its graph-id prefix (`""`, or `<unit>::` in a merged analysis).
fn reach_over<'a>(
    models: &'a [(String, structure_model::Model)],
    graph: &'a Graph,
    cls: &'a Classification,
) -> impl Fn(&[String], &structure_ir::highlight::Propagation) -> Result<BTreeMap<String, u32>, String>
+ 'a {
    move |seeds, propagation| {
        let projects: Vec<structure_model::Project> = models
            .iter()
            .map(|(prefix, model)| structure_model::Project { prefix, model })
            .collect();
        let links: Vec<(String, String)> = graph
            .edges
            .iter()
            .filter(|e| e.kind.is_remote())
            .map(|e| (e.from.clone(), e.to.clone()))
            .collect();
        structure_model::reach(&projects, &links, cls, seeds, propagation)
            .map_err(|e| e.to_string())
    }
}

/// Analyse the sources of a PR head (`(path, content)`) against its unified
/// `diff`, with the default rules of each language found
/// ([`detect_languages`]). One language is analysed as one project named
/// `project`. Several are analysed as the desktop analyses a root holding
/// several languages: one unit per language, named `<repo> (<language>)`
/// (`repo` being the last `/` segment of `project`), merged into one graph
/// and matrix (ids `<unit>::<id>`, files `<unit>/<file>`, domains
/// `<unit>/<domain>`, one entry per unit in `matrix.projects`); the diff then
/// applies to every unit and `changed_files` keeps the diff's paths. No
/// cross-language (HTTP, RPC) links are made.
///
/// Refactorings between the base and the head (`impact.refactorings`) need
/// the base side: rebuilt from the diff ([`BaseInput::FromDiff`]), or the
/// fetched base sources. When the base cannot be had or detection fails, the
/// analysis goes on without them and says why in `impact.warnings`.
pub fn analyze_pr(
    files: &[(String, String)],
    diff: &str,
    project: &str,
    base: &str,
    head: &str,
    base_input: BaseInput<'_>,
) -> anyhow::Result<Analysis> {
    let langs = detect_languages(files.iter().map(|(p, _)| p.as_str()))?;
    let changes = changes_from_diff(diff);
    let mut refactor_warnings = Vec::new();
    let base_side = match base_input {
        BaseInput::Files(f) => Some(Base::Files(f)),
        BaseInput::FromDiff => match base_from_diff(files, diff) {
            Ok(o) => Some(Base::Changes(
                o.files
                    .into_iter()
                    .map(|f| match f {
                        BaseFile::Content { path, content } => (path, Some(content)),
                        BaseFile::Absent { path } => (path, None),
                    })
                    .collect(),
            )),
            Err(e) => {
                refactor_warnings.push(format!("refactorings not detected: {e}"));
                None
            }
        },
    };
    let mut explained_by_unit: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    let mut refactorings_of = |lang: &Language, part: &Part, unit: Option<&str>| {
        let base = base_side.as_ref()?;
        match part_refactorings(lang, part, base, unit) {
            Ok((r, explained)) => {
                explained_lines(diff, &explained, unit, &mut explained_by_unit);
                Some(r)
            }
            Err(e) => {
                let unit = unit.map_or_else(String::new, |u| format!(" ({u})"));
                refactor_warnings.push(format!("refactorings not detected{unit}: {e:#}"));
                None
            }
        }
    };
    if let [lang] = langs.as_slice() {
        let part = analyze_language(lang, project, files)?;
        let refactorings = refactorings_of(lang, &part, None);
        let models = vec![(String::new(), part.model)];
        let mut impact = impact_without_refactorings(
            &part.graph,
            &part.classification,
            &changes,
            &explained_by_unit,
            &|file: &str| line_count(files, file),
            base,
            head,
            &reach_over(&models, &part.graph, &part.classification),
        );
        impact.warnings = part.warnings;
        impact.warnings.extend(refactor_warnings);
        impact.matrix = Some(part.matrix);
        impact.refactorings = refactorings;
        return Ok(Analysis {
            graph: part.graph,
            classification: part.classification,
            impact,
        });
    }

    let repo = project.rsplit('/').next().unwrap_or(project);
    let mut names = Vec::with_capacity(langs.len());
    let mut parts = Vec::with_capacity(langs.len());
    let mut unit_refactorings = Vec::new();
    for lang in &langs {
        let name = format!("{repo} ({})", structure_lang::language_id(lang));
        let part =
            analyze_language(lang, project, files).with_context(|| format!("project {name}"))?;
        unit_refactorings.extend(refactorings_of(lang, &part, Some(&name)));
        names.push(name);
        parts.push(part);
    }

    let Some(first) = parts.first() else {
        bail!("no supported sources");
    };
    let mut graph = Graph {
        root: first.graph.root.clone(),
        language: first.graph.language.clone(),
        symbols: vec![],
        edges: vec![],
    };
    let layers = merge_layers(parts.iter().map(|p| &p.layers));
    let mut merged = MergedClassification::default();
    let mut projects = Vec::with_capacity(parts.len());
    let mut warnings = Vec::new();
    let mut models: Vec<(String, structure_model::Model)> = Vec::with_capacity(parts.len());
    for (name, part) in names.iter().zip(parts) {
        models.push((format!("{name}::"), part.model));
        projects.push(Project {
            name: name.clone(),
            root: project.to_string(),
            language: part.graph.language.clone(),
        });
        append_graph(&mut graph, name, part.graph);
        let mut sizes: BTreeMap<String, usize> = BTreeMap::new();
        for c in &part.matrix.cells {
            *sizes.entry(c.domain.clone()).or_default() += c.size;
        }
        merged.add(name, part.classification, sizes);
        warnings.extend(part.warnings.into_iter().map(|w| format!("{name}: {w}")));
    }
    let classification = merged.finish();
    let mut matrix = matrix::build(&graph, &classification, &layers, project, 0);
    matrix.projects = projects;
    matrix.warnings = warnings.clone();

    let unit_changes: Vec<FileChange> = names
        .iter()
        .flat_map(|name| {
            changes.iter().map(move |c| FileChange {
                file: format!("{name}/{}", c.file),
                lines: c.lines.clone(),
            })
        })
        .collect();
    let mut impact = impact_without_refactorings(
        &graph,
        &classification,
        &unit_changes,
        &explained_by_unit,
        &|file: &str| {
            let rel = names
                .iter()
                .find_map(|n| file.strip_prefix(n.as_str())?.strip_prefix('/'))?;
            line_count(files, rel)
        },
        base,
        head,
        &reach_over(&models, &graph, &classification),
    );
    let mut changed: Vec<String> = changes.into_iter().map(|c| c.file).collect();
    changed.sort();
    changed.dedup();
    impact.changed_files = changed;
    impact.warnings = warnings;
    impact.warnings.extend(refactor_warnings);
    impact.matrix = Some(matrix);
    impact.refactorings = refactor::merge(unit_refactorings);
    Ok(Analysis {
        graph,
        classification,
        impact,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use structure_ir::ir::Language;

    fn f(p: &str, c: &str) -> (String, String) {
        (p.to_string(), c.to_string())
    }

    fn diff_for(path: &str) -> String {
        format!(
            "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,3 +1,3 @@\n a\n-b\n+c\n d\n"
        )
    }

    fn cell_of(a: &Analysis, id: &str) -> String {
        matrix::cell_of(&a.graph, &a.classification, id).expect("cell")
    }

    /// The cell of the symbol whose Model key ends with `suffix` (`p/Svc#`).
    fn cell_named(a: &Analysis, suffix: &str) -> String {
        let id = a
            .graph
            .symbols
            .iter()
            .map(|s| s.id.as_str())
            .find(|id| id.ends_with(suffix))
            .expect("symbol");
        cell_of(a, id)
    }

    #[test]
    fn java_changed_and_impacted() {
        let files = vec![
            f(
                "src/main/java/p/Svc.java",
                "package p;\n@Service\npublic class Svc {\n    public int run() {\n        return 1;\n    }\n}\n",
            ),
            f(
                "src/main/java/p/Ctl.java",
                "package p;\n@RestController\npublic class Ctl {\n    private Svc svc;\n    public int get() {\n        return svc.run();\n    }\n}\n",
            ),
        ];
        let a = analyze_pr(
            &files,
            &diff_for("src/main/java/p/Svc.java"),
            "demo",
            "b",
            "h",
            BaseInput::FromDiff,
        )
        .unwrap();
        let svc = cell_named(&a, "p/Svc#");
        let ctl = cell_named(&a, "p/Ctl#");
        assert_ne!(svc, ctl);
        assert!(a.impact.changed_cells.contains(&svc));
        assert!(a.impact.impacted_cells.iter().any(|c| c.id == ctl));
        let m = a.impact.matrix.as_ref().expect("matrix");
        assert!(!m.cells.is_empty());
        assert_eq!(a.cell_symbols(&[svc], 0, 10).total, 1);
    }

    #[test]
    fn typescript_sample() {
        let files = vec![
            f(
                "src/a.service.ts",
                "export class AService {\n  run(): number {\n    return 1;\n  }\n}\n",
            ),
            f(
                "src/b.component.ts",
                "import { AService } from './a.service';\n@Component({})\nexport class BComponent {\n  constructor(private s: AService) {}\n  go() { return this.s.run(); }\n}\n",
            ),
        ];
        let a = analyze_pr(
            &files,
            &diff_for("src/a.service.ts"),
            "demo",
            "b",
            "h",
            BaseInput::FromDiff,
        )
        .unwrap();
        assert!(!a.impact.changed_cells.is_empty());
        assert!(a.impact.matrix.is_some());
        assert!(!a.impact.impacted_cells.is_empty());
    }

    #[test]
    fn pharo_changed_and_impacted() {
        let files = vec![
            f(
                "src/BaselineOfDemo/BaselineOfDemo.class.st",
                "Class { #name : 'BaselineOfDemo', #superclass : 'BaselineOf', #category : 'BaselineOfDemo' }\n",
            ),
            f(
                "src/Demo-Model/package.st",
                "Package { #name : 'Demo-Model' }\n",
            ),
            f(
                "src/Demo-Model/DmItem.class.st",
                "Class {\n\t#name : 'DmItem',\n\t#superclass : 'Object',\n\t#category : 'Demo-Model'\n}\n\n{ #category : 'accessing' }\nDmItem >> price [\n\t^ 1\n]\n",
            ),
            f(
                "src/Demo-UI/DmPresenter.class.st",
                "Class {\n\t#name : 'DmPresenter',\n\t#superclass : 'SpPresenter',\n\t#category : 'Demo-UI'\n}\n\n{ #category : 'rendering' }\nDmPresenter >> total [\n\t^ DmItem new price\n]\n",
            ),
        ];
        let a = analyze_pr(
            &files,
            &diff_for("src/Demo-Model/DmItem.class.st"),
            "demo",
            "b",
            "h",
            BaseInput::FromDiff,
        )
        .unwrap();
        assert_eq!(a.graph.language, structure_ir::ir::Language::Pharo);
        let item = cell_named(&a, "DmItem#");
        assert!(a.impact.changed_cells.contains(&item));
        assert!(
            a.impact
                .impacted_cells
                .iter()
                .any(|c| c.id == cell_named(&a, "DmPresenter#"))
        );
    }

    #[test]
    fn mixed_picks_majority() {
        let p = [
            "src/P/A.class.st",
            "src/P/B.class.st",
            "src/P/package.st",
            "x.ts",
        ];
        assert_eq!(detect_language(p).unwrap(), Language::Pharo);
        let p = ["a.ts", "b.tsx", "C.java"];
        assert_eq!(detect_language(p).unwrap(), Language::TypeScript);
        let p = ["a.ts", "B.java", "C.java"];
        assert_eq!(detect_language(p).unwrap(), Language::Java);
    }

    #[test]
    fn languages_with_sources_in_registry_order() {
        let p = ["x.ts", "src/P/A.class.st", "B.java", "README.md"];
        assert_eq!(
            detect_languages(p).unwrap(),
            [Language::Java, Language::TypeScript, Language::Pharo]
        );
        assert_eq!(
            detect_languages(["a.ts", "src/P/package.st"]).unwrap(),
            [Language::TypeScript]
        );
        let err = detect_languages(["README.md"]).unwrap_err();
        assert!(err.to_string().contains("no supported sources"), "{err}");
    }

    #[test]
    fn mixed_languages_are_split_and_merged() {
        let files = vec![
            f(
                "back/src/main/java/p/Svc.java",
                "package p;\n@Service\npublic class Svc {\n    public int run() {\n        return 1;\n    }\n}\n",
            ),
            f(
                "back/src/main/java/p/Ctl.java",
                "package p;\n@RestController\npublic class Ctl {\n    private Svc svc;\n    public int get() {\n        return svc.run();\n    }\n}\n",
            ),
            f(
                "front/src/a.service.ts",
                "export class AService {\n  run(): number {\n    return 1;\n  }\n}\n",
            ),
            f(
                "front/src/b.component.ts",
                "import { AService } from './a.service';\n@Component({})\nexport class BComponent {\n  constructor(private s: AService) {}\n  go() { return this.s.run(); }\n}\n",
            ),
        ];
        // The PR only touches the minority language.
        let a = analyze_pr(
            &files,
            &diff_for("front/src/a.service.ts"),
            "owner/demo",
            "b",
            "h",
            BaseInput::FromDiff,
        )
        .unwrap();
        let m = a.impact.matrix.as_ref().expect("matrix");
        assert_eq!(m.project, "owner/demo");
        let projects: Vec<(&str, Language)> = m
            .projects
            .iter()
            .map(|p| (p.name.as_str(), p.language.clone()))
            .collect();
        assert_eq!(
            projects,
            [
                ("demo (java)", Language::Java),
                ("demo (typescript)", Language::TypeScript)
            ]
        );
        assert!(
            a.graph
                .symbols
                .iter()
                .any(|s| s.id == "demo (java)::model java . . p/Svc#")
        );
        assert!(
            a.graph
                .symbols
                .iter()
                .any(|s| s.file == "demo (typescript)/front/src/a.service.ts")
        );
        assert_eq!(a.impact.changed_files, ["front/src/a.service.ts"]);
        let svc_ts = a
            .graph
            .symbols
            .iter()
            .find(|s| s.file.ends_with("a.service.ts") && s.container.is_none())
            .expect("AService");
        let changed = cell_of(&a, &svc_ts.id);
        assert!(changed.contains("demo (typescript)/"), "{changed}");
        assert_eq!(a.impact.changed_cells, [changed]);
        assert!(!a.impact.impacted_cells.is_empty());
        let java_cell = cell_of(&a, "demo (java)::model java . . p/Svc#");
        assert!(!a.impact.impacted_cells.iter().any(|c| c.id == java_cell));
        assert!(m.cells.iter().any(|c| c.id == java_cell));
    }

    /// A unified diff turning `base` into `head`: one hunk without context
    /// per changed file, new and deleted files with their modes.
    fn diff_between(base: &[(String, String)], head: &[(String, String)]) -> String {
        let lines = |c: &str| c.lines().map(str::to_string).collect::<Vec<_>>();
        let mut out = String::new();
        let mut paths: Vec<&str> = base.iter().chain(head).map(|(p, _)| p.as_str()).collect();
        paths.sort();
        paths.dedup();
        for p in paths {
            let old = base.iter().find(|(b, _)| b == p).map(|(_, c)| lines(c));
            let new = head.iter().find(|(h, _)| h == p).map(|(_, c)| lines(c));
            if old == new {
                continue;
            }
            out.push_str(&format!("diff --git a/{p} b/{p}\n"));
            match (&old, &new) {
                (None, _) => out.push_str("new file mode 100644\n--- /dev/null\n"),
                (_, None) => out.push_str(&format!("deleted file mode 100644\n--- a/{p}\n")),
                _ => out.push_str(&format!("--- a/{p}\n")),
            }
            match &new {
                None => out.push_str("+++ /dev/null\n"),
                Some(_) => out.push_str(&format!("+++ b/{p}\n")),
            }
            let (o, n) = (old.unwrap_or_default(), new.unwrap_or_default());
            // One hunk without context: the lines between the common prefix
            // and suffix, as `git diff -U0` would.
            let pre = o.iter().zip(&n).take_while(|(a, b)| a == b).count();
            let suf = o[pre..]
                .iter()
                .rev()
                .zip(n[pre..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            let (o, n) = (&o[pre..o.len() - suf], &n[pre..n.len() - suf]);
            let start = |v: &[String]| if v.is_empty() { pre } else { pre + 1 };
            out.push_str(&format!(
                "@@ -{},{} +{},{} @@\n",
                start(o),
                o.len(),
                start(n),
                n.len()
            ));
            for l in o {
                out.push_str(&format!("-{l}\n"));
            }
            for l in n {
                out.push_str(&format!("+{l}\n"));
            }
        }
        out
    }

    fn java_svc(pkg: &str, method: &str) -> (String, String) {
        let dir = pkg.replace('.', "/");
        f(
            &format!("src/main/java/{dir}/Svc.java"),
            &format!(
                "package {pkg};\n@Service\npublic class Svc {{\n    public int {method}() {{\n        int x = 1;\n        return x + 2;\n    }}\n}}\n"
            ),
        )
    }

    fn java_ctl(method: &str) -> (String, String) {
        f(
            "src/main/java/com/acme/web/Ctl.java",
            &format!(
                "package com.acme.web;\nimport com.acme.order.Svc;\n@RestController\npublic class Ctl {{\n    private Svc svc;\n    public int get() {{\n        return svc.{method}();\n    }}\n}}\n"
            ),
        )
    }

    #[test]
    fn rename_detected_from_the_diff() {
        let base = vec![java_svc("com.acme.order", "run"), java_ctl("run")];
        let head = vec![java_svc("com.acme.order", "execute"), java_ctl("execute")];
        let diff = diff_between(&base, &head);
        assert!(base_from_diff(&head, &diff).is_ok());
        let a = analyze_pr(&head, &diff, "demo", "b", "h", BaseInput::FromDiff).unwrap();
        let r = a.impact.refactorings.as_ref().expect("refactorings");
        assert_eq!(r.base_source, BaseSource::Diff);
        assert!(
            r.scope.contains("base rebuilt from the diff"),
            "{}",
            r.scope
        );
        let rename = r
            .steps
            .iter()
            .find(|s| s.op == ["rename"])
            .unwrap_or_else(|| panic!("{:?}", r.steps));
        let labels: Vec<&str> = rename.roles.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Svc.run", "Svc.execute"]);
        assert!(rename.roles.iter().all(|r| r.cell.is_some()));
        assert!(r.moves.is_empty());
        assert!(a.impact.warnings.is_empty(), "{:?}", a.impact.warnings);
        // The caller only swapped the name: its cell is refactored, not changed.
        let ctl = cell_named(&a, "com/acme/web/Ctl#");
        let svc = cell_named(&a, "com/acme/order/Svc#");
        assert_ne!(ctl, svc);
        assert!(
            a.impact.changed_cells.is_empty(),
            "{:?}",
            a.impact.changed_cells
        );
        assert_eq!(a.impact.refactored_cells, {
            let mut v = vec![ctl, svc];
            v.sort();
            v
        });
        assert!(a.impact.impacted_cells.is_empty());
        assert_eq!(a.impact.changed_files.len(), 2);
    }

    #[test]
    fn a_caller_that_changed_more_than_the_name_stays_changed() {
        let ctl2 = |m: &str, n: u32| {
            f(
                "src/main/java/com/acme/web/Ctl.java",
                &format!(
                    "package com.acme.web;\nimport com.acme.order.Svc;\n@RestController\npublic class Ctl {{\n    private Svc svc;\n    public int get() {{\n        return svc.{m}() + {n};\n    }}\n}}\n"
                ),
            )
        };
        let base = vec![java_svc("com.acme.order", "run"), ctl2("run", 1)];
        let head = vec![java_svc("com.acme.order", "execute"), ctl2("execute", 2)];
        let diff = diff_between(&base, &head);
        let a = analyze_pr(&head, &diff, "demo", "b", "h", BaseInput::FromDiff).unwrap();
        let ctl = cell_named(&a, "com/acme/web/Ctl#");
        let svc = cell_named(&a, "com/acme/order/Svc#");
        assert_eq!(a.impact.changed_cells, [ctl]);
        assert_eq!(a.impact.refactored_cells, [svc]);
    }

    #[test]
    fn class_moved_between_domains_is_one_arrow() {
        let other = f(
            "src/main/java/com/acme/order/Order.java",
            "package com.acme.order;\npublic class Order {}\n",
        );
        let base = vec![java_svc("com.acme.account", "run"), other.clone()];
        let head = vec![java_svc("com.acme.order", "run"), other];
        let diff = diff_between(&base, &head);
        let a = analyze_pr(&head, &diff, "demo", "b", "h", BaseInput::FromDiff).unwrap();
        let r = a.impact.refactorings.as_ref().expect("refactorings");
        assert_eq!(r.moves.len(), 1, "{:?}", r.steps);
        let m = &r.moves[0];
        assert_eq!(m.label, "Svc");
        assert!(m.from.ends_with(":account"), "{}", m.from);
        assert!(m.to.ends_with(":order"), "{}", m.to);
        assert_eq!(cell_named(&a, "com/acme/order/Svc#"), m.to);
        // The moved file is wholly explained by exact steps.
        assert!(
            a.impact.changed_cells.is_empty(),
            "{:?}",
            a.impact.changed_cells
        );
        assert_eq!(a.impact.refactored_cells, std::slice::from_ref(&m.to));
    }

    #[test]
    fn fetched_base_when_the_diff_does_not_apply() {
        let base = vec![java_svc("com.acme.order", "run"), java_ctl("run")];
        let head = vec![java_svc("com.acme.order", "execute"), java_ctl("execute")];
        // A hunk that does not match the head.
        let diff = diff_for("src/main/java/com/acme/web/Ctl.java");
        assert!(matches!(
            base_from_diff(&head, &diff),
            Err(PatchError::Mismatch { .. })
        ));
        let a = analyze_pr(&head, &diff, "demo", "b", "h", BaseInput::FromDiff).unwrap();
        assert!(a.impact.refactorings.is_none());
        assert!(
            a.impact
                .warnings
                .iter()
                .any(|w| w.starts_with("refactorings not detected")),
            "{:?}",
            a.impact.warnings
        );
        let a = analyze_pr(&head, &diff, "demo", "b", "h", BaseInput::Files(&base)).unwrap();
        let r = a.impact.refactorings.as_ref().expect("refactorings");
        assert_eq!(r.base_source, BaseSource::Fetched);
        assert!(r.steps.iter().any(|s| s.op == ["rename"]), "{:?}", r.steps);
    }

    #[test]
    fn merged_languages_prefix_their_refactorings() {
        let ts = |m: &str| {
            f(
                "front/src/a.service.ts",
                &format!(
                    "export class AService {{\n  {m}(): number {{\n    const x = 1;\n    return x + 2;\n  }}\n}}\n"
                ),
            )
        };
        let base = vec![java_svc("com.acme.order", "run"), ts("get")];
        let head = vec![java_svc("com.acme.order", "run"), ts("fetch")];
        let diff = diff_between(&base, &head);
        let a = analyze_pr(&head, &diff, "owner/demo", "b", "h", BaseInput::FromDiff).unwrap();
        let r = a.impact.refactorings.as_ref().expect("refactorings");
        let rename = r
            .steps
            .iter()
            .find(|s| s.op == ["rename"])
            .unwrap_or_else(|| panic!("{:?}", r.steps));
        assert!(
            rename.id.starts_with("demo (typescript)::"),
            "{}",
            rename.id
        );
        let target = &rename.roles[1];
        assert!(
            target.key.starts_with("demo (typescript)::"),
            "{}",
            target.key
        );
        let cell = target.cell.as_deref().expect("cell");
        assert_eq!(cell_of(&a, &target.key), cell);
    }

    #[test]
    fn no_supported_sources() {
        let err = analyze_pr(
            &[f("README.md", "x")],
            "",
            "d",
            "b",
            "h",
            BaseInput::FromDiff,
        )
        .err()
        .expect("error");
        assert!(err.to_string().contains("no supported sources"));
    }
}
