//! Native side of the language registry: marker detection (`pom.xml`,
//! `tsconfig.json`, Tonel layouts...) and the source check of a root. The pure
//! parts (extensions, default rules, module separator) are `structure-lang`
//! ([`pure`]). Parsing is not here: each unit is built as a Model by
//! `model-factory` (see `pipeline::model_build`).

use std::path::Path;

use structure_ir::ir::Language;
/// Pure frontend of a language (`structure_lang::frontend`), `None` for a
/// language the registry does not detect.
pub use structure_lang::frontend as pure;
pub use structure_lang::language_id;

/// Native part of a language: how to recognise a project root.
pub trait LanguageFrontend: Sync {
    /// The pure part of this language (rules, separator, extensions).
    fn pure(&self) -> &'static dyn structure_lang::Frontend;
    /// Serialized identifier of the language.
    fn language(&self) -> Language {
        self.pure().language()
    }
    /// Whether `root` looks like a project of this language (marker files).
    fn detect(&self, root: &Path) -> bool;
    /// Human description of the detection markers, for error messages.
    fn markers(&self) -> &'static str;
}

static PURE_JAVA: structure_lang::JavaFrontend = structure_lang::JavaFrontend;
static PURE_TYPESCRIPT: structure_lang::TypeScriptFrontend = structure_lang::TypeScriptFrontend;
static PURE_PHARO: structure_lang::PharoFrontend = structure_lang::PharoFrontend;
static PURE_RUST: structure_lang::RustFrontend = structure_lang::RustFrontend;
static PURE_PYTHON: structure_lang::PythonFrontend = structure_lang::PythonFrontend;

const GRADLE_FILES: [&str; 4] = [
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
];

struct JavaFrontend;

impl LanguageFrontend for JavaFrontend {
    fn pure(&self) -> &'static dyn structure_lang::Frontend {
        &PURE_JAVA
    }

    fn detect(&self, root: &Path) -> bool {
        let has = |n: &str| root.join(n).is_file();
        has("pom.xml") || GRADLE_FILES.iter().any(|f| has(f))
    }

    fn markers(&self) -> &'static str {
        "pom.xml/build.gradle/build.gradle.kts/settings.gradle/settings.gradle.kts (Java)"
    }
}

struct TypeScriptFrontend;

impl LanguageFrontend for TypeScriptFrontend {
    fn pure(&self) -> &'static dyn structure_lang::Frontend {
        &PURE_TYPESCRIPT
    }

    fn detect(&self, root: &Path) -> bool {
        root.join("tsconfig.json").is_file() || root.join("package.json").is_file()
    }

    fn markers(&self) -> &'static str {
        "tsconfig.json/package.json (TypeScript)"
    }
}

struct PharoFrontend;

impl LanguageFrontend for PharoFrontend {
    fn pure(&self) -> &'static dyn structure_lang::Frontend {
        &PURE_PHARO
    }

    fn detect(&self, root: &Path) -> bool {
        let src = root.join("src");
        if src.join(".properties").is_file() {
            return true;
        }
        if !src.is_dir() {
            return false;
        }
        // Tonel layout: `src/<Package>/<Class>.class.st`.
        ignore::WalkBuilder::new(&src)
            .max_depth(Some(3))
            .build()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().ends_with(".class.st"))
    }

    fn markers(&self) -> &'static str {
        "src/.properties or src/**/*.class.st (Pharo Tonel)"
    }
}

struct RustFrontend;

impl LanguageFrontend for RustFrontend {
    fn pure(&self) -> &'static dyn structure_lang::Frontend {
        &PURE_RUST
    }

    fn detect(&self, root: &Path) -> bool {
        root.join("Cargo.toml").is_file()
    }

    fn markers(&self) -> &'static str {
        "Cargo.toml (Rust)"
    }
}

/// Python is classified by the generic tier: this entry only detects it.
struct PythonFrontend;

impl LanguageFrontend for PythonFrontend {
    fn pure(&self) -> &'static dyn structure_lang::Frontend {
        &PURE_PYTHON
    }

    fn detect(&self, root: &Path) -> bool {
        [
            "pyproject.toml",
            "setup.py",
            "setup.cfg",
            "requirements.txt",
        ]
        .iter()
        .any(|f| root.join(f).is_file())
    }

    fn markers(&self) -> &'static str {
        "pyproject.toml/setup.py/setup.cfg/requirements.txt (Python)"
    }
}

