// Typed wrappers over the Tauri commands/events described in docs/api.md.
// Outside Tauri (plain `npm run dev`), falls back to the sample JSON files.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { expandMatrix } from "./expand";
import { DEFAULT_LENSES } from "./lens";

// Wire types are generated from crates/ir (ts-rs) into ./generated: do not
// redeclare them here, regenerate them (see CLAUDE.md, Commands).
import type { Cell } from "./generated/Cell";
import type { CellSymbol } from "./generated/CellSymbol";
import type { CellSymbols } from "./generated/CellSymbols";
import type { Commit } from "./generated/Commit";
import type { Diff } from "./generated/Diff";
import type { DiffLine } from "./generated/DiffLine";
import type { DomainNode } from "./generated/DomainNode";
import type { EdgeGroup } from "./generated/EdgeGroup";
import type { FileDiff } from "./generated/FileDiff";
import type { FileStatus } from "./generated/FileStatus";
import type { History } from "./generated/History";
import type { Hunk } from "./generated/Hunk";
import type { ImpactedCell } from "./generated/ImpactedCell";
import type { ImpactedSymbol } from "./generated/ImpactedSymbol";
import type { Language } from "./generated/Language";
import type { LayerDef } from "./generated/LayerDef";
import type { LayerId } from "./generated/LayerId";
import type { LensCells } from "./generated/LensCells";
import type { LensInfo } from "./generated/LensInfo";
import type { LineKind } from "./generated/LineKind";
import type { Progress } from "./generated/Progress";
import type { Stats } from "./generated/Stats";
import type { SymbolGraph } from "./generated/SymbolGraph";
import type { Impact as WireImpact } from "./generated/Impact";
import type { Matrix as WireMatrix } from "./generated/Matrix";
import type { Project as ProjectInfo } from "./generated/Project";
export type {
  Cell,
  CellSymbol,
  CellSymbols,
  Commit,
  Diff,
  DiffLine,
  DomainNode,
  EdgeGroup,
  FileDiff,
  FileStatus,
  History,
  Hunk,
  ImpactedCell,
  ImpactedSymbol,
  Language,
  LayerDef,
  LayerId,
  LensCells,
  LensInfo,
  LineKind,
  Progress,
  Stats,
  SymbolGraph,
  ProjectInfo,
};
/** Matrix as sent by the backend (docs/api.md): edges grouped by source cell, cells as indices. */
export type { WireMatrix };
/** Impact as sent by the backend: its snapshot matrix is a `WireMatrix`. */
export type { WireImpact };

/** One edge between two cells, by cell id (`expandMatrix` builds them from `EdgeGroup`s). */
export interface CellEdge {
  from: string;
  to: string;
  weight: number;
}
/** Matrix as the UI uses it: the wire matrix with its edge groups expanded to `CellEdge`s. */
export type Matrix = Omit<WireMatrix, "edges" | "http_edges" | "rpc_edges"> & {
  edges: CellEdge[];
  /** Front-to-back HTTP links (api client cell -> handler cell); empty unless several folders were analysed. */
  httpEdges: CellEdge[];
  /** GWT RPC links (client caller cell -> server implementation cell); empty when absent. */
  rpcEdges: CellEdge[];
};
/** Impact as the UI uses it: the snapshot matrix, when present, is expanded. */
export type Impact = Omit<WireImpact, "matrix"> & { matrix?: Matrix };

const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function fetchSample<T>(name: string): Promise<T> {
  const res = await fetch(`/samples/${name}.json`);
  if (!res.ok) throw new Error(`sample ${name}: HTTP ${res.status}`);
  return (await res.json()) as T;
}

async function default_pickFolder(): Promise<string | null> {
  if (!inTauri) return "/browser/sample-project";
  const sel = await open({ directory: true, multiple: false });
  return typeof sel === "string" ? sel : null;
}

/** Analyses one folder, or several together (`paths.length > 1`). */
async function default_analyze(
  paths: string[],
  onProgress: (p: Progress) => void,
): Promise<Matrix> {
  if (!inTauri) {
    onProgress({
      step: "indexing",
      pct: 8,
      detail: "[INFO] Building sample 1.0 [2/12] · 4s",
    });
    await sleep(250);
    for (const [step, pct] of [
      ["indexing", 10],
      ["parsing", 40],
      ["linking", 65],
      ["classifying", 85],
      ["building matrix", 100],
    ] as [string, number][]) {
      onProgress({ step, pct });
      await sleep(250);
    }
    const name = new URLSearchParams(location.search).get("sample");
    return expandMatrix(await fetchSample<WireMatrix>(name && /^[\w-]+$/.test(name) ? name : "matrix"));
  }
  const unlisten = await listen<Progress>("analysis-progress", (e) =>
    onProgress(e.payload),
  );
  try {
    return expandMatrix(await invoke<WireMatrix>("analyze", { paths }));
  } finally {
    unlisten();
  }
}

/** Re-applies the projects' rules to the cached analysis of `paths` (no re-parsing); the
 * matrix carries a new generation. Tauri only. */
