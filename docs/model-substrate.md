# Structure on top of badetitou/model — design

Status: proposed (2026-12-03). Scope: how Structure stops owning a code model
and becomes a library that a host (first fluid-coding) links against. Issues
and PRs follow the order in [§7](#7-work-breakdown). Current architecture:
[`architecture.md`](architecture.md). Historical POC plan: [`plan.md`](plan.md).

## 1. Context

fluid-coding today runs the `structure` CLI as a subprocess. That integration
is being deleted. Its problems are structural, not cosmetic:

- `structure analyze` output carries cells as `{id, layer, domain, size}` only.
  A host cannot tell which entity sits in which cell, so it cannot highlight
  or drill down.
- The CLI has no `--version`, so a version check cannot succeed.
- Structure owns an IR (`structure-ir`) and three language frontends
  (`lang-java`, `lang-ts`, `lang-pharo`) that duplicate `model-lang-*` in
  badetitou/model.
- Structure uses Model only as a SCIP-linking helper
  (`crates/core/src/bridge.rs`, `model-core`/`model-scip`/`model-link`).
- `crates/highlight` is a second impact/propagation engine next to
  `model-analysis::impact`.

Structure already has the right core: `classify` computes placements from
`RuleSet` (`.structure/rules.toml`) and lenses, keyed by top-level symbol id
(`crates/ir/src/model.rs`, `Classification.placements`). The change is about
the *substrate* (what Structure reads) and the *surface* (what it exports),
not about the classification rules.

## 2. Decisions

| # | Decision | Why |
| --- | --- | --- |
| D1 | `model-core` is the only code model. `structure-ir::Graph` is replaced by a read-only view over a `model_core::Model`. | One model for fluid-coding and Structure; keys and relations come from one place. |
| D2 | Pin `model-*` to **0.10.1** (the version fluid-coding's `reset/r2-model` uses through `model-factory`/`model-detect`). Structure already pins `model-core` 0.10.1. | Same types on both sides of the host boundary. |
| D3 | Public library crate `structure-model` (new, `crates/model`) is the stable surface. `core`, `cli`, `wasm` and the app build on it. Pure: no filesystem access beyond what the caller passes in. | Host links one crate; I/O stays in `core`/`cli`. |
| D4 | Classification is driven by Model entity keys. Placements are keyed by the entity key `model-core` gives. Granularity stays top-level (class / type). Members map to their owner through containment (see §3.2). | Keeps the existing layer × domain semantics; no per-method cell logic. |
| D5 | Structure's own language frontends are removed once `model-lang-*` reaches parity on the golden tests (`tests/golden/`). Until then they stay behind the existing `Frontend` trait, unused by the new API. | Avoids a flag-day; parity is measurable. |
| D6 | Impact propagation is `model-analysis::impact`. `crates/highlight` keeps only the projection: entities → cells, highlight roles, serialisation. | One engine across the ecosystem. |
| D7 | Structure-specific facts are **enrichers**: functions `&mut Model` → adds relations (`RelationKind::Other("http")`, `Other("rpc")`) and entity properties. They live in Structure until Model accepts them upstream. | Model stays generic; Structure keeps its framework knowledge without forking Model. |
| D8 | Errors on the public surface are typed (`thiserror`) with stable string codes (`STRUCTURE_RULES_PARSE`, …). No `anyhow` in `structure-model`. | Host can match on codes; part of the wire contract. |
| D9 | Wire types derive serde and `ts-rs` behind a `ts` feature; fluid-coding generates its TS from them. | Same contract as the existing `structure-ir` `ts` feature. |
| D10 | Distribution: git tag `vX.Y.0` of `badetitou/Structure` first (fluid-coding pins the tag). crates.io publication once the API has survived one release. | Avoids publishing an API that has not been used yet. |

## 3. Library API (target)

Everything below is in `structure-model`. No function reads files, env or the
network.

```rust
// Rules: the host reads .structure/rules.toml, we parse the string.
pub fn RuleSet::parse(toml: &str) -> Result<RuleSet, StructureError>;
pub fn RuleSet::builtin(lang: ModelLanguage) -> RuleSet;   // used when no rules file

// Classification: keys are Model entity keys (top-level types).
pub fn classify(model: &Model, rules: &RuleSet, lens: &Lens)
    -> Result<Classification, StructureError>;

// Matrix: layers, domains, cells with membership, cell->cell edges by kind.
pub fn matrix(model: &Model, cls: &Classification) -> Matrix;

// Graph view: nodes = types (or entities) with their cell id, edges from relations.
pub fn graph(model: &Model, cls: &Classification, opts: &GraphOptions) -> ViewGraph;

// Impact: seeds -> model-analysis propagation -> cells.
pub fn impact(model: &Model, cls: &Classification, seeds: &[Seed], opts: &PropagateOptions)
    -> Highlight;
```

### 3.1 Wire types

- `Classification` as today (placements, `domain_tree`), keyed by entity key.
- `Matrix` gains: `cells[].members: Vec<EntityKey>` (additive), a lookup
  `entity_cell: BTreeMap<EntityKey, CellId>` (or the same information in
  `members`, whichever is cheaper), `edges[].kinds: { kind -> count }` by
  `RelationKind`, `stats { entities, types, relations, unclassified }`.
- Existing `http_edges` / `rpc_edges` become entries in `edges` keyed by the
  relation kind `Other("http")` / `Other("rpc")`; the old fields stay as views
  for the current UI until the UI moves (additive first, breaking later).

### 3.2 Membership of members

Placements are per top-level type. A method, field or constructor has no
placement of its own: it belongs to the cell of its **owner type**, found by
containment (the `Namespace`/`File` → type → member relations Model already
records). `members` of a cell lists the top-level types; `cell_of(member)`
walks to the owner. Documented in the crate docs; no per-member cells in v1.

### 3.3 Breaking changes (to be listed per PR in `CHANGELOG.md`)

- `structure-ir::Graph` is no longer the input of `classify`/`matrix` (PR 5).
- `Matrix` JSON gains fields (additive). `analyze` JSON gains `members` (additive).
- The CLI gains `--version` (additive).
- The `lang-*` crates are removed (PR 9): consumers must use `model-lang-*`.

## 4. Fact-by-fact: Structure-specific knowledge

| Fact today | Where it lives | Choice | Why |
| --- | --- | --- | --- |
| Java/TS symbols, ranges, supertypes, `Uses` | `lang-java`/`lang-ts` | **Model** (`model-lang-java`/`-typescript`) | Already there; parity checked by golden tests. |
| Pharo classes, methods, superclass, `Uses` | `lang-pharo` | **Model** (`model-lang-pharo`) | Same. Structure's sends counter is dropped; Model's `Calls` cover it. |
| SCIP `Call`/`Uses`/`Implements` linking (`bridge.rs`) | `core/bridge.rs`, `scip` | **Model** (`model-scip`, `model-link`) | Duplicates Model; keep only Structure's indexer invocation. |
| `ext:<Name>` external types | `lang-*` naming | **Model**: external types are entities of Model's own kind, if Model has one. If not, upstream issue M1 | Naming is a frontend concern. |
| Annotations on symbols | `Symbol.annotations` | **Model property** if `model-core` supports properties on entities; otherwise enricher now and upstream issue M2 | Generic metadata, useful beyond Structure. |
| HTTP `Requires` (TS) ↔ `Provides` (Java endpoints) | `ports`, `core/http_link.rs` | **Enricher** (Structure) adds `RelationKind::Other("http")` edges; endpoints are entities of a custom kind `http-endpoint` (needs M1) | Framework knowledge; only the edge type is generic. |
| GWT RPC services and implementations | `core/rpc_link.rs` | **Enricher** (Structure) adds `Other("rpc")` edges using `Overrides`/`Implements` from Model | GWT is Structure's concern. |
| Interface-call propagation | `highlight::propagate` over `Edge`s | **Model impact** with `PropagateOptions { kinds: [Calls, References, Overrides, Implements], direction: Both }`. Verify on the golden samples; no upstream issue unless the result differs | `model-analysis` already has a relation-kind filter and direction. |
| Impact + cell projection | `crates/highlight` | **Structure**: projection only (D6) | Cells are Structure's concept. |

## 5. Upstream issues for badetitou/model (to be filed there, not here)

Finding from PR #114–#126: `model-lang-java` already records annotations as
the `annotations` property (list of strings), HTTP endpoints as `http.endpoints`
and `http.verb`/`http.path`, and GWT RPC as `rpc.service`/`rpc.calls`, and
`model-factory` runs the enrichers. M1 and M2 are therefore smaller than first
written: check the remaining gaps before filing.

Summary:

- **M1** — Document and expose a way for a plugin to add entity kinds (e.g.
  `http-endpoint`) and external-type entities, with serde support. Needed by the
  HTTP enricher.
- **M2** — Entity properties (key → typed value), e.g. annotations, that survive
  the binary cache and serialisation. Needed by the annotation fact; optional
  if the enricher keeps them.
- **M3** — `model-analysis::impact` exposes the relation-kind filter and
  direction through the public API used by hosts (verify first; drop if
  already exposed).

Model itself is **not** touched from this repository.

## 6. Performance and quality bars

- `classify` + `matrix` on ~3 000 entities: under 100 ms on the reference
  machine. A criterion benchmark (`crates/model/benches/`) fails the CI job
  when the median exceeds the bar (or is reported with the number, first pass).
- Golden parity: the `tests/golden/` expectations must match on the Model
  frontends before `lang-*` is removed (PR 9).
- `scripts/verify.sh` passes for every PR, as CLAUDE.md requires.

## 7. Work breakdown

Status of the PR (issues #115–#126): done — #115 (`--version`), #116
(crate, errors, wire re-exports), #117 (`parse_rules`, `builtin_rules`), #118
(adapter; classify on a Model), #119 (matrix membership and kind edges), #120
(graph view), #121 (benchmark, about 5 ms), #123 (the linkers read the Model's
ports; GWT RPC matches services and methods by qualified and method name, as
GWT forbids overloaded remote methods), #124 (`structure-lang-java`,
`structure-lang-ts`, `structure-lang-pharo` and `structure-scip` are removed;
`structure-lang` is the detection-only registry; the pipeline builds each unit
with `model-factory`), #125 (`analyze --members`; wasm analyses in-memory
Models), #122 (impact propagates with `model-analysis` on the app path:
`structure-model::reach` walks each project's Model, following cross-project
`Remote` links level by level; each `Analysis` keeps its Models, and
`structure-highlight` takes the reach as a callback). Not done: #126 (no tag:
a `v*` tag builds the extension and publishes a release).

