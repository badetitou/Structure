//! Public API over a hand-built Model.

use model_core::{
    EntityKind, LanguageId, Model, ModelBuilder, Provenance, Range, RelationKind, Value,
};
use structure_model::{
    GraphOptions, Language, Lens, StructureError, builtin_rules, classify, default_impact_options,
    graph, impact, matrix, parse_rules,
};

/// com.acme.order: `OrderService` (@Service) calls `OrderRepository.save`
/// (an interface named *Repository).
fn order_model() -> Model {
    let mut b = ModelBuilder::new();
    let lang = LanguageId::new("java");
    let ns = b.entity(
        "java:com.acme.order",
        EntityKind::Namespace,
        "com.acme.order",
    );
    let svc = b.entity(
        "java:com.acme.order.OrderService",
        EntityKind::Class,
        "OrderService",
    );
    b.set_language(svc, &lang);
    b.set_parent(svc, Some(ns));
    b.set_source(
        svc,
        "src/com/acme/order/OrderService.java",
        Range::new(3, 0, 30, 0),
        None,
    );
    b.set_prop(
        svc,
        "annotations",
        Value::List(vec![Value::Str("Service".into())]),
    );
    let place = b.entity(
        "java:com.acme.order.OrderService#place",
        EntityKind::Method,
        "place",
    );
    b.set_language(place, &lang);
    b.set_parent(place, Some(svc));
    b.set_source(
        place,
        "src/com/acme/order/OrderService.java",
        Range::new(5, 0, 9, 0),
        None,
    );

    let repo = b.entity(
        "java:com.acme.order.OrderRepository",
        EntityKind::Interface,
        "OrderRepository",
    );
    b.set_language(repo, &lang);
    b.set_parent(repo, Some(ns));
    b.set_source(
        repo,
        "src/com/acme/order/OrderRepository.java",
        Range::new(1, 0, 8, 0),
        None,
    );
    let save = b.entity(
        "java:com.acme.order.OrderRepository#save",
        EntityKind::Method,
        "save",
    );
    b.set_language(save, &lang);
    b.set_parent(save, Some(repo));
    b.set_source(
        save,
        "src/com/acme/order/OrderRepository.java",
        Range::new(2, 0, 2, 0),
        None,
    );

    b.relate(&RelationKind::Calls, place, save, Provenance::Frontend);
    b.build()
}

#[test]
fn rules_from_string_and_builtins() {
    let err = parse_rules("layer = [").unwrap_err();
    assert_eq!(err.code(), "STRUCTURE_RULES_PARSE");
    for lang in [Language::Java, Language::TypeScript, Language::Pharo] {
        builtin_rules(lang).expect("builtin rules parse");
    }
}

#[test]
fn unsupported_language_has_a_code() {
    let mut b = ModelBuilder::new();
    let e = b.entity("cobol:P", EntityKind::Class, "P");
    b.set_language(e, &LanguageId::new("cobol"));
    let model = b.build();
    let rules = builtin_rules(Language::Java).unwrap();
    let err = classify(&model, &rules, Lens::LayerDomain).unwrap_err();
    assert!(matches!(err, StructureError::UnsupportedLanguage(_)));
    assert_eq!(err.code(), "STRUCTURE_LANGUAGE_UNSUPPORTED");
}

#[test]
fn classify_keys_are_model_keys_and_members_follow_their_owner() {
    let model = order_model();
    let rules = builtin_rules(Language::Java).unwrap();
    let cls = classify(&model, &rules, Lens::LayerDomain).unwrap();
    let svc = &cls.placements["java:com.acme.order.OrderService"];
    assert_eq!(svc.layer.as_str(), "business");
    let repo = &cls.placements["java:com.acme.order.OrderRepository"];
    assert_eq!(repo.layer.as_str(), "persistence");
    // Methods are not placed on their own.
    assert!(
        !cls.placements
            .contains_key("java:com.acme.order.OrderService#place")
    );
    assert!(!cls.layers.is_empty(), "layers come from the rules");
}

