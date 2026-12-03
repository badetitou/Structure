//! Model → the classifier's input (`structure_ir::ir::Graph`).
//!
//! Keys: a symbol's id is its Model entity key, so placements are keyed by
//! the same keys `Model::by_key` and `Model::entities` give. Only types and
//! callables become symbols; packages, files and external entities are
//! skipped (edges to them are dropped).

use crate::error::StructureError;
use model_core::{EntityKind, EntityRef, Model, RelationKind, Value};
use std::collections::HashSet;
use structure_ir::ir::{Edge, EdgeKind, Graph, Language, Range, Symbol, SymbolKind};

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
        EntityKind::Field | EntityKind::Property | EntityKind::Constant | EntityKind::Variable => {
            Some(SymbolKind::Field)
        }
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

/// The classifier's graph of `model`.
pub(crate) fn graph(model: &Model) -> Result<Graph, StructureError> {
    let language = language(model)?;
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
            let package = (language == Language::Java)
                .then(|| java_package(*e))
                .flatten();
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
                name_range: e.name_range().map(|r| to_range(Some(r))).unwrap_or(range),
                annotations: annotations(*e),
                supertypes,
                package,
                ports: Vec::new(),
            }
        })
        .collect();

    let edges: Vec<Edge> = model
        .relations()
        .filter_map(|r| {
            let from = r.from();
            let to = r.to();
            if !emitted.contains(from.key()) || !emitted.contains(to.key()) {
                return None;
            }
            Some(Edge {
                from: from.key().to_string(),
                to: to.key().to_string(),
                kind: edge_kind(r.kind())?,
            })
        })
        .collect();

    Ok(Graph {
        root: String::new(),
        language,
        symbols,
        edges,
    })
}