Known gaps, found by the golden tests: TypeScript constructor parameter types
and property types are not recorded by Model, so `uses` (`HttpClient` is taken
from `http.calls`; `BehaviorSubject` in fields is not seen) misses two Angular
services of the realworld golden (layer accuracy 32/34). Symbol ids are Model
keys, so the impact and graph ids changed for tree-sitter analyses. The Pharo
path (packages from the nearest namespace) has no golden test yet.

Parity, measured on model 0.11.0: a Model from `model-factory` (tree-sitter
only) classified with the Java rules matches both golden oracles on every
class it names: jpetstore 25/25 (one nested class is named differently),
Spring realworld 21/21. The Spring gap was a Structure bug, not a Model one:
Model keeps one namespace per directory, so the adapter now builds the full
dotted Java package from the namespace chain (`io.spring.core.article`) for
the `.core.` and `.domain.` package rules. Pinned by `crates/model/tests/parity.rs`.

One issue = one PR, in this order (dependencies in brackets). Issues:
#114 (this note), #115 (step 2), #116 (3), #117 (4), #118 (5), #119 (6),
#120 (7), #121 (8), #122 (9), #123 (10), #124 (11), #125 (12), #126 (13).

1. **Design note** (this document). Docs only.
2. **CLI `--version`** (independent). Additive.
3. **`structure-model` crate skeleton**: `StructureError` with codes, serde
   wire types, `ts` feature, crate docs. No behaviour yet.
