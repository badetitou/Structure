//! The public operations: classify, matrix, graph view and impact.

use crate::adapter;
use crate::error::StructureError;
use model_analysis::{Direction, PropagateOptions, Propagation};
use model_core::{EntityId, Model, RelationKind};
use std::collections::{BTreeMap, HashMap};
use structure_classify::classify::RuleSet;
use structure_classify::layers::Layers;
use structure_classify::lens::Lens;
use structure_classify::matrix;
use structure_ir::ir::{EdgeKind, Graph, Symbol, SymbolKind};
use structure_ir::model::Classification;
use structure_ir::model::{Cell, KindEdge, LayerId, Matrix};

/// Places the top-level entities of `model` into cells with `rules`, under
/// `lens`. The result carries the rules' layer definitions, so [`matrix`]
/// needs nothing else.
pub fn classify(
    model: &Model,
    rules: &RuleSet,
    lens: Lens,
) -> Result<Classification, StructureError> {
    let graph = adapter::graph(model)?;
    let sep = module_separator(graph.language);
    let base = structure_classify::classify::classify(&graph, rules, sep);
    let mut cls = lens.classification(&graph, &base, sep).unwrap_or(base);
    cls.layers = rules.layers().defs().to_vec();
    Ok(cls)
}

fn module_separator(language: structure_ir::ir::Language) -> char {
    use structure_ir::ir::Language::*;
    match language {
        Java | Pharo => '.',
        TypeScript => '/',
    }
}

/// Symbol of a placed top-level key: the key itself. Members resolve to
/// their owner through the graph's containers.
fn owner_key<'g>(index: &HashMap<&'g str, &'g Symbol>, id: &'g str) -> Option<&'g str> {
    let mut cur = *index.get(id)?;
    for _ in 0..=index.len() {
        match cur.container.as_deref().and_then(|c| index.get(c).copied()) {
            Some(parent) => cur = parent,
            None => return Some(cur.id.as_str()),
        }
    }
    None
}

fn symbol_index(graph: &Graph) -> HashMap<&str, &Symbol> {
    graph.symbols.iter().map(|s| (s.id.as_str(), s)).collect()
}

/// `layer:domain` of a placement (the default lens' cell id).
fn placement_cell(cls: &Classification, key: &str) -> Option<(LayerId, String)> {
    cls.placements
        .get(key)
        .map(|p| (p.layer.clone(), p.domain.clone()))
}

/// The layer × domain matrix of a classification, with the membership of
/// every cell and the relation counts between cells, per kind.
pub fn matrix(model: &Model, cls: &Classification) -> Result<Matrix, StructureError> {
    let graph = adapter::graph(model)?;
    let layers = Layers::new(cls.layers.clone());
    let mut m = matrix::build(&graph, cls, &layers, "", 0);

    matrix::fill_members(&mut m, cls);
    let index: HashMap<(LayerId, String), usize> = m
        .cells
        .iter()
        .enumerate()
        .map(|(i, c)| ((c.layer.clone(), c.domain.clone()), i))
        .collect();
    m.kind_edges = kind_edges(&graph, cls, &index);
    Ok(m)
}

fn kind_name(kind: &EdgeKind) -> String {
    match kind {
        EdgeKind::Call => "call".into(),
        EdgeKind::Implements => "implements".into(),
        EdgeKind::Extends => "extends".into(),
        EdgeKind::Uses => "uses".into(),
        EdgeKind::Remote { protocol } => format!("remote:{protocol}"),
    }
}

/// Edges of `graph` aggregated by (source cell, target cell, kind). Member
/// edges count on their owner types.
fn kind_edges(
    graph: &Graph,
    cls: &Classification,
    cells: &HashMap<(LayerId, String), usize>,
) -> Vec<KindEdge> {
    let index = symbol_index(graph);
    let mut counts: BTreeMap<(usize, usize, String), u32> = BTreeMap::new();
    for e in &graph.edges {
        let (Some(from), Some(to)) = (owner_key(&index, &e.from), owner_key(&index, &e.to)) else {
            continue;
        };
        let (Some(fc), Some(tc)) = (placement_cell(cls, from), placement_cell(cls, to)) else {
            continue;
        };
        let (Some(&fi), Some(&ti)) = (cells.get(&fc), cells.get(&tc)) else {
            continue;
        };
        *counts.entry((fi, ti, kind_name(&e.kind))).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|((from, to, kind), weight)| KindEdge {
            from,
            to,
            kind,
            weight,
        })
        .collect()
}

/// Options of a graph view. `None` = no limit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GraphOptions {
    pub max_nodes: Option<usize>,
    pub max_edges: Option<usize>,
}

/// A placed top-level type or callable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewNode {
    /// Model entity key.
    pub id: String,
    pub name: String,
    /// `class`, `interface`, `enum`, `function`.
    pub kind: &'static str,
    /// `layer:domain` of its placement.
    pub cell: String,
    pub file: String,
    /// 1-based line of the declaration.
    pub line: u32,
}

/// A relation between two nodes, aggregated per kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewEdge {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub weight: u32,
}

/// Graph of the placed top-level entities with their relations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewGraph {
    pub nodes: Vec<ViewNode>,
    pub edges: Vec<ViewEdge>,
    /// Placed top-level entities and aggregated edges before limits.
    pub total_nodes: usize,
    pub total_edges: usize,
}