async function tauri_reclassify(paths: string[]): Promise<Matrix> {
  return expandMatrix(await invoke<WireMatrix>("reclassify", { paths }));
}

/** Opaque stamp of the projects' rules files (changes when one is edited). Tauri only. */
async function tauri_rulesStamp(paths: string[]): Promise<string | null> {
  return invoke<string>("rules_stamp", { paths });
}

/** Impact of `base..head`; a commit snapshot may be analysed first, its
 * progress goes to `onProgress`. */
async function default_impact(
  path: string,
  base: string | null,
  head: string | null,
  onProgress: (p: Progress) => void = () => {},
  reindex = false,
): Promise<Impact> {
  let w: WireImpact;
  if (inTauri) {
    const unlisten = await listen<Progress>("analysis-progress", (e) =>
      onProgress(e.payload),
    );
    try {
      w = await invoke<WireImpact>(reindex ? "reindex_snapshot" : "impact", { path, base, head });
    } finally {
      unlisten();
    }
  } else {
    for (const [step, pct] of [
      ["checking out", 2],
      ["parsing", 40],
      ["computing impact", 80],
    ] as [string, number][]) {
      onProgress({ step, pct });
      await sleep(300);
    }
    w = await fetchSample<WireImpact>("impact");
  }
  const { matrix, ...rest } = w;
  return matrix ? { ...rest, matrix: expandMatrix(matrix) } : rest;
}

/** One page of the symbols of `cells` (sorted by name); `head` = commit whose
 * matrix is shown, null for the working tree; `lens` = the lens of the cell ids (default lens
 * when absent). */
async function default_cellSymbols(
  paths: string[],
  head: string | null,
  generation: number,
  cells: string[],
  offset: number,
  limit: number,
  lens?: string,
): Promise<CellSymbols> {
  if (!inTauri) {
    const all = await fetchSample<Record<string, CellSymbol[]>>("cell-symbols");
    const list = cells.flatMap((c) => all[c] ?? []);
    return { total: list.length, offset, symbols: list.slice(offset, offset + limit) };
  }
  return invoke<CellSymbols>("cell_symbols", { paths, head, generation, lens: lens ?? null, cells, offset, limit });
}

/** The lenses the desktop backend offers, the default first. */
async function tauri_lenses(): Promise<LensInfo[]> {
  return invoke<LensInfo[]>("lenses");
}

/** The matrix of the analysis shown (`paths`, `head`, `generation` as for `cellSymbols`) through `lens`. */
async function tauri_matrix(paths: string[], head: string | null, generation: number, lens: string): Promise<Matrix> {
  return expandMatrix(await invoke<WireMatrix>("matrix", { paths, head, generation, lens }));
}

/** The cells of an impact (of `path`, `head` = its `head`) in `lens`, from its symbols. */
async function tauri_impactCells(
  path: string,
  head: string | null,
  lens: string,
  changed: string[],
  impacted: ImpactedSymbol[],
): Promise<LensCells> {
  return invoke<LensCells>("impact_cells", { path, head, lens, changed, impacted });
}

async function default_history(path: string, limit?: number): Promise<History> {
  if (!inTauri) return fetchSample<History>("history");
  return invoke<History>("history", { path, limit: limit ?? null });
}

/** Textual diff of `base..head`, same meaning as `impact` (null base = HEAD vs working tree). */
async function default_diff(path: string, base: string | null, head: string | null): Promise<Diff> {
  if (!inTauri) return fetchSample<Diff>("diff");
  return invoke<Diff>("diff", { path, base, head });
}

/** What a backend supports; the UI derives its panels and controls from it. */
export interface Capabilities {
  /** `Backend.history`: the commit list (history panel). */
  history: boolean;
  /** `Backend.diff`: the textual diff of a range (diff panel). */
  diff: boolean;
  /** `Backend.pickFolder`: choosing a project folder (Home). */
  pickFolder: boolean;
  /** `Backend.reclassify` and `Backend.rulesStamp`: reloading and watching the rules. */
  reclassify: boolean;
  /** Sources of highlighted cells the backend computes ("git-diff": `Backend.impact` of a git range). */
  highlightSources: string[];
  /** Lenses a matrix can be shown in, the default first; more than one needs `Backend.matrix` and
   * `Backend.impactCells`. A backend with `Backend.lenses` reports the full list there (asked once
   * a project is loaded); this one is what is known before. */
  lenses: readonly LensInfo[];
  /** A bounded graph of real symbols and their dependencies. */
  symbolGraph?: boolean;
  /** Explicit full SCIP indexing of a commit snapshot. Native backends only. */
  reindexSnapshot?: boolean;
}

/** Where the data comes from: Tauri or samples (default), or a host page (viewer). A method
 * the backend does not support is absent, and its `capabilities` flag is false. */