4. **`RuleSet::parse` + builtin rules API** (3). Moves the string-based parse
   into the public crate; `RuleSet::builtin(lang)`.
5. **Model adapter**: `Model` → the inputs `classify` needs (types, owners,
   edges). `classify` runs on the adapter; placements keyed by entity key.
   Golden test: same cells as today for the Java and TS samples (3, 4).
6. **`matrix(&Model, &Classification)`** with membership, `entity_cell`,
   edges by relation kind, stats, `domain_tree` (5). `Matrix.cells[].members` additive.
7. **`graph(...)` view** (6). Used by the existing graph panel later.
8. **Benchmark** for classify + matrix on ~3k entities (5, 6). New dev-dependency
   `criterion`: justified by the performance requirement; say so in the PR.
9. **Impact through `model-analysis`** (highlight delegates; keeps projection) (5).
10. **Enrichers for HTTP and GWT RPC** (3 relations, 2 linkers ported) (5, M1 if
    the custom kind is needed; otherwise a Structure-side kind).
11. **Remove `lang-java`, `lang-ts`, `lang-pharo`, `structure-ir::Graph` from
    the classify path** after golden parity (5, 9, 10). Breaking; own PR.
12. **CLI `analyze` emits membership** (6). Additive `members`. `wasm` and the
    browser extension move to `structure-model` (6, 9).
13. **Release tag + pin doc** for fluid-coding (all above). Usage snippet in the
    release notes. crates.io later (D10).

Refactors go in their own PRs (CLAUDE.md rule 5): 11 is the only one that
deletes code on a live path.

## 8. Usage for a host that already holds a `Model`

```rust
use structure_model::{classify, matrix, RuleSet, Lens};

fn analyse(model: &model_core::Model, rules_toml: Option<&str>)
    -> Result<structure_model::Matrix, structure_model::StructureError>
{
    let rules = match rules_toml {
        Some(t) => RuleSet::parse(t)?,
        None => RuleSet::builtin(structure_model::Language::Java),
    };
    let cls = classify(model, &rules, &Lens::layer_domain())?;
    Ok(matrix(model, &cls))
}
```

(Names above are the target API; the exact signatures are settled in PR 3–6.)

## 9. Open questions for the user

- Model version: 0.10.1 is what both repos use today. Confirm no bump is planned
  before the Model work in progress (Rust tree-sitter frontend, persistent
  cache, typed errors) lands; if it does, pin the new version everywhere at once.
- crates.io names: `structure-model` is proposed; the other `structure-*`
  crates stay internal until D10 says otherwise.
- The browser extension uses `structure-wasm`; it moves to `structure-model`
  in PR 12, which needs `model-wasm` to build for wasm32. To be checked in PR 12.