/// Graph view: placed top-level entities as nodes (sorted by key), their
/// relations as edges aggregated by kind; self-loops are dropped.
pub fn graph(
    model: &Model,
    cls: &Classification,
    options: &GraphOptions,
) -> Result<ViewGraph, StructureError> {
    let g = adapter::graph(model)?;
    let index = symbol_index(&g);
    let mut all: Vec<&Symbol> = g
        .symbols
        .iter()
        .filter(|s| s.container.is_none() && cls.placements.contains_key(&s.id))
        .collect();
    all.sort_by(|a, b| a.id.cmp(&b.id));
    let placed: std::collections::HashSet<&str> = all.iter().map(|s| s.id.as_str()).collect();

    let mut counts: BTreeMap<(String, String, String), u32> = BTreeMap::new();
    for e in &g.edges {
        let (Some(from), Some(to)) = (owner_key(&index, &e.from), owner_key(&index, &e.to)) else {
            continue;
        };
        if from == to || !placed.contains(from) || !placed.contains(to) {
            continue;
        }
        *counts
            .entry((from.to_string(), to.to_string(), kind_name(&e.kind)))
            .or_default() += 1;
    }
    let total_nodes = all.len();
    let total_edges = counts.len();
    let node_cap = options.max_nodes.unwrap_or(usize::MAX);
    let nodes: Vec<ViewNode> = all
        .iter()
        .take(node_cap)
        .map(|s| {
            let p = &cls.placements[&s.id];
            ViewNode {
                id: s.id.clone(),
                name: s.name.clone(),
                kind: kind_label(s.kind),
                cell: Cell::id_for(&p.layer, &p.domain),
                file: s.file.clone(),
                line: s.range.start_line + 1,
            }
        })
        .collect();
    let kept: std::collections::HashSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    let edge_cap = options.max_edges.unwrap_or(usize::MAX);
    let edges: Vec<ViewEdge> = counts
        .into_iter()
        .filter(|((f, t, _), _)| kept.contains(f.as_str()) && kept.contains(t.as_str()))
        .take(edge_cap)
        .map(|((from, to, kind), weight)| ViewEdge {
            from,
            to,
            kind,
            weight,
        })
        .collect();
    Ok(ViewGraph {
        nodes,
        edges,
        total_nodes,
        total_edges,
    })
}

fn kind_label(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Class => "class",
        SymbolKind::Interface => "interface",
        SymbolKind::Enum => "enum",
        SymbolKind::Method => "method",
        SymbolKind::Constructor => "constructor",
        SymbolKind::Field => "field",
        SymbolKind::Function => "function",
    }
}

/// The default impact propagation: callers of the seeds over calls,
/// references and interface dispatch (`Overrides`, `Implements`).
pub fn default_impact_options() -> PropagateOptions {
    PropagateOptions {
        kinds: vec![
            RelationKind::Calls,
            RelationKind::References,
            RelationKind::Overrides,
            RelationKind::Implements,
        ],
        direction: Direction::Callers,
        max_depth: None,
    }
}

/// A top-level entity reached by an impact, with its distance from the seeds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImpactedSymbol {
    pub key: String,
    pub distance: usize,
}

/// A cell reached by an impact: the closest of its reached members.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImpactedCell {
    pub id: String,
    pub layer: LayerId,
    pub domain: String,
    pub distance: usize,
}

/// Result of [`impact`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelImpact {
    pub symbols: Vec<ImpactedSymbol>,
    pub cells: Vec<ImpactedCell>,
    /// Seed keys that name no entity of the model.
    pub unresolved: Vec<String>,
}

/// Propagates `seeds` (entity keys) over the Model's relations with
/// `model-analysis`, then projects the reached entities onto the top-level
/// placed entities and their cells.
pub fn impact(
    model: &Model,
    cls: &Classification,
    seeds: &[&str],
    options: &PropagateOptions,
) -> Result<ModelImpact, StructureError> {
    let mut ids: Vec<EntityId> = Vec::new();
    let mut unresolved = Vec::new();
    for s in seeds {
        match model.by_key(s) {
            Some(e) => ids.push(e.id()),
            None => unresolved.push((*s).to_string()),
        }
    }
    let analysis = Propagation {
        seeds: ids,
        options: options.clone(),
    };
    let result = model_analysis::run(&analysis, model)
        .map_err(|e| StructureError::Analysis(format!("{e:#}")))?;

    let mut best: BTreeMap<String, usize> = BTreeMap::new();
    for (id, distance) in result.reached() {
        let Some(e) = model.entity(id) else { continue };
        let top = std::iter::once(e)
            .chain(e.ancestors())
            .find(|x| cls.placements.contains_key(x.key()));
        if let Some(t) = top {
            best.entry(t.key().to_string())
                .and_modify(|d| *d = (*d).min(distance))
                .or_insert(distance);
        }
    }
    let mut cells: BTreeMap<(LayerId, String), usize> = BTreeMap::new();
    for (key, &distance) in &best {
        if let Some((layer, domain)) = placement_cell(cls, key) {
            cells
                .entry((layer, domain))
                .and_modify(|d| *d = (*d).min(distance))
                .or_insert(distance);
        }
    }
    Ok(ModelImpact {
        symbols: best
            .into_iter()
            .map(|(key, distance)| ImpactedSymbol { key, distance })
            .collect(),
        cells: cells
            .into_iter()
            .map(|((layer, domain), distance)| ImpactedCell {
                id: Cell::id_for(&layer, &domain),
                layer,
                domain,
                distance,
            })
            .collect(),
        unresolved,
    })
}
