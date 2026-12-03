//! The GWT RPC linker: links GWT RPC calls (`Requires` ports of protocol
//! `gwt-rpc`, client) to the methods of the classes implementing the service
//! (server) over a graph, merged or not. Services have no `Provides` port:
//! implementations are found from the type hierarchy of the graph (and by
//! name for an interface living in another project or a library), which a
//! frontend cannot know when it parses one root.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::ir::{Edge, EdgeKind, Graph, PortRole, RpcCall, Symbol, SymbolKind, protocol};
use crate::linker::{Linker, LinkerStats};

/// Outcome of [`link_rpc`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RpcLinkStats {
    /// Calls found (every `gwt-rpc` `Requires` port, `maybe` ones aside).
    pub calls: usize,
    /// Calls that became at least one edge.
    pub linked: usize,
    /// Calls to a service that is neither in the graph nor implemented by name.
    pub unresolved_service: usize,
    /// Calls to a known service with no implementation, or none having the method.
    pub no_impl: usize,
    /// Calls on a service nothing says exists (`Foo.Util.getInstance()` with no
    /// `FooAsync` type, no `RemoteService` Foo in the graph): not RPC as far as
    /// we know, left out of every other counter.
    pub maybe_rpc: usize,
    /// Calls not linked, as "caller -> Service#method(arity)".
    pub unmatched: Vec<String>,
}

impl LinkerStats for RpcLinkStats {
    /// Only when the graph has RPC calls.
    fn reported(&self) -> bool {
        self.calls + self.maybe_rpc > 0
    }

    fn summary(&self) -> Vec<String> {
        let mut out = vec![format!(
            "rpc: {}/{} linked, {} no implementation, {} unresolved service",
            self.linked, self.calls, self.no_impl, self.unresolved_service
        )];
        if self.maybe_rpc > 0 {
            out.push(format!(
                "rpc: {} call(s) on an unknown `X.Util.getInstance()` service, not counted",
                self.maybe_rpc
            ));
        }
        out.extend(
            self.unmatched
                .iter()
                .take(20)
                .map(|u| format!("  unmatched: {u}")),
        );
        if self.unmatched.len() > 20 {
            out.push(format!("  ... and {} more", self.unmatched.len() - 20));
        }
        out
    }
}

/// [`link_rpc`] as a [`Linker`]; one root or several.
pub struct RpcLinker;

impl Linker for RpcLinker {
    fn protocol(&self) -> &'static str {
        protocol::GWT_RPC
    }

    fn single_root(&self) -> bool {
        true
    }

    fn link(&self, graph: &Graph) -> (Vec<Edge>, Arc<dyn LinkerStats>) {
        let (edges, stats) = link_rpc(graph);
        (edges, Arc::new(stats))
    }
}

/// GWT RPC calls made by `s`.
fn rpc_calls(s: &Symbol) -> impl Iterator<Item = &RpcCall> {
    s.ports(protocol::GWT_RPC, PortRole::Requires)
        .filter_map(|k| k.as_service_method())
}

struct Index<'g> {
    by_id: HashMap<&'g str, &'g Symbol>,
    /// type -> its direct subtypes
    subs: HashMap<&'g str, Vec<&'g str>>,
    /// type -> its direct supertypes
    supers: HashMap<&'g str, Vec<&'g str>>,
    /// Interface id by qualified name (`pkg.Outer.Name`).
    interfaces_by_name: HashMap<String, &'g str>,
    /// owner type id -> method name -> method id.
    methods: HashMap<&'g str, HashMap<&'g str, &'g str>>,
}

/// Qualified name of a type: its owner's qualified name, else its package
/// (Java) and its simple name.
fn qualified(by_id: &HashMap<&str, &Symbol>, s: &Symbol, depth: u8) -> String {
    let owner = s
        .container
        .as_deref()
        .and_then(|c| by_id.get(c))
        .filter(|_| depth < 8);
    if let Some(owner) = owner {
        return format!("{}.{}", qualified(by_id, owner, depth + 1), s.name);
    }
    match s.package.as_deref() {
        Some(p) if !p.is_empty() => format!("{p}.{}", s.name),
        _ => s.name.clone(),
    }
}

