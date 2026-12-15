# Changelog

All notable changes to Structure are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/). Pushing a `v*` tag builds the
browser extension and attaches it to the GitHub release.

## [Unreleased]

## [0.7.0] - 2026-12-15

### Added

- Refactoring detection in the browser extension's pull-request analysis (Model's
  `model-refactor`): the base side is rebuilt in memory from the head sources and the diff
  (reverse patch, renames, deletions; `structure-git::patch`), or fetched at the merge base
  when the diff does not apply (two more API calls, said in the scope). `Impact.refactorings`
  lists the steps with confidence, `approximate` and counted evidence, each entity placed in
  its cell, moves across cells, the changes not explained and what was not looked for.
- Lines changed only by a refactoring (inside the spans of exact steps, or a call site that
  only swaps the names of a rename or move) are no longer changed seeds; their cells are
  `Impact.refactored_cells`.
- Structure tab: refactored cells in their own colour, moves across cells as dashed arrows,
  and a Refactorings panel.
- `structure_model::Sources`: in-memory sources that keep their tree-sitter fragments;
  `with_changes` re-parses only the changed files. `structure_model::refactor` (`detect`,
  `project`, `explained`, `merge`).

### Changed

- Dependencies: `model-*` 0.12 -> 0.14; new `model-refactor` 0.14.
- In-memory models (`model_from_sources`) carry body fingerprints.
- Breaking (Rust API): `structure_wasm::analyze_pr` takes a `BaseInput`; the wasm
  `PrAnalysis` constructor takes optional base sources, and `base_problem` says when they
  are needed.

## [0.6.0] - 2026-12-03

### Added

- `structure_model::impact(&Model, &Classification, changed_keys, &Propagation)` returns an
  `ImpactResult`: changed entities and cells, impacted cells and reached entities with their
  distance, and the changed keys that name no placed entity. Sorted, deterministic.
  `Propagation`, `Direction` and `PropagateOptions` are re-exported.
- `ViewGraph`, `ViewNode`, `ViewEdge` and `ImpactResult` are serde types. Feature `ts` of
  `structure-model` (and of `structure-classify`) derives TypeScript for them and for
  `RuleSet`, `Rule`, `DomainSpec`, `Classification` and `Placement`, and forwards
  `structure-ir/ts`.
- Model 0.12: TypeScript class decorators (`@Component`, `@Injectable`) come from the Model's
  `decorators` property and TypeScript field, property and parameter types from its
  `declared_type` relations, so classes are placed without reading any source.
- The `classify + matrix + graph` benchmark runs on 3 000 entities (about 8 ms).

### Changed

