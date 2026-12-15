# Tauri API (UI contract)

The UI talks to the Rust side through eleven commands and one event. The
commands (`app/src-tauri/src/commands.rs`) are thin wrappers over
`structure_core::session::Session`. JSON field names are snake_case; enums are
snake_case strings. Rust definitions live in `crates/ir/src/model.rs`,
`crates/ir/src/ir.rs` and `crates/ir/src/highlight.rs`. Samples:
`docs/samples/matrix.json`, `docs/samples/impact.json` and
`docs/samples/symbol-graph.json`.

The TypeScript declarations of these types are generated from the Rust ones
(ts-rs, feature `ts` of `structure-ir`) into `app/ui/src/generated/`, one file
per type; do not edit them. A field the backend omits when empty or `None`
(`skip_serializing_if`) is optional (`field?: T`), never `null`; `u64` is a
`number`. Regenerate after changing a wire type:
`UPDATE_TS_TYPES=1 cargo test -p structure-ir generated_ts_types` (the same
test, without the variable, fails in `cargo test` when the files are stale).
`app/ui/src/api.ts` re-exports them under the names the UI uses
(`Project` as `ProjectInfo`, wire `Matrix`/`Impact` as `WireMatrix`/`WireImpact`)
and derives the UI-only `Matrix`/`Impact` (edges expanded to `CellEdge`s).
The highlight model (`crates/ir/src/highlight.rs`: `HighlightRequest`,
`Highlight`) is generated too; no command returns it yet. `Impact` is the
`git-diff` highlight seen through `Impact::from_highlight`: `changed_*` are
the symbols/cells of role `changed`, `impacted_*` the others with their
distance.

## Commands

```ts
invoke<Matrix>("analyze", { paths: string[] });
invoke<Matrix>("reclassify", { paths: string[] });
invoke<string>("rules_stamp", { paths: string[] });
invoke<Impact>("impact", { path: string, base: string | null, head: string | null });
invoke<History>("history", { path: string, limit: number | null });
invoke<Diff>("diff", { path: string, base: string | null, head: string | null });
invoke<CellSymbols>("cell_symbols", {
  paths: string[], head: string | null, generation: number, lens: string | null,
  cells: string[], offset: number | null, limit: number | null,
});
invoke<SymbolGraph>("symbol_graph", {
  paths: string[], head: string | null, generation: number,
  lens: string | null, limit: number | null, all?: boolean | null,
});
invoke<LensInfo[]>("lenses");
invoke<Matrix>("matrix", { paths: string[], head: string | null, generation: number, lens: string });
invoke<LensCells>("impact_cells", {
  path: string, head: string | null, lens: string,
  changed: string[], impacted: ImpactedSymbol[],
});
```

- `analyze(paths)` analyzes the Java/TypeScript/Pharo project at `paths` (one folder) and returns the matrix.
  With several paths it runs `pipeline::analyze_many` (front + back analysed
  together; the matrix carries `projects`, and `http_edges` when found). A
  folder holding several languages (markers and sources of each) is analysed
  the same way, one project per language named `<dir> (<language>)`; for such
  a folder `impact`, `history` and `diff` work as for one project (changed
  files are mapped to each language's project). The
  cache key is the sorted, deduplicated canonical paths joined with `"\n"`, so
  one path keeps its old key and the order of `paths` does not matter. An empty
  list is an error. `impact`, `history` and `diff` still take one `path` and
  are not meant for a multi-root analysis: the UI makes no such call
  (their panels are unavailable when the projects have several roots).
- `reclassify(paths)`: applies the rules again (language defaults plus each
  analysed root's `.structure/rules.toml`, merged across roots as `analyze`
  does) to the analysis `analyze(paths)` cached, and returns the new matrix.
  Nothing is indexed, parsed or linked again: classification, layers and
  matrix are recomputed from the cached graph, so `stats` stay the same.
  The matrix carries a new `generation`: `cell_symbols` calls with the old one
  fail with `analysis changed, re-run Analyze`, and an impact shown must be
  computed again. The project's cached commit snapshots are dropped (the next
  commit impact analyses its snapshot again, with the rules of that commit, as
  before); the working-tree analysis stays fresh for `impact` when the rules
  files are the only change. Errors: no cached analysis (`no analysis to
  reclassify, run Analyze`), an invalid rules file (the message names it, see
  `crates/lang/rules/README.md`); the cache is then unchanged. The browser-only samples and
  the viewer do not support it (`Backend.capabilities.reclassify` is false and
  `Backend.reclassify` is absent).
