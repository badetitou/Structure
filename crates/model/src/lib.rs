//! Structure as a library over a [`model_core::Model`].
//!
//! The host builds the Model (any frontend, any indexer) and passes it in;
//! this crate does no I/O. [`classify`] places top-level entities into
//! `layer × domain` cells, [`matrix`] and [`graph`] build the views,
//! [`impact`] propagates seeds over the Model's relations (`model-analysis`)
//! and projects them onto cells.
//!
//! Membership: placements are per top-level type (class, interface, enum,
//! function). A method, field or constructor belongs to the cell of its owner
//! type: the nearest enclosing type entity. Relations of members are
//! aggregated on their owners.
//!
//! ```no_run
//! use structure_model::{builtin_rules, classify, matrix, Lens, Language};
//! # fn host(model: &model_core::Model) -> Result<(), structure_model::StructureError> {
//! let rules = builtin_rules(Language::Java)?;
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

pub use api::{GraphOptions, ViewEdge, ViewGraph, ViewNode, classify, graph, matrix};
pub use error::StructureError;
pub use impact::{Project, impact_kinds, reach};
pub use model_core::Model;
pub use rules::{builtin_rules, parse_rules};

pub use model_analysis::{Direction, PropagateOptions};
pub use structure_classify::classify::RuleSet;
/// Wire types of the public surface (serde; TS declarations in `structure-ir`).
pub use structure_classify::lens::Lens;
pub use structure_ir::ir::Language;
pub use structure_ir::model::{
    Cell, Classification, DomainNode, EdgeGroup, KindEdge, LayerDef, LayerId, Matrix, Placement,
};
