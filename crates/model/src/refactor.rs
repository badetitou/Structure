//! Refactoring detection between two models (`model-refactor`, Model's
//! `model.refactor/1`) and its projection on Structure's cells.
//!
//! [`detect`] runs the engine with the profiles bundled with the frontends;
//! [`project`] turns its report into the [`Refactorings`] wire shape, placing
//! each step's entities in cells through a host-supplied mapping and drawing
//! moves across cells as [`CellMove`]s.

use std::collections::{BTreeMap, BTreeSet};

use model_core::Model;
use model_refactor::ops::{Check, Confidence as OpConfidence, Side as OpSide, Tri};
use model_refactor::{Engine, Profiles, Report};
use structure_ir::refactor::{
    BaseSource, CellMove, Confidence, RefactoringStep, Refactorings, ResidualGroup, Side,
    StepEvidence, StepRole,
};

use crate::error::StructureError;

/// Items listed per residual group; the group's `total` counts them all.
const RESIDUAL_ITEMS: usize = 20;

/// Operators that move an entity to another container: a source and a target
/// in different cells is an architectural move.
const MOVES: [&str; 5] = [
    "move-type",
    "move-member",
    "move-namespace",
    "move-and-rename",
    "move-and-rename-member",
];

/// The refactoring profiles bundled with the frontends (tree-sitter
/// languages and Pharo).
fn profiles() -> Result<Profiles, StructureError> {
    let mut sources: Vec<&str> = model_treesitter::refactor_profiles()
        .iter()
        .map(|(_, json)| *json)
        .collect();
    sources.push(model_lang_pharo::REFACTOR_PROFILE);
    Profiles::from_json_strs(&sources)
        .map_err(|e| StructureError::Analysis(format!("refactoring profiles: {e}")))
}

/// The refactorings that explain `after` given `before`, with the bundled
/// profiles. Both models should carry body fingerprints
/// ([`crate::Sources`] does).
pub fn detect(before: &Model, after: &Model) -> Result<Report, StructureError> {
    Ok(Engine::new(profiles()?).run(before, after))
}

/// One side of a projection: its model, and the cell of a Model key of that
/// side (`None` when the key is not placed, e.g. a namespace).
pub struct ProjectSide<'a> {
    pub model: &'a Model,
    pub cell: &'a dyn Fn(&str) -> Option<String>,
}

impl ProjectSide<'_> {
    /// `Svc.run` for a member, `AccountService` for a type, the path for a file.
    fn label(&self, key: &str) -> String {
        let Some(e) = self.model.by_key(key) else {
            return key.to_string();
        };
        match e.parent().filter(|p| p.kind().is_type()) {
            Some(p) => format!("{}.{}", p.name(), e.name()),
            None => e.name().to_string(),
        }
    }

    /// The cell of `key`, or for an unplaced entity (a namespace, a file) the
    /// most common cell of its descendants (ties: smallest id).
    fn cell_of(&self, key: &str) -> Option<String> {
        if let Some(c) = (self.cell)(key) {
            return Some(c);
        }
        let e = self.model.by_key(key)?;
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut stack: Vec<_> = e.children().collect();
        while let Some(c) = stack.pop() {
            match (self.cell)(c.key()) {
                Some(cell) => *counts.entry(cell).or_default() += 1,
                None => stack.extend(c.children()),
            }
        }
        let best = counts.values().copied().max()?;
        counts.into_iter().find(|(_, n)| *n == best).map(|(c, _)| c)
    }
}

/// How ids of one analysis unit appear in the merged result: `""`, or
/// `<unit>::` in a merged analysis (graph ids and step ids).
fn prefixed(prefix: &str, id: &str) -> String {
    format!("{prefix}{id}")
}