- `rules_stamp(paths)`: an opaque string that changes when a rules file of
  `paths` is created, edited or removed (the analysed roots, after the same
  sub-project expansion as `analyze`, taken from the cached analysis when
  there is one, with the size and mtime of each `.structure/rules.toml`).
  Cheap: the app polls it every 2 s while a project
  is open and calls `reclassify` when it changes. `Backend.rulesStamp`
  is absent outside Tauri, where nothing is watched.
- `impact(path, base, head)`: `base = null` means HEAD vs working tree;
  otherwise `base..head` (`head = null` means working tree). Impact cell ids
  and symbol ids refer to the ids in the `Matrix` from `analyze`.
  When `head` is set, the commit is analysed exactly in a detached checkout
  (not the working tree) at `<git-common-dir>/structure/snapshots/<sha>`; at
  most 8 snapshots are kept (least recently used pruned). The first click on a
  commit may run the SCIP indexer (slow; `analysis-progress` starts with
  `checking out <short sha>`); later ones reuse the snapshot and its
  `index.scip`. The result then carries `matrix`, the snapshot's matrix: show
  it instead of the working-tree one (cells as of that commit; the impact ids
  refer to it). With `head = null`, `matrix` is absent.
- `reindex_snapshot(path, base, head)`: explicit full SCIP indexing of a commit
  (`head` is required), followed by source parsing, linking and impact computation.
  Returns an `Impact` with the refreshed snapshot matrix and a new generation.
  Bypasses the cached analysis, cached SCIP documents and any existing snapshot
  index. The indexer runs in the detached snapshot, never the user's working
  tree; its tools and project dependencies must be available there. Progress uses
  `analysis-progress`, as for `impact`. Indexer failures, missing output and
  unreadable indexes are errors, not tree-sitter-only fallbacks; on failure the
  preceding cached analysis remains usable. A successful result replaces it and
  subsequent ordinary impacts reuse it. The UI refreshes other kept impacts of
  the same commit when selected again. Native only:
  `Backend.capabilities.reindexSnapshot` and `Backend.reindexSnapshot`.
- `cell_symbols(paths, head, generation, lens, cells, offset, limit)`: the top-level symbols of
  the given cell ids (the matrix carries counts only) of lens `lens` (null: the
  default lens, `layer-domain`; an unknown id is an error), sorted by (name, id),
  concatenated in the order of `cells`. `paths` is the set given to `analyze`
  (same key scheme). `head = null` reads the working-tree
  analysis, otherwise the snapshot of that commit: pass the full SHA of
  `Impact.head` (the backend resolves any `head` you gave `impact` to a full
  SHA, and snapshots are cached under it). `generation` is `Matrix.generation`
  of the matrix on screen; if the cached analysis was replaced since (for
  example `impact` re-parsed an edited working tree, or `reclassify` ran), the call fails with
  `analysis changed, re-run Analyze`. Paged: `offset` default 0, `limit` default 500, at most 2000.
  Reads the analyses cached by `analyze` / `impact`; same error when none
  exists. The cache keeps each project's working-tree analysis and at most 2
  commit snapshots (vscode: ~3.5 GB each); snapshots never evict working trees.
  `docs/samples/cell-symbols.json` maps cell ids to their symbols, the data
  the browser-only dev mode serves for `cell_symbols`.
- `symbol_graph(paths, head, generation, lens, limit, all)`: the placed internal
  symbols of a cached analysis and their directed symbol-level edges. Every
  member (methods, constructors and fields included) inherits its top-level
  symbol's cell in the selected lens; `line` is 1-based. Unplaced symbols,
  unresolved/external edge endpoints and self-loops are omitted. Duplicate
  edges between a directed symbol pair are combined into one target with a
  count; edge indices refer to the returned `symbols` array. Symbol ids are
  unique: when the frontend emitted two symbols with one id (e.g. Java
  overloads of the same arity), the one edges resolve to (the last) is kept
  and counted once. Symbols are
  sorted top-level first, then by id. `total_symbols` and `total_edges` count
  the full placed graph before response limits. `limit` defaults to 2000 and
  is clamped to 10000; returned edges are capped at 50000. The edge count
  remains available through `total_edges` when either cap truncates the result
  (it also counts edges whose ends fall outside the returned symbols). With
  `all = true` (default false) `limit` is ignored and nothing is truncated:
  every placed symbol and every aggregated directed pair is returned, so
  `symbols.length == total_symbols` and the targets sum to `total_edges`.
  Payload then grows with the project (one entry per symbol and per pair).
  Uses the same cached `paths`, `head`, `generation`, and `lens` validation as
  `cell_symbols`; an unknown lens or replaced analysis is an error.
