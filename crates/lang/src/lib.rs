//! Pure language registry: what differs per language and needs neither a
//! process nor a filesystem: source recognition, embedded default rules and
//! the module separator. Parsing is `model-lang-*` (through `structure-model`),
//! so this crate has no parser of its own (it only asks `model-lang-pharo` which
//! files are Tonel sources). Shared by `structure-core` (which
//! adds the marker detection) and `structure-wasm`.
//!
//! A new language with dedicated rules needs a `Language` variant in
//! `structure-ir`, one [`Frontend`] implementation here with its
//! `rules/<lang>.toml`, one `static`, one line in [`all`] and one arm in
//! [`frontend`]. A language that only needs detection (marker files, source
//! extensions) is classified by the generic tier (`rules/generic.toml`): one
//! [`Frontend`] returning [`LanguageTier::Generic`], no variant. A Model of
//! any other language is classified by the generic tier without any entry.
//!
//! The default rules are kept as plain strings: validating them needs
//! `structure-classify`, which only dev-depends on this crate, so the check
//! lives on the classify side.

use anyhow::bail;
use structure_ir::ir::Language;
pub use structure_ir::model::LanguageTier;

pub trait Frontend: Sync {
    /// Serialized identifier of the language.
    fn language(&self) -> Language;
    /// Source file extensions (without dot).
    fn extensions(&self) -> &'static [&'static str];
    /// Whether `path` (`/`-separated) counts as a source of this language
    /// when detecting the language of a set of paths ([`detect_by_paths`]).
    fn is_source(&self, path: &str) -> bool;
    /// Embedded default rules: `(toml, display name)`.
    fn default_rules(&self) -> (&'static str, &'static str);
    /// Separator of module paths in symbol ids (domain inference).
    fn module_separator(&self) -> char;
    /// Rules of this language: its own (dedicated) or the generic ones.
    fn tier(&self) -> LanguageTier {
        LanguageTier::Dedicated
    }
}

/// Embedded rules of the generic tier, for every language without dedicated
/// rules: `(toml, display name)`.
pub fn generic_rules() -> (&'static str, &'static str) {
    (include_str!("../rules/generic.toml"), "rules/generic.toml")
}

/// Module separator of a language: the frontend's, `.` for any other
/// (packages and modules are dotted paths in most languages).
pub fn module_separator(lang: &Language) -> char {
    frontend(lang).map_or('.', |f| f.module_separator())
}

pub struct JavaFrontend;

impl Frontend for JavaFrontend {
    fn language(&self) -> Language {
        Language::Java
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["java"]
    }

    fn is_source(&self, path: &str) -> bool {
        path.ends_with(".java")
    }

    fn default_rules(&self) -> (&'static str, &'static str) {
        (include_str!("../rules/java.toml"), "rules/java.toml")
    }

    fn module_separator(&self) -> char {
        '.'
    }
}

pub struct TypeScriptFrontend;

impl Frontend for TypeScriptFrontend {
    fn language(&self) -> Language {
        Language::TypeScript
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["ts", "tsx"]
    }

    fn is_source(&self, path: &str) -> bool {
        path.ends_with(".ts") || path.ends_with(".tsx")
    }

    fn default_rules(&self) -> (&'static str, &'static str) {
        (
            include_str!("../rules/typescript.toml"),
            "rules/typescript.toml",
        )
    }

    fn module_separator(&self) -> char {
        '/'
    }
}

pub struct PharoFrontend;

impl Frontend for PharoFrontend {
    fn language(&self) -> Language {
        Language::Pharo
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["st"]
    }

    fn is_source(&self, path: &str) -> bool {
        model_lang_pharo::is_tonel_source(path)
    }

    fn default_rules(&self) -> (&'static str, &'static str) {
        (include_str!("../rules/pharo.toml"), "rules/pharo.toml")
    }

    fn module_separator(&self) -> char {
        '-'
    }
}

pub struct RustFrontend;

impl Frontend for RustFrontend {
    fn language(&self) -> Language {
        Language::Rust
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["rs"]
    }

    fn is_source(&self, path: &str) -> bool {
        path.ends_with(".rs")
    }

    fn default_rules(&self) -> (&'static str, &'static str) {
        (include_str!("../rules/rust.toml"), "rules/rust.toml")
    }

    /// Crate, then modules: `crate.module.sub` (see `structure-model`).
    fn module_separator(&self) -> char {
        '.'
    }
}

/// Python: detection only, classified by the generic tier.
pub struct PythonFrontend;

impl Frontend for PythonFrontend {
    fn language(&self) -> Language {
        Language::Other("python".into())
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["py"]
    }

    fn is_source(&self, path: &str) -> bool {
        path.ends_with(".py")
    }

    fn default_rules(&self) -> (&'static str, &'static str) {
        generic_rules()
    }

