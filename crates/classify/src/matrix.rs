//! Quotient graph: symbol-level graph + classification -> layer x domain matrix.

use crate::layers::Layers;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use structure_ir::ir::{EdgeKind, Graph, protocol};
use structure_ir::model::{
    Cell, CellSymbol, CellSymbols, Classification, EdgeGroup, GraphSymbol, LayerDef, LayerId,
    Matrix, Stats, SymbolGraph,
};

/// Cell id of any symbol (lifted to its top-level symbol first).
pub fn cell_of(graph: &Graph, cls: &Classification, symbol_id: &str) -> Option<String> {
    let top = graph.top_level_of(symbol_id)?;
    let p = cls.placements.get(&top.id)?;
    Some(Cell::id_for(&p.layer, &p.domain))
}

/// Cell id of a placement under an id `prefix`: `<prefix><layer>:<domain>`.
/// The empty prefix gives [`Cell::id_for`], the ids of the default lens; other
/// lenses namespace theirs (see `crate::lens`) so ids never collide across lenses.
pub fn prefixed_id(prefix: &str, layer: &LayerId, domain: &str) -> String {
    if prefix.is_empty() {
        Cell::id_for(layer, domain)
    } else {
        format!("{prefix}{}", Cell::id_for(layer, domain))
    }
}

/// Symbol edges lifted to top-level ids, deduped with counts, self-loops and
/// edges with an unresolved endpoint removed. Sorted by (from, to, kind).
pub fn class_edges(graph: &Graph) -> Vec<(String, String, EdgeKind, u32)> {
    let id = |i: usize| graph.symbols[i].id.as_str();
    let mut out = class_edge_indices(graph);
    out.sort_unstable_by(|a, b| (id(a.0), id(a.1), &a.2).cmp(&(id(b.0), id(b.1), &b.2)));
    out.into_iter()
        .map(|(f, t, k, n)| (id(f).to_string(), id(t).to_string(), k, n))
        .collect()
}

/// Symbol id -> index into `graph.symbols` (the last symbol wins on duplicate ids).
pub(crate) fn id_index(graph: &Graph) -> HashMap<&str, usize> {
    graph
        .symbols
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.as_str(), i))
        .collect()
}

/// Index of every symbol's top-level ancestor (itself when it has no
/// container); `None` on a container cycle.
pub(crate) fn top_level_indices(graph: &Graph, by_id: &HashMap<&str, usize>) -> Vec<Option<usize>> {
    let len = graph.symbols.len();
    let mut resolved = vec![None; len];
    let mut done = vec![false; len];
    let mut seen = vec![usize::MAX; len];
    let mut path = Vec::new();
    for start in 0..len {
        if done[start] {
            continue;
        }
        let token = start;
        path.clear();
        let mut cur = start;
        let root = loop {
            if done[cur] {
                break resolved[cur];
            }
            if seen[cur] == token {
                break None;
            }
            seen[cur] = token;
            path.push(cur);
            match graph.symbols[cur]
                .container
                .as_deref()
                .and_then(|c| by_id.get(c))
            {
                Some(&parent) => cur = parent,
                None => break Some(cur),
            }
        };
        for i in path.drain(..) {
            resolved[i] = root;
            done[i] = true;
        }
    }
    resolved
}

