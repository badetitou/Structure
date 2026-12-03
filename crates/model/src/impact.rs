//! Impact: propagation over the relations of each project's Model
//! (`model-analysis`), and over the cross-project links of the graph (HTTP,
//! GWT RPC), projected onto the placed top-level symbols.
//!
//! Ids are the graph's: a project's model keys are the graph ids minus its
//! `prefix` (`""` for one project, `<name>::` in a merged analysis).

use std::collections::{BTreeMap, HashMap, HashSet};

use model_analysis::{Direction, PropagateOptions, Propagation as ModelPropagation};
use model_core::{EntityId, EntityKind, EntityRef, Model, RelationKind};
use structure_ir::highlight::{Direction as ImpactDirection, Propagation};
use structure_ir::model::Classification;

use crate::error::StructureError;

/// One project of an analysis: its model and the prefix of its graph ids.
#[derive(Clone, Copy)]
pub struct Project<'a> {
    pub prefix: &'a str,
    pub model: &'a Model,
}

/// The relations an impact propagates over: the uses and calls of the graph.
pub fn impact_kinds() -> Vec<RelationKind> {
    vec![
        RelationKind::Calls,
        RelationKind::References,
        RelationKind::DeclaredType,
        RelationKind::Accesses,
        RelationKind::Throws,
        RelationKind::Overrides,
        RelationKind::Inherits,
        RelationKind::Implements,
    ]
}

/// The model entity a graph id names, with the project it belongs to.
fn locate(projects: &[Project], id: &str) -> Option<(usize, EntityId)> {
    projects.iter().enumerate().find_map(|(i, p)| {
        let key = id.strip_prefix(p.prefix)?;
        Some((i, p.model.by_key(key)?.id()))
    })
}

/// Kinds of the entities that are graph symbols (classes and their members).
fn is_symbol(kind: EntityKind) -> bool {
    matches!(
        kind,
        EntityKind::Class
            | EntityKind::Interface
            | EntityKind::Enum
            | EntityKind::Struct
            | EntityKind::Trait
            | EntityKind::TypeAlias
            | EntityKind::Method
            | EntityKind::Constructor
            | EntityKind::Function
    )
}

/// The graph ids of the symbols a top-level symbol stands for: itself and its
/// members, recursively. The graph lifts the edges of members to the class, so
/// a class is reached through any of its members' relations.
fn with_members(projects: &[Project], seed: &str, out: &mut Vec<String>) {
    out.push(seed.to_string());
    let Some((pi, e)) = locate(projects, seed) else {
        return;
    };
    let p = projects[pi];
    let Some(entity) = p.model.entity(e) else {
        return;
    };
    let mut todo: Vec<EntityRef> = entity.children().filter(|c| is_symbol(c.kind())).collect();
    while let Some(c) = todo.pop() {
        out.push(format!("{}{}", p.prefix, c.key()));
        todo.extend(c.children().filter(|x| is_symbol(x.kind())));
    }
}

