//! `Sources::with_changes`: the model of another revision from the kept
//! fragments equals the model built from that revision's files.

use std::collections::BTreeSet;

use structure_model::{Language, Model, Sources, model_from_sources};

fn f(p: &str, c: &str) -> (String, String) {
    (p.to_string(), c.to_string())
}

/// Entities (key, file, range) and relations (from, kind, to) of a model.
fn facts(m: &Model) -> (BTreeSet<String>, BTreeSet<String>) {
    let entities = m
        .entities()
        .map(|e| format!("{} {:?} {:?}", e.key(), e.file(), e.range()))
        .collect();
    let relations = m
        .relations()
        .map(|r| format!("{} {:?} {}", r.from().key(), r.kind(), r.to().key()))
        .collect();
    (entities, relations)
}

/// `head` changed by `changes` gives the model of `base`.
fn check(language: Language, head: &[(String, String)], base: &[(String, String)]) {
    let changes: Vec<(String, Option<String>)> = head
        .iter()
        .filter(|(p, _)| !base.iter().any(|(b, _)| b == p))
        .map(|(p, _)| (p.clone(), None))
        .chain(
            base.iter()
                .filter(|b| !head.contains(b))
                .map(|(p, c)| (p.clone(), Some(c.clone()))),
        )
        .collect();
    let sources = Sources::new(language.clone(), head).unwrap();
    let derived = sources.with_changes(&changes).unwrap();
    let want = model_from_sources(language.clone(), base).unwrap();
    assert_eq!(
        facts(&derived.model().unwrap()),
        facts(&want),
        "{language:?}"
    );
    // The head sources are untouched.
    let head_model = model_from_sources(language.clone(), head).unwrap();
    assert_eq!(
        facts(&sources.model().unwrap()),
        facts(&head_model),
        "{language:?}"
    );
    assert_ne!(facts(&head_model), facts(&want), "{language:?}");
}

#[test]
fn java_base_from_head_fragments() {
    let head = vec![
        f(
            "src/p/Svc.java",
            "package p;\npublic class Svc {\n  public int execute() { return 1; }\n}\n",
        ),
        f(
            "src/p/Ctl.java",
            "package p;\npublic class Ctl {\n  private Svc svc;\n  public int get() { return svc.execute(); }\n}\n",
        ),
        f("src/q/Added.java", "package q;\npublic class Added {}\n"),
        f("README.md", "ignored\n"),
    ];
    let base = vec![
        f(
            "src/p/Svc.java",
            "package p;\npublic class Svc {\n  public int run() { return 1; }\n}\n",
        ),
        f(
            "src/p/Ctl.java",
            "package p;\npublic class Ctl {\n  private Svc svc;\n  public int get() { return svc.run(); }\n}\n",
        ),
        f("src/q/Gone.java", "package q;\npublic class Gone {}\n"),
        f("README.md", "ignored\n"),
    ];
    check(Language::Java, &head, &base);
}

#[test]
fn typescript_base_from_head_fragments() {
    let head = vec![
        f(
            "src/a.ts",
            "export class A {\n  fetch(): number { return 1; }\n}\n",
        ),
        f(
            "src/b.ts",
            "import { A } from './a';\nexport class B {\n  go(a: A) { return a.fetch(); }\n}\n",
        ),
    ];
    let base = vec![
        f(
            "src/a.ts",
            "export class A {\n  get(): number { return 1; }\n}\n",
        ),
        f(
            "src/b.ts",
            "import { A } from './a';\nexport class B {\n  go(a: A) { return a.get(); }\n}\n",
        ),
    ];
    check(Language::TypeScript, &head, &base);
}

#[test]
fn pharo_base_is_rebuilt_from_its_files() {
    let class = |name: &str, method: &str| {
        format!(
            "Class {{\n\t#name : '{name}',\n\t#superclass : 'Object',\n\t#category : 'Demo'\n}}\n\n{{ #category : 'accessing' }}\n{name} >> {method} [\n\t^ 1\n]\n"
        )
    };
    let head = vec![
        f("src/Demo/package.st", "Package { #name : 'Demo' }\n"),
        f("src/Demo/DmItem.class.st", &class("DmItem", "cost")),
    ];
    let base = vec![
        f("src/Demo/package.st", "Package { #name : 'Demo' }\n"),
        f("src/Demo/DmItem.class.st", &class("DmItem", "price")),
        f("src/Demo/DmOld.class.st", &class("DmOld", "x")),
    ];
    check(Language::Pharo, &head, &base);
}