/// Project the placed internal symbols and their directed edges into the
/// symbol graph wire shape. Limits are applied after counting the full graph.
pub fn symbol_graph_in(
    graph: &Graph,
    cls: &Classification,
    prefix: &str,
    symbol_limit: usize,
    edge_limit: usize,
) -> SymbolGraph {
    let by_id = id_index(graph);
    let top = top_level_indices(graph, &by_id);
    let cells: Vec<Option<String>> = top
        .iter()
        .map(|top_idx| {
            let top = &graph.symbols[top_idx.as_ref().copied()?];
            if top.id.starts_with("ext:") {
                return None;
            }
            let placement = cls.placements.get(&top.id)?;
            Some(prefixed_id(prefix, &placement.layer, &placement.domain))
        })
        .collect();

    let mut included: Vec<usize> = graph
        .symbols
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            // One node per id: the symbol edges resolve to (`id_index`, last wins).
            let canonical = by_id.get(s.id.as_str()) == Some(&i);
            (canonical && cells[i].is_some() && !s.id.starts_with("ext:")).then_some(i)
        })
        .collect();
    included.sort_unstable_by(|&a, &b| {
        (
            graph.symbols[a].container.is_some(),
            graph.symbols[a].id.as_str(),
        )
            .cmp(&(
                graph.symbols[b].container.is_some(),
                graph.symbols[b].id.as_str(),
            ))
    });
    let total_symbols = included.len();
    let selected: Vec<usize> = included.into_iter().take(symbol_limit).collect();
    let mut selected_indices = HashMap::with_capacity(selected.len());
    let mut symbols = Vec::with_capacity(selected.len());
    for &i in &selected {
        let Some(cell) = cells[i].as_ref() else {
            continue;
        };
        let s = &graph.symbols[i];
        selected_indices.insert(i, symbols.len());
        symbols.push(GraphSymbol {
            id: s.id.clone(),
            name: s.name.clone(),
            kind: s.kind,
            file: s.file.clone(),
            line: s.range.start_line.saturating_add(1),
            cell: cell.clone(),
        });
    }

    let mut counts: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    for edge in &graph.edges {
        let (Some(&from), Some(&to)) = (by_id.get(edge.from.as_str()), by_id.get(edge.to.as_str()))
        else {
            continue;
        };
        if cells[from].is_none()
            || cells[to].is_none()
            || graph.symbols[from].id.starts_with("ext:")
            || graph.symbols[to].id.starts_with("ext:")
            || from == to
        {
            continue;
        }
        let weight = counts.entry((from, to)).or_default();
        *weight = weight.saturating_add(1);
    }
    let total_edges = counts.len();
    let mut groups: BTreeMap<usize, Vec<(usize, u32)>> = BTreeMap::new();
    let mut returned_edges = 0;
    for ((from, to), weight) in counts {
        let (Some(&from), Some(&to)) = (selected_indices.get(&from), selected_indices.get(&to))
        else {
            continue;
        };
        if returned_edges == edge_limit {
            break;
        }
        groups.entry(from).or_default().push((to, weight));
        returned_edges += 1;
    }
    SymbolGraph {
        symbols,
        edges: groups
            .into_iter()
            .map(|(from, mut targets)| {
                targets.sort_unstable_by_key(|(to, _)| *to);
                EdgeGroup { from, targets }
            })
            .collect(),
        total_symbols,
        total_edges,
    }
}