impl<'g> Index<'g> {
    fn new(graph: &'g Graph) -> Self {
        let mut subs: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut supers: HashMap<&str, Vec<&str>> = HashMap::new();
        for e in &graph.edges {
            if matches!(e.kind, EdgeKind::Extends | EdgeKind::Implements) {
                subs.entry(&e.to).or_default().push(&e.from);
                supers.entry(&e.from).or_default().push(&e.to);
            }
        }
        let by_id: HashMap<&str, &Symbol> =
            graph.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
        let mut interfaces_by_name = HashMap::new();
        let mut methods: HashMap<&str, HashMap<&str, &str>> = HashMap::new();
        for s in &graph.symbols {
            match s.kind {
                SymbolKind::Interface => {
                    interfaces_by_name
                        .entry(qualified(&by_id, s, 0))
                        .or_insert(s.id.as_str());
                }
                SymbolKind::Method | SymbolKind::Function => {
                    if let Some(owner) = s.container.as_deref() {
                        methods
                            .entry(owner)
                            .or_default()
                            .entry(s.name.as_str())
                            .or_insert(s.id.as_str());
                    }
                }
                _ => {}
            }
        }
        Index {
            by_id,
            subs,
            supers,
            interfaces_by_name,
            methods,
        }
    }

    /// Interfaces named by `service`: its id, the id inside a project of a
    /// merged graph (`<project>::<id>`), or any interface of that simple name.
    fn interfaces(&self, graph: &'g Graph, service: &str) -> Vec<&'g str> {
        if let Some((id, _)) = self.by_id.get_key_value(service) {
            return vec![*id];
        }
        if let Some(id) = self.interfaces_by_name.get(service) {
            return vec![*id];
        }
        let suffix = format!("::{service}");
        let simple = (!service.contains('.')).then_some(service);
        graph
            .symbols
            .iter()
            .filter(|s| s.kind == SymbolKind::Interface)
            .filter(|s| s.id.ends_with(&suffix) || simple.is_some_and(|n| s.name == n))
            .map(|s| s.id.as_str())
            .collect()
    }

    /// Whether the interface extends `RemoteService`, through parsed interfaces.
    fn is_remote(&self, id: &str) -> bool {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut todo: Vec<&str> = vec![id];
        while let Some(t) = todo.pop() {
            if !seen.insert(t) {
                continue;
            }
            if self
                .by_id
                .get(t)
                .is_some_and(|s| s.supertypes.iter().any(|x| x == "RemoteService"))
            {
                return true;
            }
            todo.extend(self.supers.get(t).into_iter().flatten());
        }
        false
    }

    /// Classes implementing any of `ifaces`, transitively, plus classes whose
    /// unresolved supertype is named like the service. That fallback is for an
    /// interface living in another project (or a library): it never applies to
    /// a class of the same project as a found interface, where an unresolved
    /// supertype of that name is some other type.
    fn implementations(
        &self,
        graph: &'g Graph,
        ifaces: &[&'g str],
        service: &str,
    ) -> BTreeSet<&'g str> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut todo: Vec<&str> = ifaces.to_vec();
        let mut out = BTreeSet::new();
        while let Some(t) = todo.pop() {
            if !seen.insert(t) {
                continue;
            }
            if self
                .by_id
                .get(t)
                .is_some_and(|s| s.kind == SymbolKind::Class)
            {
                out.insert(t);
            }
            todo.extend(self.subs.get(t).into_iter().flatten());
        }
        let project = |id: &str| id.split_once("::").map(|(p, _)| p.to_string());
        let projects: Vec<Option<String>> = ifaces.iter().map(|i| project(i)).collect();
        let simple = service.rsplit("::").next().unwrap_or(service);
        let simple = simple.rsplit(['.', '$']).next().unwrap_or(simple);
        for s in graph
            .symbols
            .iter()
            .filter(|s| s.kind == SymbolKind::Class && s.supertypes.iter().any(|t| t == simple))
        {
            let resolved = self
                .supers
                .get(s.id.as_str())
                .into_iter()
                .flatten()
                .any(|t| self.by_id.get(t).is_some_and(|x| x.name == simple));
            let same_project = projects.contains(&project(&s.id));
            if !resolved && (!same_project || ifaces.is_empty()) {
                out.insert(s.id.as_str());
            }
        }
        out
    }

    /// The method `method` declared by the class or inherited from a
    /// superclass (interface declarations do not count). Matched by name:
    /// GWT services do not overload remote methods, and Model keys carry no
    /// parameter list to tell overloads apart.
    fn find_method(&self, class: &'g str, method: &str) -> Option<&'g str> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut todo: Vec<&str> = vec![class];
        while let Some(c) = todo.pop() {
            if !seen.insert(c) {
                continue;
            }
            if self
                .by_id
                .get(c)
                .is_none_or(|s| s.kind != SymbolKind::Class)
            {
                continue;
            }
            if let Some(id) = self.methods.get(c).and_then(|m| m.get(method)) {
                return Some(*id);
            }
            todo.extend(self.supers.get(c).into_iter().flatten());
        }
        None
    }
}

/// `Remote { gwt-rpc }` edges from each calling symbol to the implementation methods it
/// reaches, plus stats. The `AsyncCallback` parameter is dropped from the
/// arity first (`Impl#m(n-1)`), then kept (`Impl#m(n)`, methods returning a `Request`).
pub fn link_rpc(graph: &Graph) -> (Vec<Edge>, RpcLinkStats) {
    let mut stats = RpcLinkStats::default();
    if graph.symbols.iter().all(|s| rpc_calls(s).next().is_none()) {
        return (vec![], stats);
    }
    let idx = Index::new(graph);
    // (service, maybe) -> (interface found, implementations)
    let mut services: HashMap<(&str, bool), (bool, BTreeSet<&str>)> = HashMap::new();
    let mut pairs: BTreeSet<(&str, &str)> = BTreeSet::new();
    for caller in &graph.symbols {
        for call in rpc_calls(caller) {
            let (found, impls) = services
                .entry((call.service.as_str(), call.maybe))
                .or_insert_with(|| {
                    let mut ifaces = idx.interfaces(graph, &call.service);
                    if call.maybe {
                        ifaces.retain(|i| idx.is_remote(i));
                    }
                    let impls = if call.maybe && ifaces.is_empty() {
                        BTreeSet::new()
                    } else {
                        idx.implementations(graph, &ifaces, &call.service)
                    };
                    (!ifaces.is_empty(), impls)
                });
            if call.maybe && !*found {
                stats.maybe_rpc += 1;
                continue;
            }
            stats.calls += 1;
            let mut targets: BTreeSet<&str> = BTreeSet::new();
            for c in impls.iter() {
                targets.extend(idx.find_method(c, &call.method));
            }
            if targets.is_empty() {
                if *found || !impls.is_empty() {
                    stats.no_impl += 1;
                } else {
                    stats.unresolved_service += 1;
                }
                stats.unmatched.push(format!(
                    "{} -> {}#{}({})",
                    caller.id, call.service, call.method, call.arity
                ));
            } else {
                stats.linked += 1;
                pairs.extend(targets.into_iter().map(|t| (caller.id.as_str(), t)));
            }
        }
    }
    let edges = pairs
        .into_iter()
        .map(|(f, t)| Edge {
            from: f.to_string(),
            to: t.to_string(),
            kind: EdgeKind::remote(protocol::GWT_RPC),
        })
        .collect();
    (edges, stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Language, Port, PortKey, Range};

    fn sym(id: &str, kind: SymbolKind, container: Option<&str>) -> Symbol {
        let r = Range {
            start_line: 0,
            start_col: 0,
            end_line: 1,
            end_col: 0,
        };
        Symbol {
            id: id.into(),
            kind,
            name: id
                .rsplit(['.', '$', '#', ':'])
                .next()
                .unwrap_or(id)
                .split('(')
                .next()
                .unwrap_or(id)
                .into(),
            container: container.map(Into::into),
            file: "f".into(),
            range: r,
            name_range: r,
            annotations: vec![],
            supertypes: vec![],
            package: None,
            ports: vec![],
        }
    }

    fn rpc(c: RpcCall) -> Port {
        Port::new(
            protocol::GWT_RPC,
            PortRole::Requires,
            PortKey::ServiceMethod(c),
        )
    }

    fn call(service: &str, method: &str, arity: u32) -> Port {
        rpc(RpcCall {
            service: service.into(),
            method: method.into(),
            arity,
            maybe: false,
        })
    }

    fn edge(from: &str, to: &str, kind: EdgeKind) -> Edge {
        Edge {
            from: from.into(),
            to: to.into(),
            kind,
        }
    }

    fn graph(symbols: Vec<Symbol>, edges: Vec<Edge>) -> Graph {
        Graph {
            root: ".".into(),
            language: Language::Java,
            symbols,
            edges,
        }
    }

    fn pairs(edges: &[Edge]) -> Vec<(&str, &str)> {
        edges
            .iter()
            .map(|e| (e.from.as_str(), e.to.as_str()))
            .collect()
    }

    fn base() -> Vec<Symbol> {
        vec![
            sym("p.X", SymbolKind::Interface, None),
            sym("p.XImpl", SymbolKind::Class, None),
            sym("p.XImpl#go(1)", SymbolKind::Method, Some("p.XImpl")),
        ]
    }

    #[test]
    fn async_arity_drops_the_callback() {
        let mut syms = base();
        let mut c = sym("c.Cl#run(0)", SymbolKind::Method, None);
        c.ports = vec![call("p.X", "go", 2)];
        syms.push(c);
        let g = graph(syms, vec![edge("p.XImpl", "p.X", EdgeKind::Implements)]);
        let (e, s) = link_rpc(&g);
        assert_eq!(pairs(&e), [("c.Cl#run(0)", "p.XImpl#go(1)")]);
        assert_eq!((s.calls, s.linked), (1, 1));
        assert!(
            e.iter()
                .all(|e| e.kind == EdgeKind::remote(protocol::GWT_RPC))
        );
    }

    #[test]
    fn falls_back_to_the_full_arity() {
        let mut syms = base();
        syms.push(sym("p.XImpl#req(1)", SymbolKind::Method, Some("p.XImpl")));
        let mut c = sym("cl", SymbolKind::Method, None);
        c.ports = vec![call("p.X", "req", 1)];
        syms.push(c);
        let g = graph(syms, vec![edge("p.XImpl", "p.X", EdgeKind::Implements)]);
        assert_eq!(pairs(&link_rpc(&g).0), [("cl", "p.XImpl#req(1)")]);
    }

    #[test]
    fn several_implementations_get_one_edge_each() {
        let mut syms = base();
        syms.push(sym("p.Other", SymbolKind::Class, None));
        syms.push(sym("p.Other#go(1)", SymbolKind::Method, Some("p.Other")));
        // implements through a sub-interface
        syms.push(sym("p.Y", SymbolKind::Interface, None));
        let mut c = sym("cl", SymbolKind::Method, None);
        c.ports = vec![call("p.X", "go", 2), call("p.X", "go", 2)];
        syms.push(c);
        let g = graph(
            syms,
            vec![
                edge("p.XImpl", "p.X", EdgeKind::Implements),
                edge("p.Y", "p.X", EdgeKind::Extends),
                edge("p.Other", "p.Y", EdgeKind::Implements),
            ],
        );
        let (e, s) = link_rpc(&g);
        assert_eq!(
            pairs(&e),
            [("cl", "p.Other#go(1)"), ("cl", "p.XImpl#go(1)")]
        );
        assert_eq!((s.calls, s.linked), (2, 2));
    }

    #[test]
    fn inherited_implementation_method_is_found() {
        let mut syms = vec![
            sym("p.X", SymbolKind::Interface, None),
            sym("p.Base", SymbolKind::Class, None),
            sym("p.Base#go(0)", SymbolKind::Method, Some("p.Base")),
            sym("p.Impl", SymbolKind::Class, None),
        ];
        let mut c = sym("cl", SymbolKind::Method, None);
        c.ports = vec![call("p.X", "go", 1)];
        syms.push(c);
        let g = graph(
            syms,
            vec![
                edge("p.Impl", "p.X", EdgeKind::Implements),
                edge("p.Impl", "p.Base", EdgeKind::Extends),
            ],
        );
        assert_eq!(pairs(&link_rpc(&g).0), [("cl", "p.Base#go(0)")]);
    }

    #[test]
    fn unresolved_service_and_missing_impl_are_reported() {
        let mut syms = base();
        let mut c = sym("cl", SymbolKind::Method, None);
        c.ports = vec![
            call("Nowhere", "go", 1),
            call("p.X", "missing", 1),
            call("p.X", "go", 1),
        ];
        syms.push(c);
        let g = graph(syms, vec![edge("p.XImpl", "p.X", EdgeKind::Implements)]);
        let (e, s) = link_rpc(&g);
        assert_eq!(pairs(&e), [("cl", "p.XImpl#go(1)")]);
        assert_eq!((s.calls, s.linked), (3, 1));
        assert_eq!((s.unresolved_service, s.no_impl), (1, 1));
        assert_eq!(s.unmatched, ["cl -> Nowhere#go(1)", "cl -> p.X#missing(1)"]);
    }

    #[test]
    fn merged_graph_resolves_prefixed_ids_and_unresolved_supertypes() {
        let mut imp = sym("srv::q.Impl", SymbolKind::Class, None);
        imp.supertypes = vec!["X".into()];
        let mut c = sym("web::cl", SymbolKind::Method, None);
        c.ports = vec![call("p.X", "go", 2)];
        let g = graph(
            vec![
                sym("web::p.X", SymbolKind::Interface, None),
                imp,
                sym("srv::q.Impl#go(1)", SymbolKind::Method, Some("srv::q.Impl")),
                c,
            ],
            vec![],
        );
        let (e, s) = link_rpc(&g);
        assert_eq!(pairs(&e), [("web::cl", "srv::q.Impl#go(1)")]);
        assert_eq!(s.linked, 1);
    }

    #[test]
    fn same_simple_name_fallback_skips_unrelated_types_of_the_project() {
        // `p.X` is found; `o.Other` implements some other `X` (unresolved,
        // same project) and must not become an implementation.
        let mut other = sym("o.Other", SymbolKind::Class, None);
        other.supertypes = vec!["X".into()];
        let mut syms = base();
        syms.push(other);
        syms.push(sym("o.Other#go(1)", SymbolKind::Method, Some("o.Other")));
        let mut c = sym("cl", SymbolKind::Method, None);
        c.ports = vec![call("p.X", "go", 2)];
        syms.push(c);
        let g = graph(syms, vec![edge("p.XImpl", "p.X", EdgeKind::Implements)]);
        assert_eq!(pairs(&link_rpc(&g).0), [("cl", "p.XImpl#go(1)")]);
    }

    #[test]
    fn maybe_calls_need_a_remote_service_in_the_graph() {
        let mut maybe = sym("cl", SymbolKind::Method, None);
        maybe.ports = vec![rpc(RpcCall {
            service: "X".into(),
            method: "go".into(),
            arity: 2,
            maybe: true,
        })];
        // `X` exists but is no RemoteService: dropped, counted apart.
        let mut syms = base();
        syms.push(maybe.clone());
        let g = graph(syms, vec![edge("p.XImpl", "p.X", EdgeKind::Implements)]);
        let (e, s) = link_rpc(&g);
        assert!(e.is_empty());
        assert_eq!(
            (s.calls, s.maybe_rpc, s.unresolved_service, s.no_impl),
            (0, 1, 0, 0)
        );
        assert!(s.unmatched.is_empty());
        // Same graph, `X` extends RemoteService: linked.
        let mut syms = base();
        syms[0].supertypes = vec!["RemoteService".into()];
        syms.push(maybe);
        let g = graph(syms, vec![edge("p.XImpl", "p.X", EdgeKind::Implements)]);
        let (e, s) = link_rpc(&g);
        assert_eq!(pairs(&e), [("cl", "p.XImpl#go(1)")]);
        assert_eq!((s.calls, s.linked, s.maybe_rpc), (1, 1, 0));
    }

    #[test]
    fn summary_matches_the_cli_lines() {
        let mut syms = base();
        let mut c = sym("cl", SymbolKind::Method, None);
        c.ports = (0..22).map(|i| call("p.X", &format!("m{i}"), 1)).collect();
        c.ports.push(rpc(RpcCall {
            service: "Y".into(),
            method: "go".into(),
            arity: 1,
            maybe: true,
        }));
        syms.push(c);
        let g = graph(syms, vec![edge("p.XImpl", "p.X", EdgeKind::Implements)]);
        let (_, s) = link_rpc(&g);
        assert!(s.reported());
        let lines = s.summary();
        assert_eq!(lines.len(), 1 + 1 + 20 + 1);
        assert_eq!(
            lines[0],
            "rpc: 0/22 linked, 22 no implementation, 0 unresolved service"
        );
        assert_eq!(
            lines[1],
            "rpc: 1 call(s) on an unknown `X.Util.getInstance()` service, not counted"
        );
        assert_eq!(lines[2], "  unmatched: cl -> p.X#m0(1)");
        assert_eq!(lines[22], "  ... and 2 more");
        assert!(!RpcLinkStats::default().reported());
    }

    #[test]
    fn no_calls_no_work() {
        let g = graph(base(), vec![]);
        let (e, s) = link_rpc(&g);
        assert!(e.is_empty());
        assert_eq!(s, RpcLinkStats::default());
    }
}