export interface Backend {
  capabilities: Capabilities;
  pickFolder?(): Promise<string | null>;
  analyze(paths: string[], onProgress: (p: Progress) => void): Promise<Matrix>;
  /** Re-applies the rules to the analysis of `paths` without re-parsing (`capabilities.reclassify`). */
  reclassify?(paths: string[]): Promise<Matrix>;
  /** Stamp of the rules files of `paths`, polled to reload on change; null: nothing to watch
   * (`capabilities.reclassify`). */
  rulesStamp?(paths: string[]): Promise<string | null>;
  impact(
    path: string,
    base: string | null,
    head: string | null,
    onProgress?: (p: Progress) => void,
  ): Promise<Impact>;
  reindexSnapshot?(
    path: string, base: string | null, head: string, onProgress?: (p: Progress) => void,
  ): Promise<Impact>;
  cellSymbols(
    paths: string[],
    head: string | null,
    generation: number,
    cells: string[],
    offset: number,
    limit: number,
    lens?: string,
  ): Promise<CellSymbols>;
  symbolGraph?(paths: string[], head: string | null, generation: number, lens: string, limit: number | null): Promise<SymbolGraph>;
  /** The lenses offered, the default first (absent: `capabilities.lenses`). */
  lenses?(): Promise<LensInfo[]>;
  /** The matrix of a loaded analysis through a non-default lens. */
  matrix?(paths: string[], head: string | null, generation: number, lens: string): Promise<Matrix>;
  /** The cells of an impact in a non-default lens, from its changed and impacted symbols. */
  impactCells?(
    path: string,
    head: string | null,
    lens: string,
    changed: string[],
    impacted: ImpactedSymbol[],
  ): Promise<LensCells>;
  history?(path: string, limit?: number): Promise<History>;
  diff?(path: string, base: string | null, head: string | null): Promise<Diff>;
}

/** The desktop app: everything. */
const tauriBackend: Backend = {
  capabilities: {
    history: true,
    diff: true,
    pickFolder: true,
    reclassify: true,
    highlightSources: ["git-diff"],
    lenses: DEFAULT_LENSES,
    symbolGraph: true,
    reindexSnapshot: true,
  },
  pickFolder: default_pickFolder,
  analyze: default_analyze,
  reclassify: tauri_reclassify,
  rulesStamp: tauri_rulesStamp,
  impact: default_impact,
  reindexSnapshot: (path, base, head, progress) => default_impact(path, base, head, progress, true),
  cellSymbols: default_cellSymbols,
  symbolGraph: (paths, head, generation, lens, limit) =>
    invoke<SymbolGraph>("symbol_graph", { paths, head, generation, lens, limit, all: limit === null }),
  lenses: tauri_lenses,
  matrix: tauri_matrix,
  impactCells: tauri_impactCells,
  history: default_history,
  diff: default_diff,
};

/** A plain browser: the sample files, no rules to reload. */
const samplesBackend: Backend = {
  capabilities: {
    history: true,
    diff: true,
    pickFolder: true,
    reclassify: false,
    highlightSources: ["git-diff"],
    lenses: DEFAULT_LENSES,
    symbolGraph: true,
  },
  pickFolder: default_pickFolder,
  analyze: default_analyze,
  impact: default_impact,
  cellSymbols: default_cellSymbols,
  symbolGraph: async () => fetchSample<SymbolGraph>("symbol-graph"),
  history: default_history,
  diff: default_diff,
};

export const defaultBackend: Backend = inTauri ? tauriBackend : samplesBackend;

let current: Backend = defaultBackend;

/** Replaces the backend the functions below delegate to (the viewer page does it once at startup). */
export function setBackend(b: Backend): void {
  current = b;
}

/** What the current backend supports. */
export function capabilities(): Capabilities {
  return current.capabilities;
}

/** The current backend's `name` method; check `capabilities()` first, calling an absent one is a bug. */
function supported<K extends keyof Backend>(name: K): NonNullable<Backend[K]> {
  const f = current[name];
  if (!f) throw new Error(`the backend does not support ${String(name)}`);
  return f as NonNullable<Backend[K]>;
}

type Fn<K extends keyof Backend> = NonNullable<Backend[K]>;

export const pickFolder: Fn<"pickFolder"> = async () => supported("pickFolder")();
export const analyze: Backend["analyze"] = (...a) => current.analyze(...a);
export const reclassify: Fn<"reclassify"> = async (...a) => supported("reclassify")(...a);
export const rulesStamp: Fn<"rulesStamp"> = async (...a) => supported("rulesStamp")(...a);
export const impact: Backend["impact"] = (...a) => current.impact(...a);
export const reindexSnapshot: Fn<"reindexSnapshot"> = async (...a) => supported("reindexSnapshot")(...a);
export const cellSymbols: Backend["cellSymbols"] = (...a) => current.cellSymbols(...a);
export const symbolGraph: Fn<"symbolGraph"> = async (...a) => supported("symbolGraph")(...a);
/** The lenses offered by the current backend (its `lenses` method, else `capabilities.lenses`). */
export async function lenses(): Promise<readonly LensInfo[]> {
  return current.lenses ? current.lenses() : current.capabilities.lenses;
}
export const matrix: Fn<"matrix"> = async (...a) => supported("matrix")(...a);
export const impactCells: Fn<"impactCells"> = async (...a) => supported("impactCells")(...a);
export const history: Fn<"history"> = async (...a) => supported("history")(...a);
export const diff: Fn<"diff"> = async (...a) => supported("diff")(...a);
