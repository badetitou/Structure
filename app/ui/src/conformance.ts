// Reflexion-style reading of the matrix (Murphy, Notkin & Sullivan 1995), with the
// layer order as the expected model: a dependency may go to the same or a lower layer.
//   convergence: next lower layer, or same layer  (quiet)
//   skip:        two or more layers down          (dashed: allowed, but worth a look)
//   divergence:  towards a higher layer, a back-call (accented)
//   absence:     a cell above the bottom layer that reaches no lower layer (dotted outline)
import type { CellEdge, LayerDef } from "./api";
import { layerName } from "./aligned";

export type EdgeConformance = "next" | "same" | "skip" | "back";

interface Placed {
  id: string;
  layer: string;
}

/** Rank of each declared layer (0 = top); `unknown` and undeclared layers have none. */
export function layerRanks(layers: readonly LayerDef[]): Map<string, number> {
  const known = layers.filter((l) => l.id !== "unknown").sort((a, b) => a.order - b.order);
  return new Map(known.map((l, i) => [l.id, i]));
}

/** Where edge `from` -> `to` stands against the layer order; null when a layer is unranked. */
export function edgeConformance(
  from: string,
  to: string,
  cells: ReadonlyMap<string, Placed>,
  ranks: ReadonlyMap<string, number>,
): EdgeConformance | null {
  const f = cells.get(from);
  const t = cells.get(to);
  if (!f || !t) return null;
  const rf = ranks.get(layerName(f.layer));
  const rt = ranks.get(layerName(t.layer));
  if (rf === undefined || rt === undefined) return null;
  if (rt < rf) return "back";
  if (rt === rf) return "same";
  return rt === rf + 1 ? "next" : "skip";
}

/** Cells above the bottom layer with no outgoing edge to a lower layer. */
export function absentCells(
  cells: readonly Placed[],
  edges: readonly CellEdge[],
  ranks: ReadonlyMap<string, number>,
): Set<string> {
  const byId = new Map(cells.map((c) => [c.id, c]));
  const bottom = Math.max(-1, ...ranks.values());
  const reaching = new Set<string>();
  for (const e of edges) {
    const k = edgeConformance(e.from, e.to, byId, ranks);
    if (k === "next" || k === "skip") reaching.add(e.from);
  }
  const out = new Set<string>();
  for (const c of cells) {
    const r = ranks.get(layerName(c.layer));
    if (r !== undefined && r < bottom && !reaching.has(c.id)) out.add(c.id);
  }
  return out;
}
