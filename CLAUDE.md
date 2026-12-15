# Structure — notes for Claude

Structure analyses a codebase (Java, TypeScript, Rust, Pharo; any other language
through a generic tier) into a call graph,
quotients it into `layer × domain` cells and renders it as an interactive
matrix. Current architecture and roadmap: `docs/architecture.md` (the POC plan
`docs/plan.md` is historical). Rust (cargo), on GitHub (`badetitou/Structure`).

## Commands

- `scripts/verify.sh [fmt|clippy|test|rust|tauri|ui|wasm…]` — every check a
  change must pass (all by default), one line each; a failure prints only its
  errors/tail and keeps the full log in a temp file. Use it instead of running
  the checks by hand, so their output does not fill the context.
- `cargo check --workspace` — fast typecheck
- `cargo fmt --check` — formatting (run `cargo fmt` to fix)
- `cargo clippy --workspace --all-targets -- -D warnings` — lints, must be clean
- `cargo test --workspace` — all tests; `cargo test <name>` for one
- `cargo run -p structure-cli -- analyze <path>` / `cargo build --release`
- `UPDATE_TS_TYPES=1 cargo test -p structure-ir generated_ts_types` — regenerate
  `app/ui/src/generated/` (TS wire types) after changing a type in `crates/ir`;
  `cargo test` fails while they are stale.
- CI: `.github/workflows/ci.yml` (fmt, clippy, tests, vitest, svelte-check; no Tauri app, no wasm build)

## Map