/// Propagates `propagation` from the top-level symbols `seeds` (graph ids).
/// `links` are the cross-project edges `(from, to)` of the graph, read as the
/// model's relations: a caller `from` of `to`.
///
/// Returns the placed top-level symbols reached (graph id, smallest
/// distance), seeds excluded. A reached member counts for its placed
/// ancestor. Without links each project propagates once; with links, the walk
/// goes level by level, one model hop (`max_depth` 1) and one link hop per
/// level, so distances stay exact across projects.
pub fn reach(
    projects: &[Project],
    links: &[(String, String)],
    cls: &Classification,
    seeds: &[String],
    propagation: &Propagation,
) -> Result<BTreeMap<String, u32>, StructureError> {
    let direction = match propagation.direction {
        ImpactDirection::Callers => Direction::Callers,
        ImpactDirection::Callees => Direction::Callees,
        ImpactDirection::None => return Ok(BTreeMap::new()),
    };
    let max = propagation.max_depth.map(|d| d as usize);
    let options = PropagateOptions {
        kinds: impact_kinds(),
        direction,
        max_depth: max,
    };
    let analyse = |model: &Model, seeds: Vec<EntityId>, depth: Option<usize>| {
        let propagation = ModelPropagation {
            seeds,
            options: PropagateOptions {
                max_depth: depth,
                ..options.clone()
            },
        };
        model_analysis::run(&propagation, model)
            .map_err(|e| StructureError::Analysis(format!("{e:#}")))
    };

    // Seeds and their members, all at distance 0.
    let mut seeds_all: Vec<String> = Vec::new();
    for s in seeds {
        with_members(projects, s, &mut seeds_all);
    }
    let seeds = &seeds_all[..];
    // Distances by graph id (seeds at 0).
    let mut dist: HashMap<String, usize> = seeds.iter().map(|s| (s.clone(), 0)).collect();
    if links.is_empty() {
        for p in projects {
            let own: Vec<EntityId> = seeds
                .iter()
                .filter_map(|s| locate(projects, s))
                .filter(|(i, _)| projects[*i].prefix == p.prefix)
                .map(|(_, e)| e)
                .collect();
            if own.is_empty() {
                continue;
            }
            for (e, d) in analyse(p.model, own, max)?.reached() {
                if let Some(ent) = p.model.entity(e) {
                    let id = format!("{}{}", p.prefix, ent.key());
                    let slot = dist.entry(id).or_insert(d);
                    *slot = (*slot).min(d);
                }
            }
        }
    } else {
        // Link successors, in the direction of the propagation.
        let mut next: HashMap<&str, Vec<&str>> = HashMap::new();
        for (from, to) in links {
            match direction {
                Direction::Callers => next.entry(to.as_str()).or_default().push(from),
                _ => next.entry(from.as_str()).or_default().push(to),
            }
        }
        let mut frontier: Vec<String> = seeds.to_vec();
        let mut level = 0usize;
        while !frontier.is_empty() && max.is_none_or(|m| level < m) {
            let mut fresh: Vec<String> = Vec::new();
            for (pi, p) in projects.iter().enumerate() {
                let own: Vec<EntityId> = frontier
                    .iter()
                    .filter_map(|s| locate(projects, s))
                    .filter(|(i, _)| *i == pi)
                    .map(|(_, e)| e)
                    .collect();
                if own.is_empty() {
                    continue;
                }
                for (e, d) in analyse(p.model, own, Some(1))?.reached() {
                    if d != 1 {
                        continue;
                    }
                    if let Some(ent) = p.model.entity(e) {
                        let id = format!("{}{}", p.prefix, ent.key());
                        if !dist.contains_key(&id) {
                            dist.insert(id.clone(), level + 1);
                            fresh.push(id);
                        }
                    }
                }
            }
            for id in &frontier {
                for n in next.get(id.as_str()).into_iter().flatten() {
                    if !dist.contains_key(*n) {
                        dist.insert((*n).to_string(), level + 1);
                        fresh.push((*n).to_string());
                    }
                }
            }
            frontier = fresh;
            level += 1;
        }
    }

    // Project onto the placed top-level symbols of the classification.
    let seed_set: HashSet<&str> = seeds.iter().map(String::as_str).collect();
    let mut best: BTreeMap<String, u32> = BTreeMap::new();
    for (id, &d) in &dist {
        if d == 0 {
            continue;
        }
        let Some((pi, e)) = locate(projects, id) else {
            continue;
        };
        let p = projects[pi];
        let Some(entity) = p.model.entity(e) else {
            continue;
        };
        let top = std::iter::once(entity)
            .chain(entity.ancestors())
            .map(|x| format!("{}{}", p.prefix, x.key()))
            .find(|k| cls.placements.contains_key(k));
        let Some(top) = top.filter(|t| !seed_set.contains(t.as_str())) else {
            continue;
        };
        let d = u32::try_from(d).unwrap_or(u32::MAX);
        best.entry(top)
            .and_modify(|x| *x = (*x).min(d))
            .or_insert(d);
    }
    Ok(best)
}