static JAVA: JavaFrontend = JavaFrontend;
static TYPESCRIPT: TypeScriptFrontend = TypeScriptFrontend;
static PHARO: PharoFrontend = PharoFrontend;
static RUST: RustFrontend = RustFrontend;
static PYTHON: PythonFrontend = PythonFrontend;

/// All frontends, in detection priority order.
pub fn all() -> &'static [&'static dyn LanguageFrontend] {
    static ALL: [&dyn LanguageFrontend; 5] = [&JAVA, &TYPESCRIPT, &PHARO, &RUST, &PYTHON];
    &ALL
}

/// Native frontend of `lang`, `None` for a language only the generic tier
/// knows (it has no marker detection).
pub fn frontend(lang: &Language) -> Option<&'static dyn LanguageFrontend> {
    all().iter().copied().find(|f| f.language() == *lang)
}

/// Dependency and VCS directories never searched by [`has_sources`].
const SKIPPED_SOURCE_DIRS: &[&str] = &["node_modules", ".git", ".gradle"];

/// Build output directories skipped by [`has_sources`] unless under a `src`
/// directory (where they are package names, e.g. `src/main/java/acme/build`).
const SKIPPED_OUTPUT_DIRS: &[&str] = &["target", "build", "dist"];

/// Whether `root` holds at least one source file of `lang` (stops at the
/// first; honours `.gitignore`, skips dependency directories and build
/// output outside `src`).
pub fn has_sources(root: &Path, lang: &Language) -> bool {
    let Some(pure) = pure(lang) else {
        return false;
    };
    let base = root.to_path_buf();
    ignore::WalkBuilder::new(root)
        .filter_entry(move |e| {
            if e.depth() == 0 || !e.file_type().is_some_and(|t| t.is_dir()) {
                return true;
            }
            let Some(name) = e.file_name().to_str() else {
                return true;
            };
            if SKIPPED_SOURCE_DIRS.contains(&name) {
                return false;
            }
            !SKIPPED_OUTPUT_DIRS.contains(&name)
                || e.path()
                    .strip_prefix(&base)
                    .unwrap_or(e.path())
                    .parent()
                    .is_some_and(|p| p.components().any(|c| c.as_os_str() == "src"))
        })
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .any(|e| {
            let rel = e.path().strip_prefix(root).unwrap_or(e.path());
            let rel: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            pure.is_source(&rel.join("/"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_consistent() {
        let pure_langs: Vec<Language> =
            structure_lang::all().iter().map(|f| f.language()).collect();
        let native: Vec<Language> = all().iter().map(|f| f.language()).collect();
        assert_eq!(
            native, pure_langs,
            "same languages in the same priority order"
        );
        for f in all() {
            assert_eq!(
                frontend(&f.language()).map(|f| f.language()),
                Some(f.language())
            );
        }
    }

    #[test]
    fn language_ids_match_serde() {
        for f in all() {
            let json = format!("\"{}\"", language_id(&f.language()));
            let back: Language = serde_json::from_str(&json).unwrap();
            assert_eq!(back, f.language());
        }
    }

    #[test]
    fn has_sources_finds_only_that_language() {
        let d = std::env::temp_dir().join(format!("structure-has-src-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("node_modules/x")).unwrap();
        std::fs::create_dir_all(d.join("src/main")).unwrap();
        std::fs::write(d.join("node_modules/x/a.ts"), "").unwrap();
        std::fs::write(d.join("src/main/A.java"), "").unwrap();
        assert!(has_sources(&d, &Language::Java));
        assert!(
            !has_sources(&d, &Language::TypeScript),
            "node_modules skipped"
        );
        std::fs::write(d.join("src/b.ts"), "").unwrap();
        assert!(has_sources(&d, &Language::TypeScript));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn has_sources_keeps_build_packages_under_src() {
        let d = std::env::temp_dir().join(format!("structure-has-build-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("target/classes")).unwrap();
        std::fs::write(d.join("target/classes/Gen.java"), "").unwrap();
        assert!(!has_sources(&d, &Language::Java), "root target/ skipped");
        std::fs::create_dir_all(d.join("src/main/java/acme/build")).unwrap();
        std::fs::write(d.join("src/main/java/acme/build/A.java"), "").unwrap();
        assert!(has_sources(&d, &Language::Java), "package named build kept");
        let _ = std::fs::remove_dir_all(&d);
    }
}
