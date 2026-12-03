//! A deterministic Model of a few thousand entities, shaped like a Java
//! project (packages by domain and role, classes, methods, calls).
#![allow(dead_code)]

use model_core::{EntityKind, LanguageId, Model, ModelBuilder, Provenance, Range, RelationKind};

const ROLES: [&str; 5] = ["controller", "service", "repository", "model", "util"];

/// `classes` classes with `methods` methods each, in `domains` domains.
pub fn java_model(domains: usize, classes: usize, methods: usize) -> Model {
    let mut b = ModelBuilder::new();
    let lang = LanguageId::new("java");
    let mut rng: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = move |n: usize| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % n as u64) as usize
    };
    let mut namespaces = std::collections::BTreeMap::new();
    let mut method_ids = Vec::new();
    for c in 0..classes {
        let d = c % domains;
        let role = ROLES[(c / domains) % ROLES.len()];
        let pkg = format!("com.acme.d{d}.{role}");
        let ns = *namespaces
            .entry(pkg.clone())
            .or_insert_with(|| b.entity(&format!("java:{pkg}"), EntityKind::Namespace, &pkg));
        let file = format!("src/main/java/com/acme/d{d}/{role}/C{c}.java");
        let cname = format!("C{c}");
        let class = b.entity(&format!("java:{pkg}.{cname}"), EntityKind::Class, &cname);
        b.set_language(class, &lang);
        b.set_parent(class, Some(ns));
        b.set_source(class, &file, Range::new(0, 0, 200, 0), None);
        for m in 0..methods {
            let mname = format!("m{m}");
            let id = b.entity(
                &format!("java:{pkg}.{cname}#{mname}"),
                EntityKind::Method,
                &mname,
            );
            b.set_language(id, &lang);
            b.set_parent(id, Some(class));
            b.set_source(
                id,
                &file,
                Range::new(m as u32 * 4 + 1, 0, m as u32 * 4 + 3, 0),
                None,
            );
            method_ids.push(id);
        }
    }
    for (i, &from) in method_ids.iter().enumerate() {
        for _ in 0..2 {
            let to = method_ids[next(method_ids.len())];
            if to != from && i % 3 != 0 {
                b.relate(&RelationKind::Calls, from, to, Provenance::TreeSitter);
            }
        }
    }
    b.build()
}