- Dependencies: `model-*` 0.11 -> 0.12.
- Breaking (Rust API): `ViewNode::kind` is a `String`, and `structure_model::Direction` is now
  the impact direction (`model-analysis`'s is `ModelDirection`).
- Breaking (Rust API): `structure_model::to_graph_with` is gone; `to_graph(&Model)` reads
  decorators from the Model, and the pipeline and wasm no longer read sources for them.
- Docs: `docs/model-substrate.md` (a proposal) is now `docs/structure-model.md`, the guide of
  the library; the architecture notes, README and CLAUDE.md no longer describe the removed
  language frontends and SCIP crates.

## [0.5.0] - 2026-12-03

### Added

- Graph view, layered layouts: "Layers (rows)" and "Layers × communities" pull every node onto
  its architectural layer row (and community column). Padded regions can be drawn around
  Louvain communities.
- Graph view, conformance: an edge pointing up the layer order is a back-call (red, dashed),
  an edge skipping a layer is dashed, and two adjacent layers with no direct dependency get a
  dotted "no dependency" marker. Rows show their back-call count.
- Graph view, edges: "Focus + violations" (default) draws only violations and the edges around
  the hovered, reached or selected nodes; "All dependencies" keeps the previous display.
- Graph view, row height: drag a row border, use the toolbar slider, or set the app-wide default
  in Options (160–1200, saved).
- Graph view, selection: right-click an entity to collapse its class (or the classes of the
  whole selection); "Collapse" and "Expand" (Backspace, Space) act on the whole selection;
  "Collapse all" folds every class.
- `structure-model` classifies every language the Model holds instead of failing with
  `STRUCTURE_LANGUAGE_UNSUPPORTED`. Classification is per entity language: a mixed Rust +
  TypeScript Model no longer classifies Rust as TypeScript.
- Rust is a dedicated language: structs, enums, unions, traits, aliases and free functions are
  top-level, methods and `impl` blocks (`Type:` keys) fold into their type, the domain is the
  crate then the module path, and `crates/lang/rules/rust.toml` ships the usual layers
  (`entry`, `web`, `domain`, `model`, `infrastructure`, `util`, `test`).
- Generic tier for any other language (Python today): Model containers as units, module
  domains, path-based layers (`crates/lang/rules/generic.toml`), `unknown` otherwise.
- Rules: `languages = [...]` on a rule restricts it to some languages (default: all),
  `[language.<id>.domain]` sets a language's own default domain, `strategy = "module"` names
  domains after modules. `builtin_rules_for(&Model)` combines the built-in rules of every
  language of a Model; `builtin_rules(language)` now applies to that language only.
- Wire: `Classification.languages` and `Matrix.languages` (`LanguageReport`: language, tier
  `dedicated` | `generic`, skipped entities); `Language` is open (`rust`, any id as a string).
- `structure analyze` detects Rust (`Cargo.toml`) and Python (`pyproject.toml`, `setup.py`,
  `setup.cfg`, `requirements.txt`) and prints the tier of each language.

### Changed

- Breaking (Rust API): `structure_ir::ir::Language` is no longer `Copy` and gains `Rust` and
  `Other(id)`; `structure_lang::frontend` takes `&Language` and returns an `Option`.
  The JSON form of the existing languages is unchanged.

## [0.4.0] - 2026-12-03

### Added

- `structure --version` prints the version and exits.
- `structure analyze --members` lists the top-level symbols of each cell (`cells[].members`).
- New crate `structure-model`: the library over a `model_core::Model`. `classify`,
  `matrix` (membership, `kind_edges` by relation kind, `members`), `graph` (view graph
  with cell ids), `impact` (propagation with `model-analysis`, projected onto cells),
  `parse_rules` and `builtin_rules`. Errors are `StructureError` with stable codes
  (`STRUCTURE_RULES_PARSE`, `STRUCTURE_LENS_UNKNOWN`, `STRUCTURE_LANGUAGE_UNSUPPORTED`,
  `STRUCTURE_ANALYSIS`). Benchmark: classify + matrix on ~3 000 entities, about 5 ms.
- Wire types: `Classification.layers`, `Cell.members`, `Matrix.kind_edges` (`KindEdge`);
  all additive, omitted from JSON when empty.

### Changed

- `LayerId` is ordered (`Ord`), so it can key maps.
- `model-*` dependencies pinned to 0.11.0.
- Breaking: each project is built by `model-factory` (SCIP indexing and reuse,
  tree-sitter extraction, linking), and the classifier reads its graph from the
  Model. Symbol ids are Model keys (`model java . . p/Svc#`) instead of
  package-qualified names; SCIP analyses already used SCIP ids.
- GWT RPC services and methods are matched by qualified name and method name
  (GWT does not overload remote methods); the stats no longer count non-service
  `X.Util` receivers as maybe-calls.
- A TypeScript class whose methods issue HTTP requests counts as using
  `HttpClient`, since Model does not record constructor parameter types.
- The wasm analysis of a pull request runs on an in-memory Model
  (`structure-model`), with TypeScript decorators read from the sources.
- Impact propagation runs on `model-analysis` in the app, the pipeline's history
  impacts and the wasm analysis (`structure-model::reach`). Cross-project links (HTTP,
  GWT RPC) are followed between the Models. `structure-highlight::highlight` takes
  the reach as a callback, and its Graph-based `propagate` is removed. Each
  analysis keeps its Models in memory.

### Removed

- Crates `structure-lang-java`, `structure-lang-ts`, `structure-lang-pharo` and
  `structure-scip`: the frontends and the SCIP reader are replaced by
  `model-factory` and the `model-*` crates. `structure-lang` is now the
  detection-only registry.

## [0.3.5] - 2026-12-04

### Changed

- The graph view no longer changes detail level with zoom. Classes, interfaces and
  enums are always visible, with their methods, constructors and fields collapsed
  inside; double-click or Space expands a group, Backspace collapses it.

## [0.3.4] - 2026-12-03

### Fixed

- The browser extension shows the graph view again: the pull-request analysis now
  provides the symbol graph (default lens).

## [0.3.3] - 2026-12-02

### Added

- Shift-click graph nodes to toggle a group selection, then drag a selected node
  to move the group together. Shift-Enter provides the keyboard equivalent;
  Escape clears the selection.
- Shift-drag the background to draw a selection rectangle and add enclosed visible nodes.
  Normal background dragging continues to pan.

### Changed

- Replace the custom graph renderer and pointer gestures with Cytoscape.js in
  both the desktop app and web extension, retaining worker-based force layouts,
  level of detail, matrix colours, impacts and pins.

## [0.3.2] - 2026-12-02

### Added

- A graph **Layout** selector: Free force, Community islands, Application
  islands, and Applications + communities, with multiple gravity centres and
  weaker cross-group springs. Free force is the default; matrix colours remain
  independent of placement.
- **Re-index commit** runs full SCIP indexing for the selected historical
  snapshot, replacing its cached graph and impact only on success. Failures are
  surfaced without silently switching to tree-sitter-only analysis.
- Analysis warnings can be dismissed and long warnings are height-limited so
  they do not obscure the graph or matrix.

## [0.3.1] - 2026-12-02

### Changed

- Updated `model-core`, `model-scip` and `model-link` from `0.7` to `0.10.1`,
  including support for scip-java's typed range encoding and upstream
  performance improvements.

## [0.3.0] - 2026-12-02

### Added

- **Graph view** in the Views menu: a Canvas force-directed graph with pan,
  zoom, fit, keyboard navigation and draggable, pinnable nodes.
- Desktop graph nodes represent actual symbols, coloured by their matrix
  position using the existing category palette. **All symbols** removes the
  response limits; Louvain communities and level of detail keep large graphs
  navigable while layout and community detection run in Web Workers.
- **Impact distances** hides category and hover colours, leaving changed
  symbols and the existing impact-distance ramp, with unaffected nodes dimmed.
- Double-click an entity to pin its reach colours while moving the pointer;
  repeat, press Escape, or use **Unpin colours** to release the colour pin.
- The browser extension and embedded viewer can display the graph using
  matrix-cell nodes; individual-symbol graphs are currently desktop-only.

### Fixed

- Graph hover highlights transitive reaches and reached-by paths.

## [0.2.3] - 2026-11-23

### Changed

- Updated Model to the crates.io release `0.7.0`: `model-core`, `model-scip`
  and `model-link` move from `0.5` to `0.7`.

## [0.2.2] - 2026-11-23

### Changed

- Updated Model to the crates.io release `0.5.0`: `model-core`, `model-scip`
  and `model-link` move from `0.3` to `0.5`. Model 0.4 adds relation kinds
  (`DeclaredType`, `Accesses`, `Throws`, `Overrides`) and new crates; Structure
  uses none of the breaking GraphQL or index-API changes, and its build and
  tests pass unchanged.

## [0.2.1] - 2026-11-19

### Changed

- Switched Model to the crates.io release `0.3`: Structure now depends on
  `model-core`, `model-scip` and `model-link` directly, instead of the git
  `model` facade. Its breaking GraphQL refactor does not affect Structure,
  which only uses the SCIP reader/linker and the index pipeline.

## [0.2.0] - 2026-11-17

Re-architecture for stability (#68): languages, layers, views and highlight
sources are pluggable. Target and remaining gaps: `docs/architecture.md`.

### Added

- **Configurable layers**: rules files declare their layers (`[[layer]]` with
  `id`, `label`, `order`); a project's `.structure/rules.toml` can add layers
  or relabel and reorder the built-in ones. A rule on an undeclared layer is an
  error naming the file and the layer. Editing the rules file reloads the
  matrix without re-indexing or re-parsing (automatic, or "Reload rules" in
  the options); an invalid file keeps the current matrix and shows the error.
- **Highlight overlays**: impacts are kept as named overlays with their own
  colour. "Keep" pins the current impact; a selector above the matrix (shown
  from two overlays) selects one, and cmd-click (macOS) / ctrl-click selects
  several, drawn together as colour bands per cell.
- **Several matrix views**: Views → "New matrix view" opens another matrix;
  each matrix panel keeps its own display options (mode, transpose, align,
  HTTP/RPC links) and its own lens: `layer × domain` (inferred domains, the
  default) or `layer × package` (raw packages / directories).
- **Repositories with several languages**: a root holding e.g. a Java backend
  and a TypeScript frontend is analysed as one project per language
  (`<dir> (java)`, `<dir> (typescript)`, with `index.<language>.scip`) and
  merged, so HTTP calls between them are linked. The browser extension does
  the same for a pull request.
- CI on every pull request: Rust (fmt, clippy, tests) and UI (vitest,
  svelte-check).

### Changed

- A multi-project analysis merges the roots' layers by id: the first root's
  labels and order win, and layers only a later root declares are appended
  after them (before `unknown`), so a later root no longer overrides a label.
- The default rules moved to `crates/lang/rules/` (error messages still name
  `rules/<lang>.toml`).
- A Java repository with a `package.json` and real `.ts`/`.tsx` sources is now
  analysed as two projects (Java only before).
- Internals: a `Session` in `structure-core` owns the analysis cache (the Tauri
  commands are thin wrappers); the UI wire types are generated from Rust
  (`app/ui/src/generated/`); a pure `structure-lang` registry is shared by the
  desktop and wasm builds; an optional per-language `Indexer`; HTTP and GWT RPC
  links go through protocol ports and linkers; a pure `structure-highlight`
  crate computes impacts; the UI state is split into stores and views go
  through a `ViewContext`.

### Fixed

- A commit impact of a multi-language project at the repository root no longer
  names the snapshot after the commit SHA (its cells now match the working
  tree).
- Impact finds the changed symbols when a folder expands to a single
  sub-project, and a commit impact on such a folder no longer fails with
  "cannot detect language".
- A working-tree impact with invalid project rules keeps the cached analysis.
- Lens panels keep their zoom and open groups while a lens loads, show and
  retry overlays they cannot map, and no longer drop a selection made in
  another panel.

## [0.1.3] - 2026-11-16

### Fixed

- The release workflow gives Firefox Add-ons the listing category
  (Web Development), which it requires for the first listed version.

## [0.1.2] - 2026-11-16

### Added

- Structure is released under the MIT license (`LICENSE`).

### Fixed

- The release workflow sends the license to Firefox Add-ons, which rejected
  the 0.1.1 submission without one.

## [0.1.1] - 2026-11-16

### Changed

- The Structure panel of the browser extension uses GitHub's panel padding.
- The release workflow uses the Node 24 versions of the GitHub actions.

## [0.1.0] - 2026-11-16

First public release: a proof of concept, local only.

### Added

- **Analysis pipeline**: tree-sitter frontends for Java, TypeScript and Pharo
  (Tonel `.st`) extract classes, ranges, annotations and supertypes; SCIP
  indexes (`scip-java`, `scip-typescript`) add compiler-accurate `Call`,
  `Uses` and `Implements` edges. An existing `index.scip` is reused; without
  one, Structure falls back to tree-sitter edges.
- **Classification**: TOML rules assign each class a layer and a domain, with
  built-in rules for Spring, Stripes, MyBatis, JPA, Angular, NestJS and Pharo
  packages, and per-project overrides in `.structure/rules.toml`. Domains come
  from packages and modules, including package-by-feature layouts.
- **Layer × domain matrix**: symbols fold into cells, edges are aggregated
  between cells.
- **Impact**: a git diff (working tree or `base..head`) maps to changed cells
  and to the cells that depend on them, by distance.
- **Multi-root analysis**: several project folders in one matrix. TypeScript
  HTTP calls are linked to Spring and JAX-RS endpoints (including mappings
  inherited from interfaces and generated OpenAPI sources); GWT RPC calls are
  linked to their service implementations.
- **Pharo**: message sends become `Call` edges, resolved through `self`/`super`,
  class receivers and unique selectors.
- **CLI** (`structure analyze`, `structure impact`): JSON output, per-phase
  timings, counts and peak memory.
- **Desktop app** (Tauri 2, Svelte 5): dockable panels, zoom and pan, hover
  tracing, Normal / Dense / Flame views, swapped axes, git history with
  per-commit impact, a Diff panel, and front/back domains aligned on shared
  rows.
- **Browser extension** (Chrome, Edge, Firefox): a *Structure* tab on GitHub
  pull requests that shows the PR's matrix and impact, computed in the browser
  with WebAssembly. Works for Java, TypeScript and Pharo repositories.
- **Release workflow**: a version tag builds the extension, attaches it to the
  GitHub release and, when the store secrets are set, submits it to Firefox
  Add-ons and the Chrome Web Store.

[Unreleased]: https://github.com/badetitou/Structure/compare/v0.3.3...HEAD
[0.3.3]: https://github.com/badetitou/Structure/compare/v0.3.2...v0.3.3
[0.3.2]: https://github.com/badetitou/Structure/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/badetitou/Structure/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/badetitou/Structure/compare/v0.2.3...v0.3.0
[0.2.3]: https://github.com/badetitou/Structure/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/badetitou/Structure/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/badetitou/Structure/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/badetitou/Structure/compare/v0.1.3...v0.2.0
[0.1.3]: https://github.com/badetitou/Structure/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/badetitou/Structure/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/badetitou/Structure/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/badetitou/Structure/releases/tag/v0.1.0
