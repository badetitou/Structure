import type { GravityGroup } from "./graphgravity";
import type { GraphLevel, GraphPoint } from "./graphlayout";

export interface CommunityHull { key: string; label: string; points: GraphPoint[]; nodes: number }

const cross = (o: GraphPoint, a: GraphPoint, b: GraphPoint) => (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);

/** Andrew's monotone chain; the result is counter-clockwise without repeated endpoints. */
export function convexHull(input: readonly GraphPoint[]): GraphPoint[] {
  const points = [...input].sort((a, b) => a.x - b.x || a.y - b.y);
  if (points.length < 3) return points;
  const build = (list: GraphPoint[]) => {
    const half: GraphPoint[] = [];
    for (const p of list) {
      while (half.length >= 2 && cross(half[half.length - 2], half[half.length - 1], p) <= 0) half.pop();
      half.push(p);
    }
    half.pop();
    return half;
  };
  return [...build(points), ...build([...points].reverse())];
}

/** One padded hull per multi-node community of the visible frontier. Singleton communities and
 * frontier nodes that aggregate several communities have no region of their own. */
export function communityHulls(
  groups: ReadonlyMap<string, GravityGroup>, level: GraphLevel, pad = 36,
): CommunityHull[] {
  const owner = new Map<string, string | null>();
  for (const [leaf, group] of groups) {
    const node = level.cellMap.get(leaf);
    if (node === undefined) continue;
    const key = group.community && !group.community.startsWith("singletons/") ? group.community : null;
    const previous = owner.get(node);
    owner.set(node, previous === undefined || previous === key ? key : null);
  }
  const corners = new Map<string, GraphPoint[]>();
  const counts = new Map<string, number>();
  for (const [id, key] of owner) {
    const node = level.nodes.get(id);
    if (!key || !node) continue;
    counts.set(key, (counts.get(key) ?? 0) + 1);
    const list = corners.get(key) ?? [];
    for (const x of [node.x - pad, node.x + node.w + pad]) {
      for (const y of [node.y - pad, node.y + node.h + pad]) list.push({ x, y });
    }
    corners.set(key, list);
  }
  return [...corners]
    .filter(([key]) => (counts.get(key) ?? 0) >= 2)
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([key, list]) => ({
      key, points: convexHull(list), nodes: counts.get(key) ?? 0,
      label: key.startsWith("community/") ? `Community ${Number(key.slice("community/".length)) + 1}` : key,
    }));
}
