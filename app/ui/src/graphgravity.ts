import type { Matrix, SymbolGraph } from "./api";
import { BAND_HEIGHT } from "./graphlayers";
import type { GraphLevel, GraphPoint } from "./graphlayout";

export type GravityMode = "free" | "communities" | "applications" | "nested" | "layers" | "layers-communities";
export interface GravityGroup { application: string; community: string | null }
export interface GravityTarget extends GraphPoint { application?: string; group?: string; layered?: boolean }

export const GRAVITY_MODES: readonly { id: GravityMode; label: string }[] = [
  { id: "free", label: "Free force" },
  { id: "communities", label: "Community islands" },
  { id: "applications", label: "Application islands" },
  { id: "nested", label: "Applications + communities" },
  { id: "layers", label: "Layers (rows)" },
  { id: "layers-communities", label: "Layers × communities" },
];

const COLUMN_GAP = 520;

/** Layer rank sets the row (strongly); communities, when asked for, set the column. */
function layeredGravity(
  withCommunities: boolean, groups: ReadonlyMap<string, GravityGroup>, level: GraphLevel,
  layers: ReadonlyMap<string, number>, bandHeight: number,
): Map<string, GravityTarget> {
  const column = (g: GravityGroup) => !withCommunities || !g.community ? ""
    : g.community.startsWith("singletons/") ? "singletons" : g.community;
  const sizes = new Map<string, number>();
  for (const [id, g] of groups) {
    if (level.cellMap.has(id)) sizes.set(column(g), (sizes.get(column(g)) ?? 0) + 1);
  }
  const order = [...sizes].sort((a, b) => Number(a[0] === "singletons") - Number(b[0] === "singletons")
    || b[1] - a[1] || a[0].localeCompare(b[0])).map(([key]) => key);
  const xs = new Map(order.map((key, i) => [key, (i - (order.length - 1) / 2) * COLUMN_GAP]));
  const sums = new Map<string, GravityTarget & { count: number }>();
  for (const [id, g] of groups) {
    const node = level.cellMap.get(id);
    if (node === undefined) continue;
    const key = column(g);
    const x = xs.get(key) ?? 0, y = (layers.get(id) ?? 0) * bandHeight;
    const sum = sums.get(node);
    if (sum) {
      sum.x += x;
      sum.y += y;
      sum.count++;
      if (sum.group !== (withCommunities ? key : undefined)) sum.group = undefined;
    } else sums.set(node, { x, y, count: 1, layered: true, group: withCommunities ? key : undefined });
  }
  return new Map([...sums].map(([id, sum]) => [id, {
    x: sum.x / sum.count, y: sum.y / sum.count, group: sum.group, layered: true,
  }]));
}

/** Multi-project analyses prefix file paths and domains with the declared project name. */
export function graphApplication(matrix: Matrix, path: string): string {
  if (!matrix.projects || matrix.projects.length <= 1) return matrix.project;
  return matrix.projects.find((p) => path.startsWith(`${p.name}/`))?.name ?? "Unassigned application";
}

export function symbolGravityGroups(matrix: Matrix, graph: SymbolGraph, communities?: Uint32Array) {
  const counts = new Map<number, number>();
  if (communities) for (const id of communities) counts.set(id, (counts.get(id) ?? 0) + 1);
  return new Map(graph.symbols.map((s, i) => [s.id, {
    application: graphApplication(matrix, s.file),
    community: !communities ? null : counts.get(communities[i]) === 1
      ? `singletons/${s.cell}` : `community/${communities[i]}`,
  }]));
}

const radius = (count: number) => Math.max(300, Math.sqrt(count) * 160);

function centres(radii: ReadonlyMap<string, number>, gap = 600): Map<string, GraphPoint> {
  const ids = [...radii.keys()].sort();
  const columns = Math.max(1, Math.ceil(Math.sqrt(ids.length)));
  const rows = Math.ceil(ids.length / columns);
  let spacing = gap;
  for (const r of radii.values()) spacing = Math.max(spacing, 2 * r + gap);
  return new Map(ids.map((id, i) => [id, {
    x: (i % columns - (columns - 1) / 2) * spacing,
    y: (Math.floor(i / columns) - (rows - 1) / 2) * spacing,
  }]));
}

/** One target per bounded simulation representative, never another force per source symbol. */
export function graphGravity(
  mode: GravityMode, groups: ReadonlyMap<string, GravityGroup>, level: GraphLevel,
  layers: ReadonlyMap<string, number> = new Map(), bandHeight = BAND_HEIGHT,
): Map<string, GravityTarget> {
  if (mode === "free") return new Map();
  if (mode === "layers" || mode === "layers-communities") {
    return layeredGravity(mode === "layers-communities", groups, level, layers, bandHeight);
  }
  const counts = new Map<string, number>();
  const applications = new Map<string, string>();
  const keyOf = (g: GravityGroup) => mode === "applications" ? g.application :
    mode === "nested" ? JSON.stringify([g.application, g.community]) : g.community ?? g.application;
  for (const [id, g] of groups) {
    if (!level.cellMap.has(id)) continue;
    const key = keyOf(g);
    counts.set(key, (counts.get(key) ?? 0) + 1);
    applications.set(key, g.application);
  }
  let targets: Map<string, GraphPoint>;
  if (mode === "nested") {
    const inner = new Map<string, Map<string, number>>();
    for (const [key, count] of counts) {
      const app = applications.get(key)!;
      let parts = inner.get(app);
      if (!parts) inner.set(app, (parts = new Map()));
      parts.set(key, radius(count));
    }
    const appRadii = new Map<string, number>();
    const local = new Map<string, Map<string, GraphPoint>>();
    for (const [app, radii] of inner) {
      const positions = centres(radii);
      local.set(app, positions);
      let extent = 0;
      for (const [key, p] of positions) extent = Math.max(extent, Math.abs(p.x) + radii.get(key)!, Math.abs(p.y) + radii.get(key)!);
      appRadii.set(app, extent);
    }
    targets = new Map();
    for (const [app, outer] of centres(appRadii, 1800)) {
      for (const [key, p] of local.get(app)!) targets.set(key, { x: outer.x + p.x, y: outer.y + p.y });
    }
  } else {
    targets = centres(new Map([...counts].map(([key, count]) => [key, radius(count)])));
  }
  const sums = new Map<string, GravityTarget & { count: number }>();
  for (const [id, g] of groups) {
    const node = level.cellMap.get(id);
    if (node === undefined) continue;
    const key = keyOf(g), target = targets.get(key)!;
    const application = mode === "communities" ? undefined : g.application;
    const sum = sums.get(node);
    if (sum) {
      sum.x += target.x;
      sum.y += target.y;
      sum.count++;
      if (sum.application !== application) sum.application = undefined;
      if (sum.group !== key) sum.group = undefined;
    } else sums.set(node, { ...target, count: 1, application, group: key });
  }
  return new Map([...sums].map(([id, sum]) => [id, {
    x: sum.x / sum.count, y: sum.y / sum.count, application: sum.application, group: sum.group,
  }]));
}
