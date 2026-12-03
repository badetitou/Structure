//! Typed errors of the public surface. Each variant has a stable code
//! ([`StructureError::code`]) that hosts can match on.

/// Error of the `structure-model` API.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StructureError {
    /// A rules file is not valid TOML or not a valid rule set.
    #[error("invalid classification rules: {0}")]
    Rules(String),
    /// A lens id that the registry does not know.
    #[error("unknown lens `{0}`")]
    UnknownLens(String),
    /// The model holds no language Structure can classify.
    #[error("no supported language in the model (languages: {0})")]
    UnsupportedLanguage(String),
    /// An analysis of the model failed.
    #[error("analysis failed: {0}")]
    Analysis(String),
}

impl StructureError {
    /// Stable machine-readable code; part of the contract.
    pub fn code(&self) -> &'static str {
        match self {
            StructureError::Rules(_) => "STRUCTURE_RULES_PARSE",
            StructureError::UnknownLens(_) => "STRUCTURE_LENS_UNKNOWN",
            StructureError::UnsupportedLanguage(_) => "STRUCTURE_LANGUAGE_UNSUPPORTED",
            StructureError::Analysis(_) => "STRUCTURE_ANALYSIS",
        }
    }
}
