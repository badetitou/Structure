# structure-model — Structure as a library over a Model

`structure-model` (`crates/model`) classifies a [`model_core::Model`](https://github.com/badetitou/Model)
into `layer × domain` cells and builds the views on top: matrix, graph, impact.
The host builds the Model (any frontend, any indexer: fluid-coding uses
`model-factory`) and passes it in. The crate does no I/O. It is the surface the
CLI, the wasm build and the desktop app use too.

Depends on Model **0.12** (`model-core`, `model-analysis`, `model-treesitter`,
`model-lang-java`, `model-lang-typescript`, `model-lang-pharo`; `model-factory`
in `structure-core`). A host must use the same Model version, so that both sides
share one `Model` type.

```toml
structure-model = { git = "https://github.com/badetitou/Structure", tag = "v0.6.0" }
```

## Usage

```rust
use structure_model::{builtin_rules_for, classify, matrix, graph, impact,
                      GraphOptions, Lens, Propagation, Direction};

let rules = builtin_rules_for(&model)?;               // rules of every language of the Model
let cls = classify(&model, &rules, Lens::LayerDomain)?;
let m = matrix(&model, &cls)?;                        // cells, members, edges by relation kind
let g = graph(&model, &cls, &GraphOptions::default())?;
let r = impact(&model, &cls, &changed_keys,
               &Propagation { direction: Direction::Callers, max_depth: None })?;
```

Project rules: `parse_rules(&toml)?` on the host's `.structure/rules.toml`,
merged over the built-ins with `RuleSet::merge`. In-memory sources (tests, the
browser): `model_from_sources(language, &files)`.

## API

| Function | Result |
| --- | --- |
| `classify(&Model, &RuleSet, Lens)` | `Classification`: a `Placement` (layer, domain) per top-level entity key, the layers, the languages and their tier, the module tree. |
| `matrix(&Model, &Classification)` | `Matrix`: cells with their members, cell-to-cell edges counted by relation kind, stats. Built from the classification alone. |
| `graph(&Model, &Classification, &GraphOptions)` | `ViewGraph`: placed top-level entities (`ViewNode`, with their cell) and their relations aggregated by kind (`ViewEdge`), with optional node and edge limits. |
| `impact(&Model, &Classification, &[String], &Propagation)` | `ImpactResult`: changed entities and cells, impacted cells and reached entities with their distance, and the changed keys that name no placed entity (`unplaced_keys`, data not an error). |
| `builtin_rules(Language)`, `builtin_rules_for(&Model)`, `parse_rules(&str)` | Rules. |
| `reach`, `Project`, `impact_kinds` | Lower level propagation across several projects with cross-project links (used by the app). |

Every result is deterministic and sorted. The relations an impact follows are
`impact_kinds()`: calls, references, declared types, accesses, throws,
overrides, inherits, implements.

`Propagation`, `Direction` (callers, callees, none) and `PropagateOptions` are
re-exported, so a host needs no dependency on `structure-ir`. `ModelDirection`
is `model-analysis`'s own direction type.

## Membership

Placements are per top-level entity: class, interface, enum, struct, trait,
type alias, free function. A method, field or constructor belongs to the cell of
its owner type, found by containment. A Rust `impl` block is not a type of its
own: its methods and relations (`impl Trait for Type` included) count on `Type`.

## Languages

Each entity is classified by the rules of its own language, so a Model of
several languages gives one matrix.

| Language | Tier | Notes |
| --- | --- | --- |
| Java, TypeScript, Pharo, Rust | dedicated | own layers and rules (`crates/lang/rules/*.toml`). |
| any other (Python today) | generic | Model containers as units, module domains, path-based layers (`generic.toml`), `unknown` otherwise. |

Rust: types and free functions are top-level, the domain is the crate then the
module path. A language is never an error: `Classification.languages` and
`Matrix.languages` list each language, its tier and the entities left out
(`LanguageReport.skipped`). Only a Model with nothing classifiable gives
`STRUCTURE_LANGUAGE_UNSUPPORTED`.

Rules can be restricted to some languages (`languages = [...]`) and each
language can set its own default domain (`[language.<id>.domain]`); see
[`crates/lang/rules/README.md`](../crates/lang/rules/README.md).

## What Structure reads from the Model

- Symbols, ranges, supertypes and relations (`Calls`, `References`,
  `DeclaredType`, `Inherits`, `Implements`...) come from the Model.
- Annotations are the entity properties `annotations` (Java) and `decorators`
  (TypeScript, Model 0.12): `@Component`, `@Injectable` place a class without
  reading any source. TypeScript field, property and parameter types are
  `DeclaredType` relations, which the `uses` matchers see.
- HTTP endpoints (`http.endpoints`, `http.verb`, `http.path`), HTTP calls
  (`http.calls`) and GWT RPC (`rpc.service`, `rpc.calls`) are properties set by
  the Model's enrichers. Structure turns them into ports and links them
  (`crates/core/src/http_link.rs`, `rpc_link.rs`), adding `Remote` edges
  between front and back.

## Errors

`StructureError` has stable codes (`StructureError::code`): `STRUCTURE_RULES_PARSE`,
`STRUCTURE_LENS_UNKNOWN`, `STRUCTURE_LANGUAGE_UNSUPPORTED`, `STRUCTURE_ANALYSIS`.
No `anyhow` crosses the crate boundary.

## Wire types

`Classification`, `Matrix`, `ViewGraph`, `ViewNode`, `ViewEdge`, `ImpactResult`
and the rules (`RuleSet`, `Rule`, `DomainSpec`) derive serde. The `ts` feature
derives their TypeScript declarations (ts-rs) and forwards `structure-ir/ts` and
`structure-classify/ts`: no other feature to enable.

## Performance

`classify + matrix` on 3 000 entities: about 5.7 ms; with `graph`: about 8 ms
(`cargo bench -p structure-model`). Set `STRUCTURE_BENCH_PROJECT` to a project
directory to time a real mixed-language Model.

## Known gaps

- On the Angular realworld golden, layer accuracy is 32/34: two services are
  still misplaced even though TypeScript declared types are now in the Model.
  The cause is not investigated yet.
- Symbol ids are Model keys, so ids differ from the old tree-sitter analyses.
- Pharo has no golden test yet.
- The Model does not record constructor parameter injection for HTTP clients;
  a class issuing `http.calls` is taken to use `HttpClient`.
