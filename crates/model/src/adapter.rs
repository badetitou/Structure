//! Model → the classifier's input (`structure_ir::ir::Graph`).
//!
//! Keys: a symbol's id is its Model entity key, so placements are keyed by
//! the same keys `Model::by_key` and `Model::entities` give. Only types and
//! callables become symbols; packages, files and external entities are
//! skipped (edges to them are dropped).

use crate::error::StructureError;
use model_core::{EntityKind, EntityRef, Model, RelationKind, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use structure_ir::ir::{
    Edge, EdgeKind, Graph, HttpEndpoint, HttpVerb, Language, Port, PortKey, PortRole, Range,
    RpcCall, Symbol, SymbolKind, protocol,
};

/// The language of an entity: its own, else its nearest ancestor's, else
/// `fallback` (the model's first language).
fn language_of(e: EntityRef<'_>, fallback: &Language) -> Language {
    std::iter::once(e)
        .chain(e.ancestors())
        .find_map(|a| a.language())
        .map(|l| Language::from_id(l.as_str()))
        .unwrap_or_else(|| fallback.clone())
}

/// Whether `e` is a Rust `impl` block (a container named after its type,
/// keyed `<file>/Type:`), which belongs to the type's cell.
fn is_impl(e: EntityRef<'_>) -> bool {
    e.kind_name() == "rust.impl"
}

/// Symbol kind of a type entity, `None` for anything else.
fn type_kind(kind: EntityKind) -> Option<SymbolKind> {
    match kind {
        EntityKind::Class | EntityKind::Struct | EntityKind::TypeAlias => Some(SymbolKind::Class),
        EntityKind::Interface | EntityKind::Trait => Some(SymbolKind::Interface),
        EntityKind::Enum => Some(SymbolKind::Enum),
        _ => None,
    }
}

/// Symbol kind of a symbol-bearing entity, `None` for packages, files...
fn symbol_kind(kind: EntityKind) -> Option<SymbolKind> {
    type_kind(kind).or(match kind {
        EntityKind::Method => Some(SymbolKind::Method),
        EntityKind::Constructor => Some(SymbolKind::Constructor),
        EntityKind::Function => Some(SymbolKind::Function),
        // Variables are annotation and HTTP/RPC facts of the model, not members.
        EntityKind::Field | EntityKind::Property | EntityKind::Constant => Some(SymbolKind::Field),
        _ => None,
    })
}

/// Enclosing type entity of `e`, the owner of a member.
pub(crate) fn owner_type<'m>(e: EntityRef<'m>) -> Option<EntityRef<'m>> {
    e.ancestors().find(|a| type_kind(a.kind()).is_some())
}

/// Dotted Java package of a type: the chain of its `Namespace` ancestors.
/// Model keeps one namespace per directory (`io`, `spring`, `core`,
/// `article`), so the package is the whole chain, not the nearest one.
fn java_package(e: EntityRef<'_>) -> Option<String> {
    let segments: Vec<&str> = e
        .ancestors()
        .filter(|a| a.kind() == EntityKind::Namespace)
        .map(|a| a.name())
        .collect();
    if segments.is_empty() {
        return None;
    }
    Some(segments.into_iter().rev().collect::<Vec<_>>().join("."))
}

/// Rust package of a file: the crate, then its modules, dotted. The crate
/// is named after its directory (the one holding `src`): `crates/core/src/
/// store.rs` is `core.store`; a crate at the project root is `crate`.
/// `lib.rs`, `main.rs` and `mod.rs` name their directory's module. Model
/// carries no `Cargo.toml` data, and the name must not depend on the host
/// reading files.
fn rust_package(file: &str) -> String {
    let parts: Vec<&str> = file.split('/').collect();
    let boundary = parts
        .iter()
        .position(|p| matches!(*p, "src" | "tests" | "benches" | "examples"));
    let last = parts.len().saturating_sub(1);
    let (dir, rest): (&[&str], &[&str]) = match boundary {
        Some(i) if parts[i] == "src" => (&parts[..i], &parts[i + 1..]),
        Some(i) => (&parts[..i], &parts[i..]),
        None => (&parts[..last], &parts[last..]),
    };
    let mut modules: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
    if let Some(last) = modules.pop() {
        let stem = last.strip_suffix(".rs").unwrap_or(&last);
        if !matches!(stem, "lib" | "main" | "mod") {
            modules.push(stem.to_string());
        }
    }
    let name = dir.last().filter(|d| !d.is_empty()).map_or("crate", |d| *d);
    std::iter::once(name.to_string())
        .chain(modules)
        .collect::<Vec<_>>()
        .join(".")
}