- `lenses()`: the lenses a matrix can be requested in (`LensInfo { id, label }`),
  the default first. A lens is a way of quotienting the graph into cells; rows
  are layers in every lens. `layer-domain` (default) is the matrix `analyze`
  returns: columns are the domains inferred by the rules, cell ids
  `<layer>:<domain>`. `layer-package`: columns are the symbol's raw module
  path as the frontend wrote it (Java/Pharo package, TS file directory; no
  package: `(default)`), no inference, nested into `domain_tree` (single-child
  chains collapsed, as for module domains); cell ids are namespaced,
  `package/<layer>:<path>`, so they never collide with another lens' ids.
  With several projects the columns are `<project>/<path>`, one tree node per
  project, as for domains.
- `matrix(paths, head, generation, lens)`: the matrix of a cached analysis
  (same `paths`, `head` and `generation` as `cell_symbols`, same errors)
  through `lens`. It carries the analysis' `generation`, `project(s)`,
  `layers`, `warnings` and `stats`; `edges`, `http_edges` and `rpc_edges` are
  quotiented the same way. The default lens gives the matrix `analyze` (or the
  impact's snapshot) returned. Another lens is built once per analysis (from
  the cached graph and classification, no parsing) and cached with it; a
  `reclassify` builds it again.
- `impact_cells(path, head, lens, changed, impacted)`: the cells of an impact
  of `path` in `lens`, from its `changed_symbols` and `impacted_symbols`
  (`head` = `Impact.head`): a cell holding a changed symbol is changed, else
  impacted at the smallest distance of its symbols (the highlight aggregate
  step with the lens' cell mapping), sorted as `Impact` sorts its cells. The
  symbols are mapped with the analysis cached now for that working tree or
  commit (no generation check: an impact carries none). For the default lens
  it gives the impact's own `changed_cells` / `impacted_cells`.
  The browser-only samples and the viewer offer the default lens only
  (`Backend.capabilities.lenses`; `Backend.lenses`, `matrix` and `impactCells`
  are absent).
- `impact` reuses the cached analysis instead of re-analysing: a commit
  snapshot is immutable, so `impact(path, base, head)` analyses `head` once;
  for the working tree the cached analysis is reused while the working tree
  is unchanged (same HEAD, same `git status`, same mtimes of the changed files).
- `history(path, limit)`: up to `limit` (default 200) commits reachable from
  HEAD in topological order (`git log --topo-order`: children before parents,
  each merged line of history contiguous), newest first. `dirty` = the working tree has changes under the
  project root that `impact(path, null, null)` would show (tracked edits and
  non-ignored untracked files; `index.scip` ignored). Pass `commit.base` / `commit.id` as `impact(path, base, head)` to
  show one commit's diff (`base` is the first parent, or the empty tree for a
  root commit). Errors when the path is not a repository or has no commits.

- `diff(path, base, head)`: the textual diff shown by the Diff panel, with the
  same `base` / `head` meaning as `impact` (`git diff -M --relative`, so only
  files under the project root). With `base = null` (working tree vs HEAD),
  untracked non-ignored files are listed as added (regular files only, at most 1 MiB read
  of each; symlinks and directories show as binary). A `base` / `head` starting with `-` is rejected. Bounded: at most 1000 files,
  2000 lines per file, 20 000 lines in all and 1000 characters per line;
  `FileDiff.truncated` / `Diff.truncated` flag what was cut (`additions` /
  `deletions` stay exact). Fast (no analysis); `docs/samples/diff.json` is the
  browser-only dev mode's answer.

## Event