fn confidence(c: OpConfidence) -> Confidence {
    match c {
        OpConfidence::Exact => Confidence::Exact,
        OpConfidence::Likely => Confidence::Likely,
        OpConfidence::Low => Confidence::Low,
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// `report` in Structure's wire shape: keys and step ids under `prefix`,
/// at most `limit` steps (`0` = all), entities placed through `before` and
/// `after`. `base_source` and `scope` are the caller's.
pub fn project(
    report: &Report,
    before: &ProjectSide<'_>,
    after: &ProjectSide<'_>,
    prefix: &str,
    limit: usize,
    base_source: BaseSource,
) -> Refactorings {
    let side_of = |s: OpSide| -> (&ProjectSide<'_>, Side) {
        match s {
            OpSide::Before => (before, Side::Before),
            OpSide::After => (after, Side::After),
            OpSide::Both => (after, Side::Both),
        }
    };
    let shown = if limit == 0 {
        report.steps.len()
    } else {
        limit.min(report.steps.len())
    };
    let mut steps = Vec::with_capacity(shown);
    let mut moves = Vec::new();
    for s in report.steps.iter().take(shown) {
        let id = prefixed(prefix, &s.id);
        let roles: Vec<StepRole> = s
            .roles
            .iter()
            .map(|r| {
                let (ps, side) = side_of(r.side);
                StepRole {
                    role: r.name.clone(),
                    side,
                    key: prefixed(prefix, &r.key),
                    label: ps.label(&r.key),
                    file: r.file.clone(),
                    line: r.range.map(|r| r.start_line),
                    cell: ps.cell_of(&r.key),
                }
            })
            .collect();
        if s.op.iter().any(|o| MOVES.contains(&o.as_str())) {
            let find = |name: &str| roles.iter().find(|r| r.role == name);
            if let (Some(src), Some(dst)) = (find("source"), find("target"))
                && let (Some(from), Some(to)) = (&src.cell, &dst.cell)
                && from != to
            {
                moves.push(CellMove {
                    step: id.clone(),
                    from: from.clone(),
                    to: to.clone(),
                    label: src.label.clone(),
                });
            }
        }
        steps.push(RefactoringStep {
            id,
            op: s.op.iter().map(|o| o.as_str().to_string()).collect(),
            confidence: confidence(s.confidence),
            approximate: s.approximate,
            roles,
            evidence: s
                .evidence
                .iter()
                .map(|e| StepEvidence {
                    kind: e.kind.clone(),
                    shown: e.counted.map(|(n, _)| count(n)),
                    total: e.counted.map(|(_, m)| count(m)),
                    value: e.value,
                })
                .collect(),
            depends_on: s.depends_on.iter().map(|d| prefixed(prefix, d)).collect(),
            preserves_behaviour: match s.preserves_behaviour {
                Tri::True => Some(true),
                Tri::False => Some(false),
                Tri::Unknown => None,
            },
            behaviour_reason: match &s.postconditions {
                Check::Failed(reasons) if s.behaviour_reason.is_empty() => reasons.join("; "),
                _ => s.behaviour_reason.clone(),
            },
        });
    }

    let r = &report.residual;
    let group = |what: &str, items: Vec<String>| ResidualGroup {
        what: what.to_string(),
        total: count(items.len()),
        items: items.into_iter().take(RESIDUAL_ITEMS).collect(),
    };
    let rel = |from: &str, kind: &str, to: &str, ps: &ProjectSide<'_>| {
        format!("{} → {} ({kind})", ps.label(from), ps.label(to))
    };
    let residual = vec![
        group(
            "entities added",
            r.entities_added
                .iter()
                .map(|e| after.label(&e.key))
                .collect(),
        ),
        group(
            "entities removed",
            r.entities_removed
                .iter()
                .map(|e| before.label(&e.key))
                .collect(),
        ),
        group(
            "entities changed",
            r.entities_changed
                .iter()
                .map(|c| format!("{} ({})", after.label(&c.after), c.facets.join(", ")))
                .collect(),
        ),
        group(
            "relations added",
            r.relations_added
                .iter()
                .map(|x| rel(&x.from, &x.kind, &x.to, after))
                .collect(),
        ),
        group(
            "relations removed",
            r.relations_removed
                .iter()
                .map(|x| rel(&x.from, &x.kind, &x.to, before))
                .collect(),
        ),
    ]
    .into_iter()
    .filter(|g| g.total > 0)
    .collect();

    let not_looked_for: BTreeSet<String> = report
        .not_looked_for
        .iter()
        .map(|n| {
            format!(
                "{} ({}): {}",
                n.op.as_str(),
                n.languages.join(", "),
                n.reason
            )
        })
        .collect();
    Refactorings {
        base_source,
        scope: report.scope.clone(),
        steps,
        steps_total: count(report.steps.len()),
        moves,
        residual,
        explained: count(report.explained),
        total: count(report.total),
        not_looked_for: not_looked_for.into_iter().collect(),
        limits: report.limits.clone(),
    }
}

/// What a report explains on the head side, for the impact: the lines
/// (0-based, by file) inside the spans of `exact` steps, and the
/// `(old, new)` names of the renames and moves of confidence `likely` or
/// more (a changed line that only swaps them is explained by the step).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Explained {
    pub lines: BTreeMap<String, BTreeSet<u32>>,
    pub renames: Vec<(String, String)>,
}

