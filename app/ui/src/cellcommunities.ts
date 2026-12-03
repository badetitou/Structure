// Communities of matrix cells: groups that depend on each other more than on the rest,
// whatever their layer. A community spanning several layers is the mismatch between the
// declared layering and the actual coupling.
import type { CellEdge } from "./api";
import { layerName } from "./aligned";
import { detectCommunities } from "./graphcommunities";

interface Placed {
  id: string;
  layer: string;
}

export interface CellCommunities {
  /** Cell id -> community index (0 = largest). Cells of singleton communities are absent. */
  of: Map<string, number>;
  /** Number of communities with at least two cells. */
  count: number;
  /** How many of them contain cells of more than one layer. */
  crossLayer: number;
}

export function cellCommunities(cells: readonly Placed[], edges: readonly CellEdge[]): CellCommunities {
  const index = new Map(cells.map((c, i) => [c.id, i]));
  const targets = new Map<number, [number, number][]>();
  for (const e of edges) {
    const from = index.get(e.from);
    const to = index.get(e.to);
    if (from === undefined || to === undefined) continue;
    const list = targets.get(from) ?? [];
    list.push([to, e.weight]);
    targets.set(from, list);
  }
  const { membership, count } = detectCommunities({
    count: cells.length,
    edges: [...targets].map(([from, t]) => ({ from, targets: t })),
  });
  const members: number[][] = Array.from({ length: count }, () => []);
  membership.forEach((c, i) => members[c]?.push(i));
  const kept = members.filter((m) => m.length > 1).sort((a, b) => b.length - a.length || (a[0] ?? 0) - (b[0] ?? 0));
  const of = new Map<string, number>();
  let crossLayer = 0;
  kept.forEach((m, k) => {
    const layers = new Set<string>();
    for (const i of m) {
      const c = cells[i];
      if (!c) continue;
      of.set(c.id, k);
      layers.add(layerName(c.layer));
    }
    if (layers.size > 1) crossLayer++;
  });
  return { of, count: kept.length, crossLayer };
}

/** Colour of community `k`: hues spread by the golden angle, one lightness for both themes. */
export function communityColour(k: number): string {
  return `oklch(0.68 0.15 ${(k * 137.508) % 360})`;
}
