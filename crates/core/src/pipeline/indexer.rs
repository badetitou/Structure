use std::path::{Path, PathBuf};

use crate::ir::Language;
use crate::lang::frontend;

use super::Options;
use super::process::run_indexer;

/// Build-tool specific advice appended to indexer failures. Pure: only checks marker files in `root`.
fn indexer_hint(root: &Path, lang: Language) -> Option<String> {
    frontend(lang).indexer().and_then(|i| i.hint(root))
}

/// Number of source files modified after `index` was written.
fn newer_sources(root: &Path, lang: Language, index: &Path) -> usize {
    let Ok(indexed) = std::fs::metadata(index).and_then(|m| m.modified()) else {
        return 0;
    };
    let exts = crate::lang::pure(lang).extensions();
    ignore::WalkBuilder::new(root)
        // `.gradle` is explicit: keeps it out even if `.hidden(false)` is set later.
        .filter_entry(|e| {
            !matches!(
                e.file_name().to_str(),
                Some("node_modules" | "target" | "build" | "dist" | ".git" | ".gradle")
            )
        })
        .build()
        .filter_map(Result::ok)
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| exts.contains(&x))
        })
        .filter(|e| {
            e.metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .is_some_and(|t| t > indexed)
        })
        .count()
}

/// Returns the path of an up-to-date SCIP index `root/<index_name>` (see
/// [`crate::lang::index_file`]), or `Ok(None)` (with a warning through
/// `warn`) if it could not be produced.
pub fn ensure_index(
    root: &Path,
    lang: Language,
    index_name: &str,
    opts: &Options,
    warn: &mut dyn FnMut(String),
) -> anyhow::Result<Option<PathBuf>> {
    ensure_index_with_progress(root, lang, index_name, opts, warn, &mut |_, _| {})
}

