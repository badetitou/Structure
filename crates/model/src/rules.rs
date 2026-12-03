//! Classification rules: parsed from a string (the host reads the file) or
//! the built-in defaults of a language.

use crate::error::StructureError;
use structure_classify::classify::RuleSet;
use structure_ir::ir::Language;

const JAVA: (&str, &str) = (
    include_str!("../../lang/rules/java.toml"),
    "rules/java.toml",
);
const TYPESCRIPT: (&str, &str) = (
    include_str!("../../lang/rules/typescript.toml"),
    "rules/typescript.toml",
);
const PHARO: (&str, &str) = (
    include_str!("../../lang/rules/pharo.toml"),
    "rules/pharo.toml",
);

/// Parses a rules file (`.structure/rules.toml`) given as a string.
pub fn parse_rules(toml: &str) -> Result<RuleSet, StructureError> {
    RuleSet::parse(toml).map_err(|e| StructureError::Rules(format!("{e:#}")))
}

/// The built-in rules of `language`, used when the project has no rules file.
pub fn builtin_rules(language: Language) -> Result<RuleSet, StructureError> {
    let (toml, name) = match language {
        Language::Java => JAVA,
        Language::TypeScript => TYPESCRIPT,
        Language::Pharo => PHARO,
    };
    RuleSet::from_embedded(toml, name).map_err(|e| StructureError::Rules(format!("{e:#}")))
}