#[test]
fn matrix_has_membership_and_kind_edges() {
    let model = order_model();
    let rules = builtin_rules(Language::Java).unwrap();
    let cls = classify(&model, &rules, Lens::LayerDomain).unwrap();
    let m = matrix(&model, &cls).unwrap();
    let business = m
        .cells
        .iter()
        .find(|c| c.layer.as_str() == "business")
        .unwrap();
    assert_eq!(
        business.members,
        vec!["java:com.acme.order.OrderService".to_string()]
    );
    let total: usize = m.cells.iter().map(|c| c.members.len()).sum();
    assert_eq!(total, cls.placements.len());
    let call = m
        .kind_edges
        .iter()
        .find(|e| e.kind == "call")
        .expect("a call edge between cells");
    assert_eq!(m.cells[call.from].layer.as_str(), "business");
    assert_eq!(m.cells[call.to].layer.as_str(), "persistence");
    assert_eq!(call.weight, 1);
}

#[test]
fn graph_view_nodes_and_aggregated_edges() {
    let model = order_model();
    let rules = builtin_rules(Language::Java).unwrap();
    let cls = classify(&model, &rules, Lens::LayerDomain).unwrap();
    let view = graph(&model, &cls, &GraphOptions::default()).unwrap();
    assert_eq!(view.total_nodes, 2);
    assert_eq!(view.nodes.len(), 2);
    assert_eq!(view.total_edges, 1);
    assert_eq!(view.edges[0].kind, "call");
    let limited = graph(
        &model,
        &cls,
        &GraphOptions {
            max_nodes: Some(1),
            max_edges: None,
        },
    )
    .unwrap();
    assert_eq!(limited.nodes.len(), 1);
    assert!(limited.edges.is_empty(), "no edge between kept nodes");
}

#[test]
fn impact_walks_callers_and_projects_onto_cells() {
    let model = order_model();
    let rules = builtin_rules(Language::Java).unwrap();
    let cls = classify(&model, &rules, Lens::LayerDomain).unwrap();
    let out = impact(
        &model,
        &cls,
        &["java:com.acme.order.OrderRepository#save", "java:missing"],
        &default_impact_options(),
    )
    .unwrap();
    assert_eq!(out.unresolved, vec!["java:missing".to_string()]);
    let repo_cell = out
        .cells
        .iter()
        .find(|c| c.layer.as_str() == "persistence")
        .unwrap();
    assert_eq!(repo_cell.distance, 0);
    let svc_cell = out
        .cells
        .iter()
        .find(|c| c.layer.as_str() == "business")
        .unwrap();
    assert_eq!(svc_cell.distance, 1);
    let svc = out
        .symbols
        .iter()
        .find(|s| s.key.ends_with("OrderService"))
        .unwrap();
    assert_eq!(svc.distance, 1);
}

#[test]
fn in_memory_java_sources_give_the_classifier_its_graph() {
    let files = vec![
        (
            "src/com/acme/order/OrderService.java".to_string(),
            "package com.acme.order;\n@Service\npublic class OrderService {\n  private OrderRepository repo;\n  public void place() { repo.save(); }\n}\n".to_string(),
        ),
        (
            "src/com/acme/order/OrderRepository.java".to_string(),
            "package com.acme.order;\npublic interface OrderRepository {\n  void save();\n}\n".to_string(),
        ),
    ];
    let model = structure_model::model_from_sources(Language::Java, &files).unwrap();
    let graph = structure_model::to_graph(&model).unwrap();
    assert!(graph.symbols.iter().any(|s| s.name == "OrderService"));
    let rules = builtin_rules(Language::Java).unwrap();
    let cls = classify(&model, &rules, Lens::LayerDomain).unwrap();
    let svc = cls
        .placements
        .iter()
        .find(|(k, _)| k.ends_with("OrderService#"))
        .map(|(_, p)| p.layer.as_str());
    assert_eq!(
        svc,
        Some("business"),
        "{:?}",
        cls.placements.keys().collect::<Vec<_>>()
    );
}
