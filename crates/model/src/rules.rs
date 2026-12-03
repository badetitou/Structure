//! Classification rules: parsed from a string (the host reads the file) or
//! the built-in defaults of a language.

use crate::error::StructureError;
use model_core::Model;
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
const RUST: (&str, &str) = (
    include_str!("../../lang/rules/rust.toml"),
    "rules/rust.toml",
);
/// Rules of every language without dedicated ones (the generic tier).
pub(crate) const GENERIC: (&str, &str) = (
    include_str!("../../lang/rules/generic.toml"),
    "rules/generic.toml",
);

/// Parses a rules file (`.structure/rules.toml`) given as a string. Rules
/// may name the languages they apply to (`languages = ["rust"]`); the others
/// apply to every language.
pub fn parse_rules(toml: &str) -> Result<RuleSet, StructureError> {
    RuleSet::parse(toml).map_err(|e| StructureError::Rules(format!("{e:#}")))
}

fn embedded((toml, name): (&str, &str)) -> Result<RuleSet, StructureError> {
    RuleSet::from_embedded(toml, name).map_err(|e| StructureError::Rules(format!("{e:#}")))
}

/// The built-in rules of `language`, used when the project has no rules file.
/// They apply to `language` only: on a Model of several languages the others
/// keep their own rules (see [`builtin_rules_for`]). A language without
/// dedicated rules gets the generic ones.
pub fn builtin_rules(language: Language) -> Result<RuleSet, StructureError> {
    let rules = match language {
        Language::Java => embedded(JAVA)?,
        Language::TypeScript => embedded(TYPESCRIPT)?,
        Language::Pharo => embedded(PHARO)?,
        Language::Rust => embedded(RUST)?,
        Language::Other(_) => embedded(GENERIC)?,
    };
    Ok(rules.scoped(language.id()))
}

/// The built-in rules of every language of `model`, each tied to its
/// language, in the model's language order (the first language's layers keep
/// their rows). Merge a project's rules over it with [`RuleSet::merge`].
pub fn builtin_rules_for(model: &Model) -> Result<RuleSet, StructureError> {
    let mut all: Option<RuleSet> = None;
    let mut seen: Vec<Language> = Vec::new();
    for l in model.languages() {
        let language = Language::from_id(l.as_str());
        if seen.contains(&language) {
            continue;
        }
        let rules = builtin_rules(language.clone())?;
        seen.push(language);
        // `merge` gives its argument priority: earlier languages go first.
        all = Some(match all {
            None => rules,
            Some(prev) => rules.merge(prev),
        });
    }
    all.ok_or_else(|| StructureError::UnsupportedLanguage(String::new()))
}