`analysis-progress`, payload `Progress`, emitted during `analyze`/`impact`.
While the SCIP indexer runs (Maven/Gradle can take minutes), `step` stays
`indexing` and events arrive about every second with `pct` in 5..34 (never
decreasing) and `detail` = latest build output line plus elapsed time
(e.g. `[INFO] Building foo 1.0 [3/12] · 42s`). `detail` is omitted otherwise.

## Types

```ts
// The language id. Dedicated rules: "java", "typescript", "pharo", "rust";
// any other id a Model holds ("python", ...) is classified by the generic tier.
type Language = "java" | "typescript" | "pharo" | "rust" | (string & {});
type LanguageTier = "dedicated" | "generic";
// `dedicated`: the language's built-in rules (or the project's own for it).
// `generic`: containers from the Model's archetypes, domain = module path,
// layer from path heuristics (`crates/lang/rules/generic.toml`), else `unknown`.
// `skipped`: symbol-bearing entities of the language without a source file.
interface LanguageReport { language: Language; tier: LanguageTier; skipped: number }
// Layer id, a snake_case string. Built-in layers, top to bottom: "ui",
// "state", "api_client", "entry", "business", "persistence", "model", "util";
// "unknown" (unclassified symbols) is implicit and always last.
type LayerId = string;
interface LayerDef {
  id: LayerId;
  label: string;  // text shown for the layer (built-in layers: the id)
  order: number;  // rows sorted by ascending order (built-in: 0..7, unknown 8)
}

interface Matrix {
  project: string;   // several roots: the first root's name
  language: Language; // several roots: the first root's language
  // Every language classified and its tier; omitted when empty. A mixed
  // Model (`structure-model`) is classified per entity language: each
  // top-level entity uses its own language's rules, in one matrix.
  languages?: LanguageReport[];
  // Present only with >= 2 analysis units: several roots (CLI `analyze a b`,
  // `pipeline::analyze_many`), or one root holding several languages (then
  // one entry per language, same `root`, `name` = `<dir> (<language>)`):
  // symbol ids are `<name>::<id>`, files `<name>/<file>`, domains `<name>/<domain>`.
  // `link_stats` of a merged analysis are the first root's.
  projects?: { name: string; root: string; language: Language }[];
  // Definitions of the layers present, sorted by order. Several roots: a
  // shared id takes the first root's label/order; layers only declared by
  // later roots follow the first root's (see crates/lang/rules/README.md).
  layers: LayerDef[];
  domains: string[];
  cells: Cell[];     // non-empty cells only, sorted by (layer, domain)
  edges: EdgeGroup[]; // cell-to-cell calls/uses, grouped by source cell
  // Only with >= 2 roots and when non-empty: same shape as `edges`, built from
  // HTTP edges (TS caller symbol -> Java handler method, IR
  // `EdgeKind::Remote { protocol: "http" }`) lifted to cells, so front
  // `api_client` cells reach back `entry` cells. Linked by `http_link` from the
  // `http` ports of the symbols (Java `Provides`, TS `Requires`).
  http_edges?: EdgeGroup[];
  // Only when non-empty, one or several roots: same shape as `edges`, built from
  // GWT RPC edges (client caller method -> server implementation method, IR
  // `EdgeKind::Remote { protocol: "gwt-rpc" }`) lifted to cells. Linked by
  // `rpc_link` from the `gwt-rpc` `Requires` ports of the symbols (calls on
  // `XAsync` receivers, `X extends RemoteService`).
  // The IR edge kind is generic; the wire keeps one field per known protocol.
  rpc_edges?: EdgeGroup[];
  stats: Stats;
  generation?: number; // set by the app: id of the cached analysis; pass to `cell_symbols`
  warnings?: string[]; // only when non-empty: indexing failed, stale index...
  // Only when domains are modules (package / directory) instead of name roots:
  // module trie, single-child chains without own classes collapsed. Every entry
  // of `domains` is exactly one leaf. See docs/samples/matrix-modules.json.
  domain_tree?: DomainNode[];
}
interface DomainNode {
  label: string;     // collapsed path, e.g. "org.moosetechnology.model.famix"
  domain?: string;   // leaves only: the matrix domain
  size: number;      // classes below this node
  children: DomainNode[]; // a module with own classes and sub-modules gets a leaf child for its own classes
}
interface Cell {
  // "<layer>:<domain>", e.g. "business:account", in the default lens; another
  // lens prefixes it ("package/<layer>:<path>" for `layer-package`). Read
  // `layer` and `domain` instead of parsing the id.
  id: string;
  layer: LayerId;
  domain: string; // the column: an inferred domain, or a module path (`layer-package`)
  size: number;   // number of top-level symbols; list them with `cell_symbols`
}
interface CellSymbol { id: string; name: string; file: string }
interface CellSymbols {
  total: number;   // symbols in the requested cells
  offset: number;
  symbols: CellSymbol[]; // at most `limit`, from `offset`
}
interface SymbolGraph {
  symbols: GraphSymbol[];
  edges: EdgeGroup[]; // indices refer to symbols, not matrix cells
  total_symbols: number;
  total_edges: number;
}
interface GraphSymbol {
  id: string;
  name: string;
  kind: SymbolKind;
  file: string;
  line: number; // 1-based
  cell: string; // lens-qualified id, e.g. "business:account"
}
type SymbolKind =
  | "class" | "interface" | "enum" | "method"
  | "constructor" | "field" | "function";
// Edges refer to cells by index into `Matrix.cells` (a cell id is ~40 bytes,
// repeated 130 000 times on vscode). `targets` = [[cell index, weight], ...],
// sorted; no self-loops. The UI expands them to {from, to, weight} with cell ids.
interface EdgeGroup { from: number; targets: [number, number][] }
interface Stats { files: number; symbols: number; edges: number; elapsed_ms: number }

interface Impact {
  base: string;
  head: string | null; // full SHA when a commit was analysed (as resolved from the request)
  changed_files: string[];
  changed_symbols: string[];
  changed_cells: string[];
  impacted_cells: ImpactedCell[];     // distance = hops from a changed cell
  impacted_symbols: ImpactedSymbol[];
  refactored_cells?: string[];        // changed only by detected refactorings (PR analysis)
  warnings?: string[];
  matrix?: Matrix;                    // only when `head` was analysed in its snapshot
  refactorings?: Refactorings;        // pull-request analysis (browser extension) only;
                                      // see app/ui/src/generated/Refactorings.ts
}
interface ImpactedCell { id: string; distance: number }
interface ImpactedSymbol { id: string; distance: number }
interface LensInfo { id: string; label: string } // "layer-domain" (default), "layer-package"
interface LensCells {         // an impact's cells in one lens (`impact_cells`)
  changed_cells: string[];
  impacted_cells: ImpactedCell[];
}

interface History { dirty: boolean; commits: Commit[] } // newest first
interface Commit {
  id: string; short: string;
  parents: string[];  // empty for a root commit, 2+ for a merge
  base: string;       // first parent, or the empty tree id for a root commit
  subject: string; author: string;
  date: string;       // ISO 8601
  refs: string[];     // branches/tags pointing at it
}

interface Diff {
  base: string;          // as requested ("HEAD" when base was null)
  head: string | null;
  files: FileDiff[];
  truncated: boolean;    // some files or lines were left out
}
interface FileDiff {
  path: string;          // new side (old path for a deleted file), relative to the project
  old_path?: string;     // renames only
  status: "added" | "deleted" | "modified" | "renamed";
  binary: boolean;       // no hunks then
  additions: number; deletions: number;
  hunks: Hunk[];
  truncated: boolean;    // some of this file's lines were left out
}
interface Hunk { header: string; lines: DiffLine[] } // header = "@@ -a,b +c,d @@ ..."
interface DiffLine {
  kind: "context" | "add" | "del";
  old?: number; new?: number; // 1-based line numbers; absent on the side the line is not on
  text: string;               // without the +/-/space marker
}

interface Progress { step: string; pct: number; detail?: string } // pct 0..100
```

Granularity: symbol ids in `CellSymbols` and in `Impact` are class-level (top-level symbol) ids.

Payload size (vscode, 2 501 cells, 133 514 cell edges): 33 MB pretty-printed /
24.7 MB compact before (symbol lists 13 MB, string-id edges 11.5 MB); counts and
index-based grouped edges bring it to about 1.7 MB.

`analyze` re-runs the indexer when a source file is newer than `index.scip`.
`impact` re-parses the working tree only when it changed since the cached
analysis (fresh symbol ranges), reusing the index and warning when it is stale.
