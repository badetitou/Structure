import type { CellEdge, Matrix, SymbolGraph } from "./api";
import type { GraphLevel } from "./graphlayout";

/** Vertical distance between two layer bands in graph coordinates. */
export const BAND_HEIGHT = 360;
export const BAND_MIN = 160;
export const BAND_MAX = 1200;

/** A usable row height: finite, within the slider's range, in steps of one pixel. */
export function clampBand(height: number): number {
  return Number.isFinite(height) ? Math.round(Math.min(BAND_MAX, Math.max(BAND_MIN, height))) : BAND_HEIGHT;
}

export interface LayerBand { id: string; label: string; rank: number; count: number }
export interface LayerRanks {
  /** Occupied layers in matrix order, top to bottom. */
  layers: LayerBand[];
  /** Leaf id (symbol, or matrix cell without a symbol graph) to its layer rank. */
  leaves: Map<string, number>;
}

/** Architectural layers ordered by the matrix, with each leaf's rank among the occupied ones. */
export function layerRanks(matrix: Matrix, graph?: SymbolGraph | null): LayerRanks {
  const layerOfCell = new Map(matrix.cells.map((c) => [c.id, c.layer]));
  const leafCell = graph
    ? new Map(graph.symbols.map((s) => [s.id, s.cell]))
    : new Map(matrix.cells.map((c) => [c.id, c.id]));
  const counts = new Map<string, number>();
  for (const cell of leafCell.values()) {
    const layer = layerOfCell.get(cell);
    if (layer !== undefined) counts.set(layer, (counts.get(layer) ?? 0) + 1);
  }
  const ordered = [...matrix.layers].sort((a, b) => a.order - b.order).filter((l) => counts.has(l.id));
  const rank = new Map(ordered.map((l, i) => [l.id, i]));
  const leaves = new Map<string, number>();
  for (const [leaf, cell] of leafCell) {
    const layer = layerOfCell.get(cell);
    const r = layer === undefined ? undefined : rank.get(layer);
    if (r !== undefined) leaves.set(leaf, r);
  }
  return {
    layers: ordered.map((l, i) => ({ id: l.id, label: l.label, rank: i, count: counts.get(l.id) ?? 0 })),
    leaves,
  };
}

/** Reflexion-style reading of an edge against the layer order (top layer depends on lower ones):
 * `down` to the next layer is expected, `skip` jumps over layers, `back` points upward (violation). */
export type EdgeRole = "down" | "same" | "skip" | "back";

export function edgeRole(from: number | null | undefined, to: number | null | undefined): EdgeRole | null {
  if (from == null || to == null) return null;
  if (to < from) return "back";
  if (to === from) return "same";
  return to - from > 1 ? "skip" : "down";
}

/** A frontier node's layer, or `null` when it aggregates leaves of several layers. */
export function nodeLayers(level: GraphLevel, leaves: ReadonlyMap<string, number>): Map<string, number | null> {
  const out = new Map<string, number | null>();
  for (const [leaf, node] of level.cellMap) {
    const rank = leaves.get(leaf);
    if (rank === undefined) continue;
    const current = out.get(node);
    if (current === undefined) out.set(node, rank);
    else if (current !== rank) out.set(node, null);
  }
  return out;
}

export interface LayerConformance {
  /** Ranks `i` with no direct dependency to layer `i + 1`: expected by a strict layering, missing in the code. */
  absent: number[];
  back: number;
  skip: number;
  /** Back-calls per source layer rank. */
  backBy: number[];
}

export function layerConformance(
  edges: readonly Pick<CellEdge, "from" | "to">[], leaves: ReadonlyMap<string, number>, layerCount: number,
): LayerConformance {
  const down = new Array<number>(Math.max(0, layerCount - 1)).fill(0);
  const backBy = new Array<number>(layerCount).fill(0);
  let back = 0, skip = 0;
  for (const edge of edges) {
    const from = leaves.get(edge.from);
    const role = edgeRole(from, leaves.get(edge.to));
    if (from === undefined) continue;
    if (role === "down") down[from]++;
    else if (role === "back") { back++; backBy[from]++; }
    else if (role === "skip") skip++;
  }
  return { absent: down.flatMap((n, i) => (n === 0 ? [i] : [])), back, skip, backBy };
}

export type EdgeMode = "focus" | "all";

/** Overview first, details on demand: in `focus` mode only violations and edges around the
 * hovered, reached or selected nodes are drawn, so the layering is not buried under a hairball. */
export function edgeLook(
  role: EdgeRole | null, kind: "fwd" | "bwd" | "imp" | "def", mode: EdgeMode, touchesSelection: boolean,
): { show: boolean; dashed: boolean; violation: boolean } {
  const violation = role === "back";
  return {
    show: mode === "all" || violation || kind !== "def" || touchesSelection,
    dashed: violation || role === "skip",
    violation,
  };
}
