//! The public operations: classify, matrix, graph view and impact.

use crate::adapter;
use crate::error::StructureError;
use crate::rules;
use model_core::Model;
use std::collections::{BTreeMap, HashMap};
use structure_classify::classify::RuleSet;
use structure_classify::layers::Layers;
use structure_classify::lens::Lens;
use structure_classify::matrix;
use structure_classify::merge::merge_layers;
use structure_ir::ir::{EdgeKind, Graph, Language, Symbol, SymbolKind};
use structure_ir::model::Classification;
use structure_ir::model::{Cell, KindEdge, LayerId, Matrix};
use structure_ir::model::{DomainNode, LanguageReport, LanguageTier};

/// Places the top-level entities of `model` into cells with `rules`, under
/// `lens`. Each entity is classified by the rules of its own language
/// (`rules.for_language`): a language the rules say nothing about gets the
/// generic ones, and is reported with the `generic` tier. The result carries
/// the rules' layer definitions and the languages classified, so [`matrix`]
/// needs nothing else.
pub fn classify(
    model: &Model,
    rules: &RuleSet,
    lens: Lens,
) -> Result<Classification, StructureError> {
    classify_with(model, rules, lens, &|_| None)
}

/// [`classify`] with a source reader: `source` gives a file's text (path
/// relative to the project, `/` separators, `None` when unavailable). Model
/// records class decorators and annotations of TypeScript nowhere, so
/// `@Component` / `@Injectable` are read from the source, and only for the
/// TypeScript classes the rules could not place otherwise. Without a reader
/// ([`classify`]) those decorators are missing and only name, path and
/// supertype rules place TypeScript classes.
pub fn classify_with(
    model: &Model,
    rules: &RuleSet,
    lens: Lens,
    source: &dyn Fn(&str) -> Option<String>,
) -> Result<Classification, StructureError> {
    let parts = adapter::parts(model, source)?;
    classify_parts(&parts, rules, lens)
}

/// [`classify`] on a graph already read from the model.
fn classify_parts(
    parts: &adapter::Parts,
    rules: &RuleSet,
    lens: Lens,
) -> Result<Classification, StructureError> {
    let graph = &parts.graph;
    let sep = structure_lang::module_separator(&graph.language);
    let mut reports = Vec::new();
    let mut layers = vec![rules.layers()];
    let mut per_language: Vec<(Language, Classification)> = Vec::new();
    let generic = RuleSet::from_embedded(rules::GENERIC.0, rules::GENERIC.1)
        .map_err(|e| StructureError::Rules(format!("{e:#}")))?;
    for (i, part) in parts.languages.iter().enumerate() {
        let id = part.language.id();
        let mut eff = rules.for_language(id);
        let fallback = eff.rules.is_empty();
        if fallback {
            eff = generic.clone().merge(eff);
        }
        let tier = if part.language.is_dedicated() && !fallback {
            LanguageTier::Dedicated
        } else {
            LanguageTier::Generic
        };
        if fallback {
            layers.push(eff.layers());
        }
        let sub;
        let g = if parts.languages.len() == 1 {
            graph
        } else {
            sub = subgraph(parts, i);
            &sub
        };
        if !g.symbols.is_empty() {
            let c = structure_classify::classify::classify(
                g,
                &eff,
                structure_lang::module_separator(&part.language),
            );
            per_language.push((part.language.clone(), c));
        }
        reports.push(LanguageReport {
            language: part.language.clone(),
            tier,
            skipped: part.skipped,
        });
    }
    let base = merge_languages(per_language);
    let mut cls = lens.classification(graph, &base, sep).unwrap_or(base);
    cls.layers = merge_layers(layers.iter()).defs().to_vec();
    cls.languages = reports;
    Ok(cls)
}

/// The symbols of language `i` and the edges between them (plus their
/// `ext:` uses): what the language's rules classify.
fn subgraph(parts: &adapter::Parts, i: usize) -> Graph {
    let symbols: Vec<Symbol> = parts
        .graph
        .symbols
        .iter()
        .zip(&parts.symbol_language)
        .filter(|(_, l)| **l == i)
        .map(|(s, _)| s.clone())
        .collect();
    let ids: std::collections::HashSet<&str> = symbols.iter().map(|s| s.id.as_str()).collect();
    let edges = parts
        .graph
        .edges
        .iter()
        .filter(|e| {
            ids.contains(e.from.as_str())
                && (e.to.starts_with("ext:") || ids.contains(e.to.as_str()))
        })
        .cloned()
        .collect();
    Graph {
        root: String::new(),
        language: parts.languages[i].language.clone(),
        symbols,
        edges,
    }
}

/// One classification from the per-language ones: placements are disjoint
/// (an entity has one language); with several languages the domain tree has
/// one node per language.
fn merge_languages(mut parts: Vec<(Language, Classification)>) -> Classification {
    if parts.len() == 1 {
        return parts.remove(0).1;
    }
    let mut out = Classification::default();
    let mut any_tree = false;
    let mut tree = Vec::new();
    for (language, c) in parts {
        let children = match c.domain_tree {
            Some(t) => {
                any_tree = true;
                t
            }
            None => {
                let mut sizes: BTreeMap<&str, usize> = BTreeMap::new();
                for p in c.placements.values() {
                    *sizes.entry(p.domain.as_str()).or_default() += 1;
                }
                sizes
                    .into_iter()
                    .map(|(d, size)| DomainNode {
                        label: d.to_string(),
                        domain: Some(d.to_string()),
                        size,
                        children: vec![],
                    })
                    .collect()
            }
        };
        tree.push(DomainNode {
            label: language.id().to_string(),
            domain: None,
            size: children.iter().map(|n| n.size).sum(),
            children,
        });
        out.placements.extend(c.placements);
    }
    out.domain_tree = any_tree.then_some(tree);
    out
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
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ViewNode {
    /// Model entity key.
    pub id: String,
    pub name: String,
    /// `class`, `interface`, `enum`, `function`.
    pub kind: String,
    /// `layer:domain` of its placement.
    pub cell: String,
    pub file: String,
    /// 1-based line of the declaration.
    pub line: u32,
}

/// A relation between two nodes, aggregated per kind.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ViewEdge {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub weight: u32,
}

/// Graph of the placed top-level entities with their relations.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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
                kind: kind_label(s.kind).to_string(),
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