/// Names of the namespaces enclosing `e`, outermost first, joined by `.`.
fn qualifier(e: model_core::EntityRef<'_>) -> String {
    let mut names: Vec<String> = e
        .ancestors()
        .filter(|a| a.kind() == model_core::EntityKind::Namespace)
        .map(|a| a.name().replace('/', "."))
        .collect();
    names.reverse();
    names.join(".")
}

/// The head-side explanation of `report` (see [`Explained`]).
pub fn explained(report: &Report, before: &Model, after: &Model) -> Explained {
    let mut out = Explained::default();
    for (file, spans) in &report.spans {
        for &(s, e) in &spans.after {
            out.lines.entry(file.clone()).or_default().extend(s..=e);
        }
    }
    let mut renames = BTreeSet::new();
    for step in &report.steps {
        // Renames and moves only: in extract/inline steps source and target
        // are different entities, and a move-file's names are file names.
        let renaming = step
            .op
            .iter()
            .any(|o| o.as_str() == "rename" || MOVES.contains(&o.as_str()));
        if !renaming || step.confidence < OpConfidence::Likely {
            continue;
        }
        let role = |name: &str, side: OpSide| {
            step.roles
                .iter()
                .find(|r| r.name == name && r.side == side)
                .map(|r| r.key.as_str())
        };
        let (Some(src), Some(dst)) = (
            role("source", OpSide::Before).and_then(|k| before.by_key(k)),
            role("target", OpSide::After).and_then(|k| after.by_key(k)),
        ) else {
            continue;
        };
        let mut add = |o: String, n: String| {
            if !o.is_empty() && !n.is_empty() && o != n {
                renames.insert((o, n));
            }
        };
        add(src.name().to_string(), dst.name().to_string());
        if src.kind().is_type() || src.kind() == model_core::EntityKind::Namespace {
            add(qualifier(src), qualifier(dst));
        } else if let (Some(a), Some(b)) = (src.parent(), dst.parent()) {
            // A member moved to another owner: `A.m()` became `B.m()`.
            add(a.name().to_string(), b.name().to_string());
        }
    }
    out.renames = renames.into_iter().collect();
    out
}

/// Merges the refactorings of several analysis units (already prefixed):
/// lists concatenated, counts summed, residual groups merged by kind,
/// `not_looked_for` and `limits` deduplicated. `None` for no unit.
pub fn merge(parts: Vec<Refactorings>) -> Option<Refactorings> {
    let mut it = parts.into_iter();
    let mut out = it.next()?;
    for p in it {
        out.steps.extend(p.steps);
        out.steps_total += p.steps_total;
        out.moves.extend(p.moves);
        out.explained += p.explained;
        out.total += p.total;
        for g in p.residual {
            match out.residual.iter_mut().find(|o| o.what == g.what) {
                Some(o) => {
                    o.total += g.total;
                    let room = RESIDUAL_ITEMS.saturating_sub(o.items.len());
                    o.items.extend(g.items.into_iter().take(room));
                }
                None => out.residual.push(g),
            }
        }
        out.not_looked_for.extend(p.not_looked_for);
        out.limits.extend(p.limits);
        if out.scope != p.scope {
            out.scope = format!("{}; {}", out.scope, p.scope);
        }
    }
    out.not_looked_for.sort();
    out.not_looked_for.dedup();
    out.limits.sort();
    out.limits.dedup();
    Some(out)
}