/// Like [`ensure_index`], reporting `(pct, detail)` while the indexer runs.
pub fn ensure_index_with_progress(
    root: &Path,
    lang: Language,
    index_name: &str,
    opts: &Options,
    warn: &mut dyn FnMut(String),
    progress: &mut dyn FnMut(u8, String),
) -> anyhow::Result<Option<PathBuf>> {
    let index = root.join(index_name);
    if index.is_file() && !opts.reindex && !opts.exact {
        let stale = newer_sources(root, lang, &index);
        if stale == 0 {
            return Ok(Some(index));
        }
        if !opts.reindex_if_stale {
            warn(format!(
                "{index_name} is older than {stale} source file(s); call edges in those files may be off until the project is re-analyzed"
            ));
            return Ok(Some(index));
        }
    }
    let cmd = frontend(lang)
        .indexer()
        .and_then(|i| i.command(root, index_name));
    let Some(cmd) = cmd else {
        if opts.exact {
            anyhow::bail!(
                "no SCIP indexer found (scip-java/cs/npx); cannot fully index this snapshot"
            );
        }
        warn("no SCIP indexer found (scip-java/cs/npx); using tree-sitter only".into());
        return Ok(None);
    };
    match run_indexer(
        root,
        cmd,
        opts.indexer_timeout_secs,
        progress,
        indexer_hint(root, lang).as_deref(),
    ) {
        Ok(()) if index.is_file() => Ok(Some(index)),
        Ok(()) => {
            if opts.exact {
                anyhow::bail!("indexer succeeded but produced no {index_name}");
            }
            warn(format!(
                "indexer succeeded but produced no {index_name}; using tree-sitter only"
            ));
            Ok(None)
        }
        Err(e) => {
            if opts.exact {
                anyhow::bail!("indexing failed: {e}");
            }
            warn(format!("indexing failed, using tree-sitter only: {e}"));
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn touch(p: &Path, t: SystemTime) {
        std::fs::write(p, "x").unwrap();
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(t)
            .unwrap();
    }

    fn hint_dir(tag: &str, files: &[&str]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("structure-hint-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in files {
            std::fs::write(dir.join(f), "").unwrap();
        }
        dir
    }

    #[test]
    fn exact_indexing_never_reuses_an_existing_index_or_falls_back_without_an_indexer() {
        let dir = hint_dir("exact-reindex", &["index.scip"]);
        std::fs::write(dir.join("index.scip"), "existing index").unwrap();
        let mut warnings = Vec::new();
        let mut warn = |w| warnings.push(w);
        assert_eq!(
            ensure_index(
                &dir,
                Language::Pharo,
                "index.scip",
                &Options::default(),
                &mut warn
            )
            .unwrap(),
            Some(dir.join("index.scip"))
        );
        let opts = Options {
            exact: true,
            ..Options::default()
        };
        let error =
            ensure_index(&dir, Language::Pharo, "index.scip", &opts, &mut warn).unwrap_err();
        assert!(
            error.to_string().contains("no SCIP indexer found"),
            "{error:#}"
        );
        assert!(
            warnings.is_empty(),
            "failure must be an error, not a fallback warning"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("index.scip")).unwrap(),
            "existing index"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn indexer_hint_maven() {
        let dir = hint_dir("mvn", &["pom.xml"]);
        let h = indexer_hint(&dir, Language::Java).unwrap();
        assert!(
            h.contains("~/.m2/settings.xml") && h.contains("mvn -q compile"),
            "{h}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn indexer_hint_gradle_with_and_without_wrapper() {
        let dir = hint_dir("gw", &["build.gradle", "gradlew"]);
        let h = indexer_hint(&dir, Language::Java).unwrap();
        assert!(h.contains("./gradlew help") && !h.contains(".m2"), "{h}");
        let _ = std::fs::remove_dir_all(&dir);
        let dir = hint_dir("gn", &["settings.gradle.kts"]);
        let h = indexer_hint(&dir, Language::Java).unwrap();
        assert!(h.contains("`gradle help`"), "{h}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn indexer_hint_typescript_and_unknown_none() {
        let dir = hint_dir("ts", &["tsconfig.json"]);
        assert!(indexer_hint(&dir, Language::TypeScript).is_none());
        assert!(indexer_hint(&dir, Language::Java).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gradle_dir_not_counted_as_stale() {
        let dir =
            std::env::temp_dir().join(format!("structure-gradle-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".gradle/x")).unwrap();
        let t0 = SystemTime::now() - Duration::from_secs(100);
        let index = dir.join("index.scip");
        touch(&index, t0);
        touch(&dir.join(".gradle/x/A.java"), t0 + Duration::from_secs(50));
        assert_eq!(newer_sources(&dir, Language::Java, &index), 0);
        touch(&dir.join("B.java"), t0 + Duration::from_secs(50));
        assert_eq!(newer_sources(&dir, Language::Java, &index), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_index_detection_and_warning() {
        let dir = std::env::temp_dir().join(format!("structure-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules")).unwrap();
        let t0 = SystemTime::now() - Duration::from_secs(100);
        let index = dir.join("index.scip");
        touch(&dir.join("src/old.ts"), t0);
        touch(&index, t0 + Duration::from_secs(10));
        touch(
            &dir.join("node_modules/dep.ts"),
            t0 + Duration::from_secs(50),
        );
        touch(&dir.join("src/notes.md"), t0 + Duration::from_secs(50));
        assert_eq!(newer_sources(&dir, Language::TypeScript, &index), 0);

        touch(&dir.join("src/new.ts"), t0 + Duration::from_secs(50));
        assert_eq!(newer_sources(&dir, Language::TypeScript, &index), 1);

        // Stale index reused with a warning when re-indexing is not wanted.
        let opts = Options {
            reindex_if_stale: false,
            ..Options::default()
        };
        let mut warnings = vec![];
        let got = ensure_index(&dir, Language::TypeScript, "index.scip", &opts, &mut |w| {
            warnings.push(w)
        });
        assert_eq!(got.unwrap(), Some(index));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("older than 1 source file"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
