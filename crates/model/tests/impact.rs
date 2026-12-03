//! Propagation of impacts over Models, with cross-project links.

use std::collections::BTreeMap;
use structure_ir::highlight::{Direction as ImpactDirection, Propagation};
use structure_ir::model::Classification;
use structure_model::{
    Language, Lens, Placement, Project, builtin_rules, classify, model_from_sources, reach,
};

const A: &str = "model java . . p/A#";
const B: &str = "model java . . p/B#";
const C: &str = "model java . . p/C#";

fn java(files: &[(&str, &str)]) -> (model_core::Model, Classification) {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(p, s)| (p.to_string(), s.to_string()))
        .collect();
    let model = model_from_sources(Language::Java, &files).unwrap();
    let rules = builtin_rules(Language::Java).unwrap();
    let cls = classify(&model, &rules, Lens::LayerDomain).unwrap();
    (model, cls)
}

fn prefixed(prefix: &str, cls: &Classification) -> BTreeMap<String, Placement> {
    cls.placements
        .iter()
        .map(|(k, v)| (format!("{prefix}{k}"), v.clone()))
        .collect()
}

fn propagation(direction: ImpactDirection, max_depth: Option<u32>) -> Propagation {
    Propagation {
        direction,
        max_depth,
    }
}

fn from(seed: &str, direction: ImpactDirection, max_depth: Option<u32>) -> Vec<(String, u32)> {
    let (m, cls) = java(&CHAIN);
    let projects = [Project {
        prefix: "",
        model: &m,
    }];
    let out = reach(
        &projects,
        &[],
        &cls,
        &[seed.to_string()],
        &propagation(direction, max_depth),
    )
    .unwrap();
    let mut out: Vec<(String, u32)> = out.into_iter().collect();
    out.sort();
    out
}

const CHAIN: [(&str, &str); 3] = [
    (
        "p/A.java",
        "package p; class A { void a() { new B().b(); } }",
    ),
    (
        "p/B.java",
        "package p; class B { void b() { new C().c(); } }",
    ),
    ("p/C.java", "package p; class C { void c() {} }"),
];

#[test]
fn callers_are_reached_with_their_distance() {
    assert_eq!(
        from(C, ImpactDirection::Callers, None),
        [(A.to_string(), 2), (B.to_string(), 1)]
    );
}

#[test]
fn callees_follow_the_other_way() {
    assert_eq!(
        from(A, ImpactDirection::Callees, None),
        [(B.to_string(), 1), (C.to_string(), 2)]
    );
}

#[test]
fn max_depth_stops_the_walk_and_none_is_the_seeds() {
    assert_eq!(
        from(C, ImpactDirection::Callers, Some(1)),
        [(B.to_string(), 1)]
    );
    assert!(from(C, ImpactDirection::None, None).is_empty());
}

#[test]
fn implementations_and_uses_are_callers() {
    let (m, cls) = java(&[
        ("p/Iface.java", "package p; interface Iface { void go(); }"),
        (
            "p/Impl.java",
            "package p; class Impl implements Iface { public void go() {} }",
        ),
        (
            "p/User.java",
            "package p; class User { Iface i; void run() { i.go(); } }",
        ),
    ]);
    let projects = [Project {
        prefix: "",
        model: &m,
    }];
    let iface = "model java . . p/Iface#";
    let out = reach(
        &projects,
        &[],
        &cls,
        &[iface.to_string()],
        &propagation(ImpactDirection::Callers, None),
    )
    .unwrap();
    assert_eq!(
        out.into_iter().collect::<Vec<_>>(),
        [
            ("model java . . p/Impl#".to_string(), 1),
            ("model java . . p/User#".to_string(), 1),
        ]
    );
}

#[test]
fn a_link_carries_the_impact_into_another_project() {
    // The client (front) calls the service (back) through a link the graph
    // holds, not a relation of either model.
    let (back, back_cls) = java(&[("s/Svc.java", "package s; class Svc { void go() {} }")]);
    let (front, front_cls) = java(&[("c/Page.java", "package c; class Page { void run() { } }")]);
    let mut cls = Classification::default();
    cls.placements.extend(prefixed("back::", &back_cls));
    cls.placements.extend(prefixed("front::", &front_cls));
    let projects = [
        Project {
            prefix: "back::",
            model: &back,
        },
        Project {
            prefix: "front::",
            model: &front,
        },
    ];
    let page = "front::model java . . c/Page#";
    let svc = "back::model java . . s/Svc#";
    let links = [(page.to_string(), svc.to_string())];
    let out = reach(
        &projects,
        &links,
        &cls,
        &[svc.to_string()],
        &propagation(ImpactDirection::Callers, None),
    )
    .unwrap();
    assert_eq!(out.into_iter().collect::<Vec<_>>(), [(page.to_string(), 1)]);
    // Without the link nothing crosses.
    let none = reach(
        &projects,
        &[],
        &cls,
        &[svc.to_string()],
        &propagation(ImpactDirection::Callers, None),
    )
    .unwrap();
    assert!(none.is_empty());
}
