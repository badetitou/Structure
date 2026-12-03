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

/// The language classified: the first of the model's languages that
/// Structure knows (a graph holds one language, as before).
pub(crate) fn language(model: &Model) -> Result<Language, StructureError> {
    for l in model.languages() {
        match l.as_str() {
            "java" => return Ok(Language::Java),
            "typescript" | "javascript" => return Ok(Language::TypeScript),
            "pharo" => return Ok(Language::Pharo),
            _ => {}
        }
    }
    Err(StructureError::UnsupportedLanguage(
        model
            .languages()
            .iter()
            .map(|l| l.as_str())
            .collect::<Vec<_>>()
            .join(", "),
    ))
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

/// The classifier's `package` per language, as the frontends wrote it before
/// Model: Java the dotted package (the `Namespace` chain), Pharo the Tonel
/// package directory (nearest namespace), TypeScript the file's directory.
fn package_of(language: Language, e: EntityRef<'_>) -> Option<String> {
    match language {
        Language::Java => java_package(e),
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
    let language = language(model)?;
    let texts: RefCell<HashMap<String, Option<String>>> = RefCell::default();
    let candidates: Vec<EntityRef<'_>> = model
        .entities()
        .filter(|e| !e.external() && symbol_kind(e.kind()).is_some() && e.file().is_some())
        .collect();
    let emitted: HashSet<&str> = candidates.iter().map(|e| e.key()).collect();

    let symbols: Vec<Symbol> = candidates
        .iter()
        .map(|e| {
            let kind = symbol_kind(e.kind()).unwrap_or(SymbolKind::Function);
            let container = if type_kind(e.kind()).is_some() || kind == SymbolKind::Function {
                None
            } else {
                owner_type(*e)
                    .map(|o| o.key())
                    .filter(|k| emitted.contains(k))
                    .map(str::to_string)
            };
            let range = to_range(e.range());
            let name_range = e.name_range().map(|r| to_range(Some(r))).unwrap_or(range);
            let mut annotations = annotations(*e);
            if annotations.is_empty()
                && language == Language::TypeScript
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
            let supertypes = e
                .outgoing()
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

    // Model does not record constructor parameter types, so a class whose
    // methods issue HTTP requests (`http.calls`, which the enricher emits for
    // `HttpClient` receivers only) is taken to use `HttpClient`.
    let http_clients: std::collections::BTreeSet<String> = candidates
        .iter()
        .filter(|e| {
            ports(**e)
                .iter()
                .any(|p| p.protocol == protocol::HTTP && p.role == PortRole::Requires)
        })
        .filter_map(|e| owner_type(*e))
        .filter(|o| emitted.contains(o.key()))
        .map(|o| o.key().to_string())
        .collect();
    let mut edges: Vec<Edge> = model
        .relations()
        .filter_map(|r| {
            let to = r.to();
            let kind = edge_kind(r.kind())?;
            // A relation starts where its nearest symbol is: a parameter's
            // type use is the constructor's, and the classifier takes it for
            // the class.
            let from = std::iter::once(r.from())
                .chain(r.from().ancestors())
                .find(|a| emitted.contains(a.key()))?;
            let to = if emitted.contains(to.key()) {
                to.key().to_string()
            } else if kind == EdgeKind::Uses && type_kind(to.kind()).is_some() {
                // A type outside the project (`HttpClient`): the classifier
                // matches it by name, as the `ext:<Name>` edges of the frontends.
                format!("ext:{}", to.name())
            } else {
                return None;
            };
            Some(Edge {
                from: from.key().to_string(),
                to,
                kind,
            })
        })
        .collect();

    edges.extend(http_clients.into_iter().map(|class| Edge {
        from: class,
        to: "ext:HttpClient".to_string(),
        kind: EdgeKind::Uses,
    }));

    Ok(Graph {
        root: String::new(),
        language,
        symbols,
        edges,
    })
}