    fn module_separator(&self) -> char {
        '.'
    }

    fn tier(&self) -> LanguageTier {
        LanguageTier::Generic
    }
}

static JAVA: JavaFrontend = JavaFrontend;
static TYPESCRIPT: TypeScriptFrontend = TypeScriptFrontend;
static PHARO: PharoFrontend = PharoFrontend;
static RUST: RustFrontend = RustFrontend;
static PYTHON: PythonFrontend = PythonFrontend;

/// All frontends, in detection priority order.
pub fn all() -> &'static [&'static dyn Frontend] {
    static ALL: [&dyn Frontend; 5] = [&JAVA, &TYPESCRIPT, &PHARO, &RUST, &PYTHON];
    &ALL
}

/// Frontend of `lang`, `None` for a language the registry does not detect
/// (it is still classified, by the generic tier).
pub fn frontend(lang: &Language) -> Option<&'static dyn Frontend> {
    match lang {
        Language::Java => Some(&JAVA),
        Language::TypeScript => Some(&TYPESCRIPT),
        Language::Pharo => Some(&PHARO),
        Language::Rust => Some(&RUST),
        Language::Other(id) => all().iter().copied().find(|f| f.language().id() == id),
    }
}

/// Serialized id of `lang` (`java`, `typescript`, `pharo`, `rust`...), as in JSON.
pub fn language_id(lang: &Language) -> &str {
    lang.id()
}

/// Language of a set of paths: the one with the most sources
/// ([`Frontend::is_source`], a path counting for the first frontend of [`all`]
/// that accepts it); ties go to the earlier one in [`all`] (Java, then
/// TypeScript, Pharo, Rust, Python). Fails when no path is a source.
pub fn detect_by_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> anyhow::Result<Language> {
    let frontends = all();
    let mut counts = vec![0usize; frontends.len()];
    for p in paths {
        if let Some(i) = frontends.iter().position(|f| f.is_source(p)) {
            counts[i] += 1;
        }
    }
    // First maximum: `max_by_key` keeps the last one, so compare by hand.
    let mut best: Option<(usize, usize)> = None;
    for (i, &n) in counts.iter().enumerate() {
        if n > 0 && best.is_none_or(|(_, m)| n > m) {
            best = Some((i, n));
        }
    }
    match best {
        Some((i, _)) => Ok(frontends[i].language()),
        None => bail!(
            "no supported sources: expected {} files",
            expected_extensions()
        ),
    }
}

/// `.java, .ts, .tsx or .st`: every extension of [`all`], in order.
fn expected_extensions() -> String {
    let exts: Vec<String> = all()
        .iter()
        .flat_map(|f| f.extensions().iter().map(|e| format!(".{e}")))
        .collect();
    match exts.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_consistent() {
        // Exhaustive: adding a variant breaks compilation here until listed.
        for lang in [
            Language::Java,
            Language::TypeScript,
            Language::Pharo,
            Language::Rust,
        ] {
            match lang {
                Language::Java
                | Language::TypeScript
                | Language::Pharo
                | Language::Rust
                | Language::Other(_) => {}
            }
            assert!(
                all().iter().any(|f| f.language() == lang),
                "{lang:?} missing from all()"
            );
        }
        for f in all() {
            assert_eq!(frontend(&f.language()).unwrap().language(), f.language());
            assert!(!f.extensions().is_empty());
            for e in f.extensions() {
                assert!(f.is_source(&format!("src/A/x.{e}")), "{e}");
            }
            let (toml, name) = f.default_rules();
            assert!(!toml.trim().is_empty() && name.starts_with("rules/"));
        }
    }

    #[test]
    fn detection_picks_the_majority() {
        let p = [
            "src/P/A.class.st",
            "src/P/B.class.st",
            "src/P/package.st",
            "x.ts",
        ];
        assert_eq!(detect_by_paths(p).unwrap(), Language::Pharo);
        let p = ["a.ts", "b.tsx", "C.java"];
        assert_eq!(detect_by_paths(p).unwrap(), Language::TypeScript);
        let p = ["a.ts", "B.java", "C.java"];
        assert_eq!(detect_by_paths(p).unwrap(), Language::Java);
    }

    #[test]
    fn detection_ties_follow_priority() {
        assert_eq!(
            detect_by_paths(["a.ts", "B.java", "src/P/C.class.st"]).unwrap(),
            Language::Java
        );
        assert_eq!(
            detect_by_paths(["a.ts", "src/P/C.class.st"]).unwrap(),
            Language::TypeScript
        );
    }

    #[test]
    fn detection_without_sources_fails() {
        let err = detect_by_paths(["README.md", "src/P/package.st"]).unwrap_err();
        assert_eq!(
            err.to_string(),
            "no supported sources: expected .java, .ts, .tsx, .st, .rs or .py files"
        );
    }
}