/// The classifier's `package` per language, as the frontends wrote it before
/// Model: Java the dotted package (the `Namespace` chain), Pharo the Tonel
/// package directory (nearest namespace), TypeScript the file's directory,
/// Rust the crate then its modules. Any other language: the dotted chain of
/// its `Namespace` ancestors (the directories the Model keeps).
fn package_of(language: &Language, e: EntityRef<'_>) -> Option<String> {
    match language {
        Language::Java | Language::Other(_) => java_package(e),
        Language::Pharo => e
            .ancestors()
            .find(|a| a.kind() == EntityKind::Namespace)
            .map(|a| a.name().to_string())
            .filter(|n| !n.is_empty()),
        Language::TypeScript => e
            .file()?
            .rsplit_once('/')
            .map(|(dir, _)| dir.to_string())
            .filter(|d| !d.is_empty()),
        Language::Rust => e.file().map(rust_package),
    }
}

fn to_range(r: Option<model_core::Range>) -> Range {
    r.map(|r| Range {
        start_line: r.start_line,
        start_col: r.start_col,
        end_line: r.end_line,
        end_col: r.end_col,
    })
    .unwrap_or(Range {
        start_line: 0,
        start_col: 0,
        end_line: 0,
        end_col: 0,
    })
}

fn annotations(e: EntityRef<'_>) -> Vec<String> {
    match e.props().get("annotations") {
        Some(Value::List(items)) => items
            .iter()
            .filter_map(|v| match v {
                Value::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Values of a list property, strings only.
fn strings(e: EntityRef<'_>, key: &str) -> Vec<String> {
    match e.props().get(key) {
        Some(Value::List(items)) => items
            .iter()
            .filter_map(|v| match v {
                Value::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `"GET /users/{id}"` → endpoint; an unknown verb is `ANY`.
fn endpoint(label: &str) -> Option<HttpEndpoint> {
    let (verb, path) = label.split_once(' ')?;
    let verb = match verb {
        "GET" => HttpVerb::Get,
        "POST" => HttpVerb::Post,
        "PUT" => HttpVerb::Put,
        "DELETE" => HttpVerb::Delete,
        "PATCH" => HttpVerb::Patch,
        _ => HttpVerb::Any,
    };
    Some(HttpEndpoint {
        verb,
        path: path.to_string(),
    })
}

/// `"a.b.Service#method/arity"` → GWT RPC call.
fn rpc_call(label: &str) -> Option<RpcCall> {
    let (service, rest) = label.split_once('#')?;
    let (method, arity) = rest.rsplit_once('/')?;
    Some(RpcCall {
        service: service.to_string(),
        method: method.to_string(),
        arity: arity.parse().ok()?,
        maybe: false,
    })
}

/// Cross-project ports of a symbol, from the model's enricher properties:
/// `http.endpoints` (served routes, Java and TypeScript), `http.calls`
/// (TypeScript requests), `rpc.calls` (GWT RPC calls).
fn ports(e: EntityRef<'_>) -> Vec<Port> {
    let mut out = Vec::new();
    for label in strings(e, "http.endpoints") {
        if let Some(ep) = endpoint(&label) {
            out.push(Port::new(
                protocol::HTTP,
                PortRole::Provides,
                PortKey::Endpoint(ep),
            ));
        }
    }
    for label in strings(e, "http.calls") {
        if let Some(ep) = endpoint(&label) {
            out.push(Port::new(
                protocol::HTTP,
                PortRole::Requires,
                PortKey::Endpoint(ep),
            ));
        }
    }
    for label in strings(e, "rpc.calls") {
        if let Some(call) = rpc_call(&label) {
            out.push(Port::new(
                protocol::GWT_RPC,
                PortRole::Requires,
                PortKey::ServiceMethod(call),
            ));
        }
    }
    out
}

fn edge_kind(kind: &RelationKind) -> Option<EdgeKind> {
    match kind {
        RelationKind::Calls => Some(EdgeKind::Call),
        RelationKind::Inherits => Some(EdgeKind::Extends),
        RelationKind::Implements => Some(EdgeKind::Implements),
        RelationKind::References
        | RelationKind::DeclaredType
        | RelationKind::Accesses
        | RelationKind::Throws
        | RelationKind::Overrides => Some(EdgeKind::Uses),
        // Imports and analysis-defined relations are not class-to-class edges.
        RelationKind::Imports | RelationKind::Other(_) => None,
    }
}

/// Decorator names of a TypeScript class: `@Name` on the lines from the
/// contiguous block right above the class (up to a blank line or a `}`/`;`
/// ending) to its name line. Model records decorators only on endpoints, so
/// the classes' `@Component`, `@Injectable`... are read from the source.
fn ts_decorators(text: &str, range: Range, name_line: u32) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }
    let last = (name_line as usize).min(lines.len() - 1);
    let mut first = (range.start_line as usize).min(last);
    while first > 0 {
        let above = lines[first - 1].trim_end();
        if above.trim().is_empty() || above.ends_with(['}', ';']) {
            break;
        }
        first -= 1;
    }
    lines[first..=last]
        .iter()
        .flat_map(|line| line.split('@').skip(1))
        .map(|part| {
            part.chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect::<String>()
        })
        .filter(|name| !name.is_empty())
        .collect()
}

/// Index of `l` in `languages`, added when new.
fn slot(languages: &mut Vec<LanguagePart>, l: &Language) -> usize {
    match languages.iter().position(|p| &p.language == l) {
        Some(i) => i,
        None => {
            languages.push(LanguagePart {
                language: l.clone(),
                skipped: 0,
            });
            languages.len() - 1
        }
    }
}

/// A language present in the graph and what the adapter left out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LanguagePart {
    pub language: Language,
    /// Symbol-bearing entities of this language without a source file.
    pub skipped: usize,
}

/// The graph of a model plus the language of each symbol.
pub(crate) struct Parts {
    /// All languages' symbols and edges (relations across languages kept).
    pub graph: Graph,
    /// Languages with at least one symbol or skipped entity, in model order.
    pub languages: Vec<LanguagePart>,
    /// Index into `languages` of each symbol of `graph.symbols`.
    pub symbol_language: Vec<usize>,
}

/// The classifier's graph of `model`, without source text: TypeScript class
/// decorators are then missing (see [`graph_with`]).
pub fn graph(model: &Model) -> Result<Graph, StructureError> {
    graph_with(model, &|_| None)
}

/// The classifier's graph of `model`. `source` gives a file's text (path
/// relative to the project, `/` separators), read for TypeScript class
/// decorators, which Model does not record as properties.
pub fn graph_with(
    model: &Model,
    source: &dyn Fn(&str) -> Option<String>,
) -> Result<Graph, StructureError> {
    parts(model, source).map(|p| p.graph)
}

/// Where a Rust `impl` block's members belong: the type it is written for.
/// Same file first, then same crate, then the only type of that name; an
/// impl whose type is not found stays a symbol of its own.
fn impl_targets<'m>(model: &'m Model) -> HashMap<&'m str, EntityRef<'m>> {
    let mut types: HashMap<&str, Vec<EntityRef<'m>>> = HashMap::new();
    let mut impls: Vec<EntityRef<'m>> = Vec::new();
    for e in model
        .entities()
        .filter(|e| !e.external() && e.file().is_some())
    {
        if is_impl(e) {
            impls.push(e);
        } else if type_kind(e.kind()).is_some()
            && e.language().is_some_and(|l| l.as_str() == "rust")
        {
            types.entry(e.name()).or_default().push(e);
        }
    }
    let crate_dir = |e: EntityRef<'_>| -> String {
        let file = e.file().unwrap_or_default();
        let parts: Vec<&str> = file.split('/').collect();
        let end = parts
            .iter()
            .position(|p| matches!(*p, "src" | "tests" | "benches" | "examples"))
            .unwrap_or(0);
        parts[..end].join("/")
    };
    let mut out = HashMap::new();
    for imp in impls {
        let Some(candidates) = types.get(imp.name()) else {
            continue;
        };
        let pick = candidates
            .iter()
            .find(|t| t.file() == imp.file())
            .or_else(|| {
                let same: Vec<_> = candidates
                    .iter()
                    .filter(|t| crate_dir(**t) == crate_dir(imp))
                    .collect();
                (same.len() == 1).then(|| same[0])
            })
            .or_else(|| (candidates.len() == 1).then(|| &candidates[0]));
        if let Some(t) = pick {
            out.insert(imp.key(), *t);
        }
    }
    out
}

/// [`graph_with`] and the language of each symbol.
pub(crate) fn parts(
    model: &Model,
    source: &dyn Fn(&str) -> Option<String>,
) -> Result<Parts, StructureError> {
    let fallback = model
        .languages()
        .first()
        .map(|l| Language::from_id(l.as_str()))
        .unwrap_or(Language::Other(String::new()));
    let texts: RefCell<HashMap<String, Option<String>>> = RefCell::default();
    let impl_target = impl_targets(model);
    // Key of the symbol an entity counts as: an impl block is its type.
    let canon = |e: EntityRef<'_>| -> String {
        impl_target
            .get(e.key())
            .map_or_else(|| e.key().to_string(), |t| t.key().to_string())
    };

    let mut languages: Vec<LanguagePart> = Vec::new();
    let mut candidates: Vec<(EntityRef<'_>, Language)> = Vec::new();
    for e in model.entities().filter(|e| !e.external()) {
        if symbol_kind(e.kind()).is_none() || impl_target.contains_key(e.key()) {
            continue;
        }
        let language = language_of(e, &fallback);
        if e.file().is_some() {
            candidates.push((e, language));
        } else {
            let i = slot(&mut languages, &language);
            languages[i].skipped += 1;
        }
    }
    let emitted: HashSet<&str> = candidates.iter().map(|(e, _)| e.key()).collect();

    // Members of each type: the impl blocks folded into it.
    let mut impls_of: HashMap<&str, Vec<EntityRef<'_>>> = HashMap::new();
    for (imp, t) in model
        .entities()
        .filter_map(|e| Some((e, impl_target.get(e.key())?)))
    {
        impls_of.entry(t.key()).or_default().push(imp);
    }

    let mut symbol_language = Vec::with_capacity(candidates.len());
    let symbols: Vec<Symbol> = candidates
        .iter()
        .map(|(e, language)| {
            symbol_language.push(slot(&mut languages, language));
            let kind = symbol_kind(e.kind()).unwrap_or(SymbolKind::Function);
            let container = if type_kind(e.kind()).is_some() || kind == SymbolKind::Function {
                None
            } else {
                owner_type(*e)
                    .map(&canon)
                    .filter(|k| emitted.contains(k.as_str()))
            };
            let range = to_range(e.range());
            let name_range = e.name_range().map(|r| to_range(Some(r))).unwrap_or(range);
            let mut annotations = annotations(*e);
            if annotations.is_empty()
                && *language == Language::TypeScript
                && type_kind(e.kind()).is_some()
                && let Some(file) = e.file()
            {
                let mut texts = texts.borrow_mut();
                let text = texts
                    .entry(file.to_string())
                    .or_insert_with(|| source(file));
                if let Some(text) = text.as_deref() {
                    annotations = ts_decorators(text, range, name_range.start_line);
                }
            }
            let package = package_of(language, *e);
            let supertypes = std::iter::once(*e)
                .chain(impls_of.get(e.key()).into_iter().flatten().copied())
                .flat_map(|o| o.outgoing())
                .filter(|r| matches!(r.kind(), RelationKind::Inherits | RelationKind::Implements))
                .map(|r| r.to().name().to_string())
                .collect();
            Symbol {
                id: e.key().to_string(),
                kind,
                name: e.name().to_string(),
                container,
                file: e.file().unwrap_or_default().to_string(),
                range,
                name_range,
                annotations,
                supertypes,
                package,
                ports: ports(*e),
            }
        })
        .collect();
    if symbols.is_empty() {
        return Err(StructureError::UnsupportedLanguage(
            model
                .languages()
                .iter()
                .map(|l| l.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        ));
    }

    // Model does not record constructor parameter types, so a class whose
    // methods issue HTTP requests (`http.calls`, which the enricher emits for
    // `HttpClient` receivers only) is taken to use `HttpClient`.
    let http_clients: std::collections::BTreeSet<String> = candidates
        .iter()
        .filter(|(e, _)| {
            ports(*e)
                .iter()
                .any(|p| p.protocol == protocol::HTTP && p.role == PortRole::Requires)
        })
        .filter_map(|(e, _)| owner_type(*e))
        .map(&canon)
        .filter(|k| emitted.contains(k.as_str()))
        .collect();
    let mut edges: Vec<Edge> = model
        .relations()
        .filter_map(|r| {
            let to = r.to();
            let kind = edge_kind(r.kind())?;
            // A relation starts where its nearest symbol is: a parameter's
            // type use is the constructor's, and the classifier takes it for
            // the class. An impl block's relations are its type's.
            let from = std::iter::once(r.from())
                .chain(r.from().ancestors())
                .map(canon)
                .find(|k| emitted.contains(k.as_str()))?;
            let to_key = canon(to);
            let to = if emitted.contains(to_key.as_str()) {
                to_key
            } else if kind == EdgeKind::Uses && type_kind(to.kind()).is_some() {
                // A type outside the project (`HttpClient`): the classifier
                // matches it by name, as the `ext:<Name>` edges of the frontends.
                format!("ext:{}", to.name())
            } else {
                return None;
            };
            Some(Edge { from, to, kind })
        })
        .collect();

    edges.extend(http_clients.into_iter().map(|class| Edge {
        from: class,
        to: "ext:HttpClient".to_string(),
        kind: EdgeKind::Uses,
    }));

    // The graph's language: the first model language that has symbols.
    let primary = model
        .languages()
        .iter()
        .map(|l| Language::from_id(l.as_str()))
        .find(|l| {
            languages
                .iter()
                .position(|p| &p.language == l)
                .is_some_and(|i| symbol_language.contains(&i))
        })
        .unwrap_or_else(|| languages[symbol_language[0]].language.clone());
    Ok(Parts {
        graph: Graph {
            root: String::new(),
            language: primary,
            symbols,
            edges,
        },
        languages,
        symbol_language,
    })
}