- `Cargo.toml` — virtual workspace (edition 2024); `app/` (Tauri) is excluded.
- `crates/` — one-way deps (as in each `crates/*/Cargo.toml`):
  `ir` <- `lang`; `ir` <- `classify`; `ir` <- `highlight` <- `git`;
  `ir`/`lang`/`classify` <- `model`;
  `ir`/`lang`/`model`/`classify`/`highlight`/`git` <- `core` <- `cli`;
  `ir`/`lang`/`model`/`classify`/`git` <- `wasm` (`classify` dev-depends on `lang`
  for its tests, `lang` never depends on `classify`). The code model is
  `badetitou/model` (`model-*` 0.12 from crates.io); Structure has no language
  frontend, no SCIP reader and no graph IR of its own beyond `structure-ir::Graph`
  (the classifier's input, read from a Model by `model`):
  - `ir` (`structure-ir`): `ir` (Graph/Symbol/Edge/Port), `model`
    (LayerId/LayerDef/Matrix/Classification/Impact/Progress), `highlight` (Anchor/Seed/
    HighlightRequest/Highlight) — contracts, serde only; feature `ts`
    derives the TS declarations (ts-rs; module `ts`, test `generated_ts_types`).
  - `lang` (`structure-lang`): pure (wasm-safe) language registry — `Frontend`
    trait (`language`, `extensions`, `is_source`, `default_rules`,
    `module_separator`, `tier`), `all()`/`frontend()`, `detect_by_paths` (majority
    of sources, ties Java > TypeScript > Pharo > Rust > Python). Java, TypeScript,
    Pharo and Rust have dedicated rules; any other language (Python) gets the
    generic tier. Owns the embedded default rules `crates/lang/rules/*.toml`
    (layer/domain rules and `[[layer]]` declarations, see
    `crates/lang/rules/README.md`), kept as plain strings (validated by
    `classify`'s tests).
  - `model` (`structure-model`): Structure as a library over a `model_core::Model`
    (guide: `docs/structure-model.md`). `classify` (per entity language),
    `matrix`, `graph`, `impact`/`reach` (propagation by `model-analysis`, then
    projection on cells), `builtin_rules_for`/`parse_rules`, `model_from_sources`
    (in-memory sources, no I/O), `StructureError` with stable codes; `adapter`
    reads a Model into the classifier's `Graph` (annotations = the `annotations`
    and `decorators` properties). Feature `ts` forwards `structure-ir/ts` and
    `structure-classify/ts`. Benchmark: `cargo bench -p structure-model`.
  - `classify` (`structure-classify`): `classify` (`RuleSet`: parse, merge,
    validate rules TOML; classification by rules + module separator); `layers` (`Layers`: the
    declared `LayerDef`s sorted by order, `unknown` implicit and last);
    `matrix` — quotient graph (`build_in`/`cell_symbols_in`: ids with a lens prefix);
    `lens` — lens registry (`Lens`: `layer-domain` default, `layer-package` raw
    module paths as a tree; ids, labels, cell-id prefix, `all()`).
  - `highlight` (`structure-highlight`): pure (wasm-safe) highlight model over a
    graph: `HighlightIndex`, `resolve` (anchors → top-level symbols),
    `propagate` (callers/callees BFS), `aggregate` (→ cells; `aggregate_by` with any
    cell mapping, e.g. a lens'), `highlight`.
  - `git` (`structure-git`): `impact` (git diff → `diff_request`, a `git-diff`
    highlight → `Impact::from_highlight`; `ImpactIndex` = `HighlightIndex`), `diff`
    (textual diff of a range for the Diff panel), `patch` (a PR's base
    sources from its head and unified diff: reverse patch, renames) and
    ref/fingerprint helpers (`resolve_base`, `resolve_commit`, `worktree_fingerprint`).
  - `core` (`structure-core`): facade, re-exports `classify`, `layers`, `lens`,
    `matrix`, `impact`, `diff`, `highlight`, `ir`, `model` (the wire types). Own code:
    `lang/` (native marker detection per language; no parsing) and `pipeline/`
    (`mod` analyze/`detect_languages` + `<root>/.structure/rules.toml` merged over
    the defaults; `model_build` builds one `(root, language)` unit as a Model with
    `model-factory` — detection, SCIP indexing and reuse, tree-sitter, enrichers,
    document cache — then reads it into the graph; `multi` analysis units
    `(root, language)` — several roots, or one root per language named
    `<dir> (<language>)` with its own `index.<language>.scip` — merged, first
    unit's layers win; `reclassify` rules re-applied to a cached graph +
    `rules_stamp`; `snapshot`, `history`; `lens`: `lens_cells` maps an impact's
    symbols to a lens' cells) and
    `linker` (`Linker` trait + registry `all()`, `run()`: turns symbol `ports`
    — `Port { protocol, role: Provides|Requires, key }` — into
    `EdgeKind::Remote { protocol }` edges) with its two linkers `http_link`
    (TS `http` `Requires` ports to Java `Provides` endpoints, several units only)
    and `rpc_link` (GWT `gwt-rpc` `Requires` ports to the classes implementing
    the sync service, found from the type hierarchy; one or several roots) and
    `session` (`Session`: owns cached analyses — working trees by canonical
    path + fingerprint, commit snapshots — generations and paging, `reclassify`,
    `lenses`/`matrix`/`impact_cells` per lens; API mirrors the Tauri commands).
- `crates/cli` — bin `structure` (`analyze`, `impact`; calls `pipeline` directly,
  not `Session`). Keep `main` thin.
- `crates/wasm` (`structure-wasm`) — in-memory PR analysis for the browser
  extension (`analyze_pr`, JS glue in `wasm.rs`); `scripts/build-wasm.sh`.
- `app/` — Tauri 2 app: `src-tauri` (thin commands over a managed `Session`), `ui` (Vite + Svelte
  5 + TS, vitest): `src/api.ts` backend wrappers over the generated wire types
  in `src/generated/` (never hand-edited), `src/stores/` rune stores (analysis, impact, selection,
  git, options, lenses; cross-store actions in `session.ts`), `src/*.ts` geometry helpers
  (`lens.ts`: lens ids and pure rules), `src/workspace/` panel registry +
  dockview glue + `context.ts` (`ViewContext`: what views read and do, instead of the stores; per-panel display options in `displays.svelte.ts`/`paneldisplay.ts`), `src/lib/components` Svelte components (`matrix/`, `workspace/`, `ui/`). See `app/README.md`.
- `docs/` — `architecture.md` (current target, roadmap and remaining gaps),
  `structure-model.md` (the library: API, languages, what is read from the Model),
  `plan.md` (historical POC plan), `api.md` (Tauri API contract), `samples/*.json`.
- `scripts/` — fetch and index fixtures; `tests/golden/` — expected classifications.
- `fixtures/` (gitignored) — sample projects. Tests needing them read env
  `STRUCTURE_FIXTURES` (default `<workspace>/fixtures`) and skip when absent.
  The user clones new fixtures and runs their builds/indexers: auto mode refuses
  agents that clone or build outside code, so briefs never ask for it.
- JDKs: default 21. JDK 17 is the Homebrew keg
  `/opt/homebrew/opt/openjdk@17/libexec/openjdk.jdk/Contents/Home`;
  `/usr/libexec/java_home -v 17` wrongly returns JDK 27 here.

## Rules

1. Before calling a change done: `scripts/verify.sh` passes (fmt, clippy with
   `-D warnings`, tests, Tauri app, UI, wasm).
2. No `unwrap()`/`expect()` outside tests and `main` — propagate errors with `?`.
3. No `unsafe` without a `// SAFETY:` comment and the user's agreement.
4. New dependencies only when asked or clearly justified; say why in the report.
5. One change = one concern. Refactors go in their own change.
6. A result with a target metric (link mapping ratio, golden accuracy) is
   reported only once it meets the target; below it, keep improving or say
   exactly what blocks it — no "still low, I'll keep you posted".

## Workflow

- Team and retro history: `.claude/team.md`.
- Start a task with the `task-prep` skill. Issues live on GitHub
  (`badetitou/Structure`, `github-flow` skill): English issues, branch
  `<issue>-<slug>`, PR with `Closes #N`. `.claude/issues/*.md` is the archived
  local tracker (its `remote:` field = GitHub issue number); don't add to it.
- Commit only when asked. No Claude attribution in commits.
- Multi-PR runs (workflows): agents work in the session's own worktree (a hook
  blocks writes to other worktrees). Per PR: implement → a light review
  (correctness + tests, contract when an API changes; no style lens) → fix →
  push, PR, CI; the push/PR/CI step runs on a cheap model. `gh pr merge` is
  allowlisted, so a workflow may merge a green PR when the user asked for
  merging. Close each epic with one cross-cutting review of the whole diff: it
  finds the integration bugs per-PR reviews miss. A run spanning several
  issues gets one session per batch of issues, not one ever-growing session.