/// `class_edges` on symbol indices (into `graph.symbols`) as
/// (from, to, kind, count), unordered.
fn class_edge_indices(graph: &Graph) -> Vec<(usize, usize, EdgeKind, u32)> {
    let by_id = id_index(graph);
    let top = top_level_indices(graph, &by_id);
    let lift = |id: &str| -> Option<usize> { top[*by_id.get(id)?] };
    // Counted on indices; ids are only ordered and cloned once per distinct edge.
    let mut counts: HashMap<(usize, usize, &EdgeKind), u32> = HashMap::new();
    for e in &graph.edges {
        let (Some(f), Some(t)) = (lift(&e.from), lift(&e.to)) else {
            continue;
        };
        if f == t {
            continue;
        }
        *counts.entry((f, t, &e.kind)).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .map(|((f, t, k), n)| (f, t, k.clone(), n))
        .collect()
}

/// Top-level symbols of the given cells, sorted by (name, id) within a cell and
/// concatenated in the order of `cell_ids`; `limit` symbols from `offset`.
pub fn cell_symbols(
    graph: &Graph,
    cls: &Classification,
    cell_ids: &[String],
    offset: usize,
    limit: usize,
) -> CellSymbols {
    cell_symbols_in(graph, cls, "", cell_ids, offset, limit)
}

/// [`cell_symbols`] for cell ids built with `prefix` (see [`prefixed_id`]).
pub fn cell_symbols_in(
    graph: &Graph,
    cls: &Classification,
    prefix: &str,
    cell_ids: &[String],
    offset: usize,
    limit: usize,
) -> CellSymbols {
    let mut per_cell: HashMap<&str, Vec<CellSymbol>> =
        cell_ids.iter().map(|c| (c.as_str(), Vec::new())).collect();
    for s in graph.symbols.iter().filter(|s| s.container.is_none()) {
        let Some(p) = cls.placements.get(&s.id) else {
            continue;
        };
        let id = prefixed_id(prefix, &p.layer, &p.domain);
        if let Some(v) = per_cell.get_mut(id.as_str()) {
            v.push(CellSymbol {
                id: s.id.clone(),
                name: s.name.clone(),
                file: s.file.clone(),
            });
        }
    }
    let mut total = 0;
    let mut page = Vec::new();
    let mut done: BTreeSet<&str> = BTreeSet::new();
    for id in cell_ids {
        if !done.insert(id.as_str()) {
            continue;
        }
        let Some(mut v) = per_cell.remove(id.as_str()) else {
            continue;
        };
        v.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        let start = offset.saturating_sub(total).min(v.len());
        let room = limit.saturating_sub(page.len());
        total += v.len();
        page.extend(v.into_iter().skip(start).take(room));
    }
    CellSymbols {
        total,
        offset,
        symbols: page,
    }
}

/// Rows follow the order of `layers` (from the rules, see
/// `RuleSet::layers`); a placement on an undefined layer gets a synthetic
/// definition after the known ones.
pub fn build(
    graph: &Graph,
    cls: &Classification,
    layers: &Layers,
    project: &str,
    elapsed_ms: u64,
) -> Matrix {
    build_in(graph, cls, layers, project, elapsed_ms, "")
}

/// [`build`] with cell ids built with `prefix` (see [`prefixed_id`]).
pub fn build_in(
    graph: &Graph,
    cls: &Classification,
    layers: &Layers,
    project: &str,
    elapsed_ms: u64,
    prefix: &str,
) -> Matrix {
    // Keyed by (layer rank, layer id, domain): rows in layer order.
    let mut sizes: BTreeMap<(usize, &str, &str), usize> = BTreeMap::new();
    for s in graph.symbols.iter().filter(|s| s.container.is_none()) {
        if let Some(p) = cls.placements.get(&s.id) {
            let key = (layers.rank(&p.layer), p.layer.as_str(), p.domain.as_str());
            *sizes.entry(key).or_default() += 1;
        }
    }
    let mut layer_defs: Vec<LayerDef> = Vec::new();
    for (_, l, _) in sizes.keys() {
        if layer_defs.last().is_none_or(|d| d.id.as_str() != *l) {
            layer_defs.push(layers.def_or_default(&LayerId::from(*l)));
        }
    }
    let domains: Vec<String> = sizes
        .keys()
        .map(|(_, _, d)| d.to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let cells: Vec<Cell> = sizes
        .into_iter()
        .map(|((_, layer, domain), size)| {
            let layer = LayerId::from(layer);
            Cell {
                id: prefixed_id(prefix, &layer, domain),
                layer,
                domain: domain.to_string(),
                size,
                members: vec![],
            }
        })
        .collect();
    let index: HashMap<&str, usize> = cells
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.as_str(), i))
        .collect();

    // Cell index of every symbol that has a placement (top-level ones).
    let cell_of_symbol: Vec<Option<usize>> = graph
        .symbols
        .iter()
        .map(|s| {
            let p = cls.placements.get(&s.id)?;
            index
                .get(prefixed_id(prefix, &p.layer, &p.domain).as_str())
                .copied()
        })
        .collect();
    let class_edges = class_edge_indices(graph);
    let group = |keep: &dyn Fn(&EdgeKind) -> bool| -> Vec<EdgeGroup> {
        let mut weights: BTreeMap<(usize, usize), u32> = BTreeMap::new();
        for &(f, t, ref kind, n) in &class_edges {
            if !keep(kind) {
                continue;
            }
            let (Some(i), Some(j)) = (cell_of_symbol[f], cell_of_symbol[t]) else {
                continue;
            };
            if i != j {
                *weights.entry((i, j)).or_insert(0) += n;
            }
        }
        let mut groups: Vec<EdgeGroup> = Vec::new();
        for ((from, to), weight) in weights {
            match groups.last_mut() {
                Some(g) if g.from == from => g.targets.push((to, weight)),
                _ => groups.push(EdgeGroup {
                    from,
                    targets: vec![(to, weight)],
                }),
            }
        }
        groups
    };
    let edges = group(&|k| matches!(k, EdgeKind::Call | EdgeKind::Uses));
    // The wire keeps one field per known protocol (see docs/api.md).
    let http_edges = group(&|k| k.protocol() == Some(protocol::HTTP));
    let rpc_edges = group(&|k| k.protocol() == Some(protocol::GWT_RPC));

    let files: BTreeSet<&str> = graph.symbols.iter().map(|s| s.file.as_str()).collect();
    Matrix {
        project: project.to_string(),
        language: graph.language.clone(),
        languages: cls.languages.clone(),
        projects: vec![],
        layers: layer_defs,
        domains,
        cells,
        edges,
        kind_edges: vec![],
        http_edges,
        rpc_edges,
        warnings: vec![],
        generation: 0,
        domain_tree: cls.domain_tree.clone(),
        stats: Stats {
            files: files.len(),
            symbols: graph.symbols.len(),
            edges: graph.edges.len(),
            elapsed_ms,
        },
    }
}

