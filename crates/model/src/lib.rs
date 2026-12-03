//! Structure as a library over a [`model_core::Model`].
//!
//! The host builds the Model (any frontend, any indexer) and passes it in;
//! this crate does no I/O. [`classify`] places top-level entities into
//! `layer × domain` cells, [`matrix`] and [`graph`] build the views,
//! [`impact()`] propagates seeds over the Model's relations (`model-analysis`)
//! and projects them onto cells.
//!
//! Membership: placements are per top-level type (class, interface, enum,
//! function). A method, field or constructor belongs to the cell of its owner
//! type: the nearest enclosing type entity. Relations of members are
//! aggregated on their owners. A Rust `impl` block is not a type of its own:
//! its methods and relations (`impl Trait for Type` included) count on `Type`.
//!
//! Languages: each entity is classified by the rules of its own language, so a
//! Model of several languages gives one matrix. Rust, Java, TypeScript and
//! Pharo have dedicated rules; any other language gets the generic tier
//! (Model containers, module domains, path-based layers). Which tier each
//! language got is in `Classification::languages` and `Matrix::languages`.
//! [`builtin_rules_for`] gives the built-in rules of every language of a Model.
//!
//! ```no_run
//! use structure_model::{builtin_rules_for, classify, matrix, Lens};
//! # fn host(model: &model_core::Model) -> Result<(), structure_model::StructureError> {
//! let rules = builtin_rules_for(model)?;
//! let cls = classify(model, &rules, Lens::LayerDomain)?;
//! let m = matrix(model, &cls)?;
//! # let _ = m; Ok(()) }
//! ```

mod adapter;
mod api;
mod build;
mod error;
mod impact;
mod rules;

pub use adapter::{graph as to_graph, graph_with as to_graph_with};
pub use build::model_from_sources;

pub use api::{
    GraphOptions, ViewEdge, ViewGraph, ViewNode, classify, classify_with, graph, matrix,
};
pub use error::StructureError;
pub use impact::{ImpactResult, Project, ReachedEntity, impact, impact_kinds, reach};
pub use model_core::Model;
pub use rules::{builtin_rules, builtin_rules_for, parse_rules};

/// Impact options: `Propagation` and its `Direction` (callers/callees), so that
/// callers need not depend on `structure-ir`. `PropagateOptions` is
/// `model-analysis`'s (relation kinds), with its own direction `ModelDirection`.
pub use model_analysis::{Direction as ModelDirection, PropagateOptions};
pub use structure_classify::classify::RuleSet;
/// Wire types of the public surface (serde; TS declarations in `structure-ir`).
pub use structure_classify::lens::Lens;
pub use structure_ir::highlight::{Direction, Propagation};
pub use structure_ir::ir::Language;
pub use structure_ir::model::{
    Cell, Classification, DomainNode, EdgeGroup, ImpactedCell, KindEdge, LanguageReport,
    LanguageTier, LayerDef, LayerId, Matrix, Placement,
};
