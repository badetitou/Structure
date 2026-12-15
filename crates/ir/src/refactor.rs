//! Refactorings detected between a pull request's base and head: Model's
//! `model.refactor/1` report (`model-refactor`) in Structure's vocabulary,
//! with the entities of each step placed in `layer × domain` cells.
//!
//! Wording rules (Model's design §4.2): `confidence` and `approximate` are
//! shown as they are (`approximate` implies `confidence != Exact`), counted
//! evidence as "N of M", and `preserves_behaviour` unknown renders as nothing,
//! never as "safe".

use serde::{Deserialize, Serialize};

/// Where the base sources of the comparison came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum BaseSource {
    /// Rebuilt from the head sources and the diff (reverse patch).
    Diff,
    /// Fetched (the diff was incomplete or did not apply).
    Fetched,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    Low,
    Likely,
    Exact,
}

/// Side of the comparison an entity belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Before,
    After,
    Both,
}

/// One entity a step binds (`source`, `target`, `owner`…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct StepRole {
    /// Role name in the operator (`source`, `target`, …).
    pub role: String,
    pub side: Side,
    /// Graph id of the entity on its side (Model key, prefixed in a merged
    /// analysis).
    pub key: String,
    /// Display name (`Svc.run`, `AccountService`).
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub file: Option<String>,
    /// 0-based first line in `file`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub line: Option<u32>,
    /// Cell of the entity's top-level owner on its side (default lens).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cell: Option<String>,
}

/// One fact supporting a step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct StepEvidence {
    pub kind: String,
    /// "N of M" for counted evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub shown: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub total: Option<u32>,
    /// A similarity or score.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub value: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RefactoringStep {
    /// Step id (`s1`; `<unit>::s1` in a merged analysis).
    pub id: String,
    /// Operator ids (`rename`, `move-type`); several for a composite.
    pub op: Vec<String>,
    pub confidence: Confidence,
    pub approximate: bool,
    pub roles: Vec<StepRole>,
    pub evidence: Vec<StepEvidence>,
    pub depends_on: Vec<String>,
    /// `None` = unknown (render nothing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub preserves_behaviour: Option<bool>,
    pub behaviour_reason: String,
}

/// A step that moves an entity from one cell to another: an architectural
/// change, drawn as an arrow between cells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CellMove {
    pub step: String,
    pub from: String,
    pub to: String,
    /// What moved (`AccountService`).
    pub label: String,
}

/// One kind of change the steps do not explain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ResidualGroup {
    /// `entities added`, `relations removed`, …
    pub what: String,
    pub total: u32,
    /// The first items (entity labels, or `from → to` for relations).
    pub items: Vec<String>,
}

/// The refactorings of a pull request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Refactorings {
    pub base_source: BaseSource,
    /// What was searched (models, relations, where the base came from).
    pub scope: String,
    /// The steps, in a dependency order; at most a capped number.
    pub steps: Vec<RefactoringStep>,
    pub steps_total: u32,
    /// Moves across cells, among `steps`.
    pub moves: Vec<CellMove>,
    /// Changes not explained by any step.
    pub residual: Vec<ResidualGroup>,
    /// Delta items explained by the steps, of `total`.
    pub explained: u32,
    pub total: u32,
    /// Refactorings not looked for, and why (`rename (java): …`).
    pub not_looked_for: Vec<String>,
    pub limits: Vec<String>,
}