/// Fills `Cell::members` of `m` from `cls`: the ids of the top-level symbols
/// placed in each cell (by layer and domain), sorted. Cells without
/// placements keep an empty list.
pub fn fill_members(m: &mut Matrix, cls: &Classification) {
    let mut by_cell: HashMap<(&LayerId, &str), Vec<&str>> = HashMap::new();
    for (id, p) in &cls.placements {
        by_cell
            .entry((&p.layer, p.domain.as_str()))
            .or_default()
            .push(id.as_str());
    }
    for cell in &mut m.cells {
        cell.members = by_cell
            .get(&(&cell.layer, cell.domain.as_str()))
            .map(|ids| {
                let mut ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
                ids.sort();
                ids
            })
            .unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use structure_ir::ir::{Edge, Language, Range, Symbol, SymbolKind};
    use structure_ir::model::Placement;

    fn sym(id: &str, name: &str, kind: SymbolKind, container: Option<&str>, file: &str) -> Symbol {
        let r = Range {
            start_line: 0,
            start_col: 0,
            end_line: 1,
            end_col: 0,
        };
        Symbol {
            id: id.into(),
            kind,
            name: name.into(),
            container: container.map(Into::into),
            file: file.into(),
            range: r,
            name_range: r,
            annotations: vec![],
            supertypes: vec![],
            ports: vec![],
            package: None,
        }
    }

    fn edge(f: &str, t: &str, kind: EdgeKind) -> Edge {
        Edge {
            from: f.into(),
            to: t.into(),
            kind,
        }
    }

    fn fixture() -> (Graph, Classification) {
        use SymbolKind::*;
        let symbols = vec![
            sym("Ctl", "Ctl", Class, None, "Ctl.java"),
            sym("Ctl#a", "a", Method, Some("Ctl"), "Ctl.java"),
            sym("Ctl2", "Ctl2", Class, None, "Ctl2.java"),
            sym("Svc", "Svc", Class, None, "Svc.java"),
            sym("Svc#m", "m", Method, Some("Svc"), "Svc.java"),
            sym("Svc#n", "n", Method, Some("Svc"), "Svc.java"),
            sym("Aaa", "Aaa", Class, None, "Aaa.java"),
            sym("Repo", "Repo", Class, None, "Repo.java"),
            sym("Repo#q", "q", Method, Some("Repo"), "Repo.java"),
            sym("Repo2", "Repo2", Class, None, "Repo2.java"),
            sym("Orphan", "Orphan", Class, None, "Orphan.java"),
        ];
        let edges = vec![
            edge("Ctl#a", "Svc#m", EdgeKind::Call),
            edge("Ctl#a", "Svc#n", EdgeKind::Call),
            edge("Ctl2", "Svc", EdgeKind::Uses),
            edge("Svc#m", "Repo#q", EdgeKind::Call),
            edge("Svc#m", "Aaa", EdgeKind::Call), // intra-cell
            edge("Svc#m", "ext:HttpClient", EdgeKind::Call),
            edge("Repo", "Svc", EdgeKind::Implements),
            edge("Repo#q", "Svc#m", EdgeKind::Call), // back edge
            edge("Svc#m", "Svc#n", EdgeKind::Call),  // self loop
        ];
        let mut cls = Classification::default();
        for (id, layer, dom) in [
            ("Ctl", LayerId::from("entry"), "account"),
            ("Ctl2", LayerId::from("entry"), "account"),
            ("Svc", LayerId::from("business"), "account"),
            ("Aaa", LayerId::from("business"), "account"),
            ("Repo", LayerId::from("persistence"), "account"),
            ("Repo2", LayerId::from("persistence"), "billing"),
        ] {
            cls.placements.insert(
                id.into(),
                Placement {
                    layer,
                    domain: dom.into(),
                },
            );
        }
        (
            Graph {
                root: ".".into(),
                language: Language::Java,
                symbols,
                edges,
            },
            cls,
        )
    }

    /// Layers declared by the default Java rules.
    fn java_layers() -> Layers {
        let (toml, name) = structure_lang::frontend(&Language::Java)
            .unwrap()
            .default_rules();
        crate::classify::RuleSet::from_embedded(toml, name)
            .unwrap()
            .layers()
    }

    #[test]
    fn rows_follow_the_layer_definitions() {
        let (g, mut cls) = fixture();
        for p in cls.placements.values_mut() {
            if p.layer.as_str() == "business" {
                p.layer = "zzz".into();
            }
        }
        cls.placements.insert(
            "Repo2".into(),
            Placement {
                layer: LayerId::unknown(),
                domain: "billing".into(),
            },
        );
        let def = |id: &str, order| LayerDef {
            id: id.into(),
            label: id.to_uppercase(),
            order,
        };
        let layers = Layers::new([def("entry", 2), def("persistence", 1)]);
        let m = build(&g, &cls, &layers, "p", 0);
        let rows: Vec<(&str, &str)> = m
            .layers
            .iter()
            .map(|d| (d.id.as_str(), d.label.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("persistence", "PERSISTENCE"),
                ("entry", "ENTRY"),
                ("unknown", "unknown"),
                ("zzz", "zzz")
            ]
        );
        let ids: Vec<_> = m.cells.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "persistence:account",
                "entry:account",
                "unknown:billing",
                "zzz:account"
            ]
        );
    }

    #[test]
    fn builds_cells_and_edges() {
        let (g, cls) = fixture();
        let m = build(&g, &cls, &java_layers(), "p", 7);
        let layers: Vec<(&str, &str, u32)> = m
            .layers
            .iter()
            .map(|d| (d.id.as_str(), d.label.as_str(), d.order))
            .collect();
        assert_eq!(
            layers,
            [
                ("entry", "entry", 3),
                ("business", "business", 4),
                ("persistence", "persistence", 5)
            ]
        );
        assert_eq!(m.domains, vec!["account", "billing"]);
        let ids: Vec<_> = m.cells.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "entry:account",
                "business:account",
                "persistence:account",
                "persistence:billing"
            ]
        );
        let biz = &m.cells[1];
        assert_eq!(biz.size, 2);
        let page = cell_symbols(&g, &cls, &["business:account".to_string()], 0, 10);
        assert_eq!(page.total, 2);
        assert_eq!(page.symbols[0].name, "Aaa");
        assert_eq!(page.symbols[1].file, "Svc.java");
        let e: Vec<_> = m
            .edges
            .iter()
            .flat_map(|g| {
                let m = &m;
                g.targets
                    .iter()
                    .map(move |&(t, w)| (m.cells[g.from].id.as_str(), m.cells[t].id.as_str(), w))
            })
            .collect();
        assert_eq!(
            e,
            [
                ("entry:account", "business:account", 3),
                ("business:account", "persistence:account", 1),
                ("persistence:account", "business:account", 1),
            ]
        );
        assert_eq!(m.edges.len(), 3, "one group per source cell");
        assert_eq!(m.stats.files, 7);
        assert_eq!(m.stats.symbols, 11);
        assert_eq!(m.stats.edges, 9);
        assert_eq!(m.stats.elapsed_ms, 7);
        assert_eq!(m.project, "p");
    }

    #[test]
    fn cell_symbols_pages_across_cells() {
        let (g, cls) = fixture();
        let cells: Vec<String> = ["business:account", "entry:account", "business:account"]
            .map(String::from)
            .into();
        let all = cell_symbols(&g, &cls, &cells, 0, 100);
        let m = build(&g, &cls, &java_layers(), "p", 0);
        let want: usize = m.cells[..2].iter().map(|c| c.size).sum();
        assert_eq!(all.total, want, "duplicate cell ids count once");
        assert_eq!(all.symbols.len(), want);
        let p = cell_symbols(&g, &cls, &cells, 1, 1);
        assert_eq!((p.total, p.offset), (want, 1));
        assert_eq!(p.symbols.len(), 1);
        assert_eq!(p.symbols[0].id, all.symbols[1].id);
        assert!(cell_symbols(&g, &cls, &cells, 9, 5).symbols.is_empty());
        assert_eq!(
            cell_symbols(&g, &cls, &["nope:x".to_string()], 0, 5).total,
            0
        );
    }

    #[test]
    fn cell_of_lifts_methods() {
        let (g, cls) = fixture();
        assert_eq!(
            cell_of(&g, &cls, "Svc#m").as_deref(),
            Some("business:account")
        );
        assert_eq!(cell_of(&g, &cls, "Orphan"), None);
        assert_eq!(cell_of(&g, &cls, "ext:x"), None);
    }

    #[test]
    fn symbol_graph_keeps_members_and_counts_directed_symbol_edges() {
        let (mut g, cls) = fixture();
        g.symbols
            .iter_mut()
            .find(|s| s.id == "Svc#m")
            .unwrap()
            .range
            .start_line = 8;
        g.edges.extend([
            edge("Ctl#a", "Svc#m", EdgeKind::Uses),
            edge("Svc#m", "Svc#m", EdgeKind::Call),
            edge("Orphan", "Svc", EdgeKind::Call),
            edge("Svc", "Orphan", EdgeKind::Call),
            edge("Svc#m", "missing", EdgeKind::Call),
        ]);
        let out = symbol_graph_in(&g, &cls, "package/", usize::MAX, usize::MAX);
        assert_eq!(out.total_symbols, 10);
        assert_eq!(out.symbols.len(), 10);
        assert_eq!(out.symbols[0].id, "Aaa");
        let method = out.symbols.iter().find(|s| s.id == "Svc#m").unwrap();
        assert_eq!(method.kind, SymbolKind::Method);
        assert_eq!(method.line, 9);
        assert_eq!(method.cell, "package/business:account");
        let index = |id: &str| out.symbols.iter().position(|s| s.id == id).unwrap();
        let edges: Vec<_> = out
            .edges
            .iter()
            .flat_map(|group| {
                group
                    .targets
                    .iter()
                    .map(move |&(to, weight)| (group.from, to, weight))
            })
            .collect();
        assert!(edges.contains(&(index("Ctl#a"), index("Svc#m"), 2)));
        assert!(edges.iter().all(|(from, to, _)| from != to));
        assert!(
            edges
                .iter()
                .all(|(from, to, _)| *from < out.symbols.len() && *to < out.symbols.len())
        );
        assert_eq!(out.total_edges, edges.len());
    }

    #[test]
    fn symbol_graph_limits_nodes_and_edges_after_counting() {
        let (g, cls) = fixture();
        let few = symbol_graph_in(&g, &cls, "", 3, usize::MAX);
        assert_eq!(few.total_symbols, 10);
        assert_eq!(
            few.symbols
                .iter()
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>(),
            ["Aaa", "Ctl", "Ctl2"]
        );
        let bounded = symbol_graph_in(&g, &cls, "", usize::MAX, 1);
        assert_eq!(bounded.total_edges, 8);
        assert_eq!(
            bounded.edges.iter().map(|g| g.targets.len()).sum::<usize>(),
            1
        );
        assert!(bounded.edges.iter().all(|group| {
            group.from < bounded.symbols.len()
                && group
                    .targets
                    .iter()
                    .all(|(to, _)| *to < bounded.symbols.len())
        }));
    }

    #[test]
    fn symbol_graph_keeps_one_node_per_duplicate_id() {
        let (mut g, cls) = fixture();
        let mut dup = sym("Svc#m", "m", SymbolKind::Method, Some("Svc"), "Other.java");
        dup.range.start_line = 41;
        g.symbols.push(dup);
        let out = symbol_graph_in(&g, &cls, "", usize::MAX, usize::MAX);
        assert_eq!(out.total_symbols, 10);
        let ids: BTreeSet<&str> = out.symbols.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids.len(), out.symbols.len());
        let m = out.symbols.iter().find(|s| s.id == "Svc#m").unwrap();
        assert_eq!(
            (m.file.as_str(), m.line),
            ("Other.java", 42),
            "last wins, as id_index"
        );
        let n = out.symbols.len();
        assert!(
            out.edges
                .iter()
                .all(|e| e.from < n && e.targets.iter().all(|(t, _)| *t < n))
        );
        assert_eq!(
            out.total_edges,
            out.edges.iter().map(|e| e.targets.len()).sum::<usize>()
        );
    }

    #[test]
    fn symbol_graph_drops_symbols_in_container_cycles() {
        let (mut g, cls) = fixture();
        g.symbols
            .iter_mut()
            .find(|s| s.id == "Ctl")
            .unwrap()
            .container = Some("Ctl#a".into());
        let child = g.symbols.iter_mut().find(|s| s.id == "Ctl#a").unwrap();
        child.container = Some("Ctl".into());
        let by_id = id_index(&g);
        let top = top_level_indices(&g, &by_id);
        assert_eq!(top[by_id["Ctl"]], None);
        assert_eq!(top[by_id["Ctl#a"]], None);
        let out = symbol_graph_in(&g, &cls, "", usize::MAX, usize::MAX);
        assert_eq!(out.total_symbols, 8);
        assert!(out.symbols.iter().all(|s| s.id != "Ctl" && s.id != "Ctl#a"));
    }

    #[test]
    fn class_edges_dedupe_and_filter() {
        let (g, _) = fixture();
        let ce = class_edges(&g);
        assert!(ce.contains(&("Ctl".into(), "Svc".into(), EdgeKind::Call, 2)));
        assert!(
            ce.iter()
                .all(|(f, t, _, _)| f != t && !t.starts_with("ext:"))
        );
        // Ctl->Svc, Ctl2->Svc, Svc->Repo, Svc->Aaa, Repo->Svc (impl), Repo->Svc (call)
        assert_eq!(ce.len(), 6);
    }

    #[test]
    fn http_edges_are_kept_apart_from_edges() {
        let (mut g, cls) = fixture();
        g.edges = vec![
            edge("Ctl#a", "Repo#q", EdgeKind::remote(protocol::HTTP)),
            edge("Ctl#a", "Aaa", EdgeKind::remote(protocol::HTTP)),
            edge("Svc#m", "Aaa", EdgeKind::remote(protocol::HTTP)), // intra-cell
        ];
        let m = build(&g, &cls, &java_layers(), "p", 0);
        assert!(m.edges.is_empty());
        let e: Vec<_> = m
            .http_edges
            .iter()
            .flat_map(|g| g.targets.iter().map(move |&(t, w)| (g.from, t, w)))
            .collect();
        let id = |c: &str| m.cells.iter().position(|x| x.id == c).unwrap();
        assert_eq!(
            e,
            [
                (id("entry:account"), id("business:account"), 1),
                (id("entry:account"), id("persistence:account"), 1),
            ]
        );
    }

    #[test]
    fn prefixed_ids_namespace_cells_and_keep_the_rest() {
        let (g, cls) = fixture();
        let plain = build(&g, &cls, &java_layers(), "p", 3);
        let same = build_in(&g, &cls, &java_layers(), "p", 3, "");
        assert_eq!(plain, same, "the empty prefix is the default lens");
        let pre = build_in(&g, &cls, &java_layers(), "p", 3, "x/");
        let ids: Vec<_> = pre.cells.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "x/entry:account",
                "x/business:account",
                "x/persistence:account",
                "x/persistence:billing"
            ]
        );
        assert_eq!(pre.edges, plain.edges, "edges are by cell index");
        // `Cell` doc: the prefix is only on the id; `layer` and `domain` stay
        // bare, so the id is never parsed.
        for (p, c) in pre.cells.iter().zip(&plain.cells) {
            assert_eq!((&p.layer, &p.domain, p.size), (&c.layer, &c.domain, c.size));
            assert_eq!(p.id, format!("x/{}", Cell::id_for(&p.layer, &p.domain)));
        }
        let page = cell_symbols_in(&g, &cls, "x/", &["x/business:account".into()], 0, 10);
        assert_eq!(page.total, 2);
        assert_eq!(
            cell_symbols_in(&g, &cls, "x/", &["business:account".into()], 0, 10).total,
            0
        );
    }

    #[test]
    fn json_roundtrip() {
        let (g, cls) = fixture();
        let m = build(&g, &cls, &java_layers(), "p", 1);
        let s = serde_json::to_string(&m).unwrap();
        let back: Matrix = serde_json::from_str(&s).unwrap();
        assert_eq!(m, back);
    }

    /// Duplicate edges are counted, self-edges dropped, and an endpoint
    /// without a placement (or an unknown id) never reaches the matrix.
    #[test]
    fn duplicates_self_edges_and_unclassified_endpoints() {
        use SymbolKind::*;
        let symbols = vec![
            sym("A", "A", Class, None, "A.java"),
            sym("A#m", "m", Method, Some("A"), "A.java"),
            sym("B", "B", Class, None, "B.java"),
            sym("B#n", "n", Method, Some("B"), "B.java"),
            sym("U", "U", Class, None, "U.java"),
        ];
        let edges = vec![
            edge("A#m", "B#n", EdgeKind::Call),
            edge("A#m", "B#n", EdgeKind::Call),
            edge("A", "B", EdgeKind::Call),
            edge("A#m", "B", EdgeKind::Uses),
            edge("B#n", "B", EdgeKind::Uses),   // self
            edge("A", "U", EdgeKind::Uses),     // unclassified endpoint
            edge("A", "ghost", EdgeKind::Uses), // unresolved endpoint
        ];
        let mut cls = Classification::default();
        for (id, layer) in [
            ("A", LayerId::from("entry")),
            ("B", LayerId::from("business")),
        ] {
            cls.placements.insert(
                id.into(),
                Placement {
                    layer,
                    domain: "x".into(),
                },
            );
        }
        let g = Graph {
            root: ".".into(),
            language: Language::Java,
            symbols,
            edges,
        };
        assert_eq!(
            class_edges(&g),
            vec![
                ("A".to_string(), "B".to_string(), EdgeKind::Call, 3),
                ("A".to_string(), "B".to_string(), EdgeKind::Uses, 1),
                ("A".to_string(), "U".to_string(), EdgeKind::Uses, 1),
            ]
        );
        let m = build(&g, &cls, &java_layers(), "p", 0);
        let sizes: Vec<_> = m.cells.iter().map(|c| (c.id.as_str(), c.size)).collect();
        assert_eq!(sizes, [("entry:x", 1), ("business:x", 1)]);
        assert_eq!(m.edges.len(), 1);
        assert_eq!(m.edges[0].from, 0);
        assert_eq!(m.edges[0].targets, vec![(1, 4)]);
    }
}
