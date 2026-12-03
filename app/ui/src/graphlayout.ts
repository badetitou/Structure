import type { CellEdge, Matrix } from "./api";
import type { ViewCell } from "./domaintree";
import type { ViewBox } from "./viewport";

export const GRAPH_NODE_LIMIT = 10_000;
export const GRAPH_EDGE_LIMIT = 20_000;

export interface GraphNode {
  id: string;
  label: string;
  group: string;
  x: number;
  y: number;
  w: number;
  h: number;
  size: number;
  count: number;
  depth: number;
  parent?: GraphNode;
  children: GraphNode[];
  cell?: ViewCell;
  classGroup?: boolean;
}

export interface GraphLayout {
  roots: GraphNode[];
  leaves: Map<string, GraphNode>;
  width: number;
  height: number;
  maxDepth: number;
  levelCounts: number[];
}

/** A stable spatial hierarchy: classes contain their members; other cells share clusters.
 * No force simulation or pairwise node comparisons, even for large inputs. */
export function graphLayout(
  matrix: Matrix, classMembers: ReadonlyMap<string, readonly string[]> = new Map(),
): GraphLayout {
  const labels = new Map(matrix.layers.map((l) => [l.id, l.label]));
  const cellsById = new Map<string, ViewCell>();
  for (const cell of matrix.cells) cellsById.set(cell.id, { ...cell, label: cell.domain, members: [cell.id] });
  const memberIds = new Set([...classMembers.values()].flat());
  const layers = new Map<string, { cell: ViewCell; members: ViewCell[] }[]>();
  for (const layer of matrix.layers) layers.set(layer.id, []);
  for (const cell of cellsById.values()) {
    if (memberIds.has(cell.id)) continue;
    let list = layers.get(cell.layer);
    if (!list) layers.set(cell.layer, (list = []));
    const members = classMembers.get(cell.id)?.flatMap((id) => {
      const member = cellsById.get(id);
      return member ? [member] : [];
    }) ?? [];
    list.push({ cell, members });
  }
  const roots: GraphNode[] = [];
  const leaves = new Map<string, GraphNode>();
  let maxDepth = 0;
  const counts: number[] = [];
  const ended: number[] = [];
  const groups = [...layers].filter(([, items]) => items.length > 0).map(([layer, items]) => {
    items.sort((a, b) => a.cell.domain.localeCompare(b.cell.domain) || a.cell.id.localeCompare(b.cell.id));
    const side = Math.ceil(Math.sqrt(items.length));
    return { layer, items, w: side * 180, h: Math.ceil(items.length / side) * 90 };
  });
  const columns = Math.max(1, Math.ceil(Math.sqrt(groups.length)));
  const widths: number[] = [];
  const heights: number[] = [];
  groups.forEach((g, i) => {
    widths[i % columns] = Math.max(widths[i % columns] ?? 0, g.w);
    const row = Math.floor(i / columns);
    heights[row] = Math.max(heights[row] ?? 0, g.h);
  });
  const offsets = (sizes: number[]) => {
    const out = [32];
    for (const size of sizes) out.push(out[out.length - 1] + size + 160);
    return out;
  };
  const xs = offsets(widths);
  const ys = offsets(heights);
  groups.forEach(({ layer, items, w, h }, i) => {
    const x = xs[i % columns];
    const y = ys[Math.floor(i / columns)];
    const label = labels.get(layer) ?? layer;
    const buildCell = (cell: ViewCell, box: ViewBox, depth: number, parent?: GraphNode): GraphNode => {
      const node: GraphNode = {
        id: `cell/${cell.id}`, label: `${label}: ${cell.label}`, group: layer,
        ...box, size: cell.size, count: 1, depth, parent, children: [], cell,
      };
      leaves.set(cell.id, node);
      return node;
    };
    const build = (start: number, end: number, box: ViewBox, depth: number, parent?: GraphNode): GraphNode => {
      const first = items[start];
      const last = items[end - 1];
      const item = end - start === 1 ? first : undefined;
      if (item?.members.length) {
        const node: GraphNode = {
          id: `class/${JSON.stringify(item.cell.id)}`, label: item.cell.label, group: layer,
          ...box, size: item.cell.size + item.members.reduce((sum, member) => sum + member.size, 0),
          count: item.members.length + 1, depth, parent, children: [], classGroup: true,
        };
        const members = [item.cell, ...item.members].sort((a, b) =>
          Number(a.id !== item.cell.id) - Number(b.id !== item.cell.id) ||
          a.domain.localeCompare(b.domain) || a.id.localeCompare(b.id));
        const columns = Math.ceil(Math.sqrt(members.length));
        const rows = Math.ceil(members.length / columns);
        node.children = members.map((member, index) => {
          const column = index % columns;
          const row = Math.floor(index / columns);
          const memberBox = {
            x: box.x + box.w * column / columns,
            y: box.y + box.h * row / rows,
            w: box.w * (column + 1) / columns - box.w * column / columns,
            h: box.h * (row + 1) / rows - box.h * row / rows,
          };
          return buildCell(member, memberBox, depth + 1, node);
        });
        return node;
      }
      if (item) return buildCell(item.cell, box, depth, parent);
      const node: GraphNode = {
        id: `cluster/${layer}/${start}/${end}`,
        label: depth === 0 ? label : `${first.cell.domain} ... ${last.cell.domain}`,
        group: layer,
        ...box,
        size: 0,
        count: items.slice(start, end).reduce((sum, entry) => sum + entry.members.length + 1, 0),
        depth,
        parent,
        children: [],
      };
      const mid = start + Math.ceil((end - start) / 2);
      const ratio = (mid - start) / (end - start);
      const horizontal = box.w >= box.h;
      const a = horizontal ? { ...box, w: box.w * ratio } : { ...box, h: box.h * ratio };
      const b = horizontal
        ? { ...box, x: box.x + a.w, w: box.w - a.w }
        : { ...box, y: box.y + a.h, h: box.h - a.h };
      node.children = [build(start, mid, a, depth + 1, node), build(mid, end, b, depth + 1, node)];
      node.size = node.children[0].size + node.children[1].size;
      return node;
    };
    roots.push(build(0, items.length, { x, y, w, h }, 0));
  });
  // Even an edgeless graph with one singleton community per cell needs a bounded frontier.
  if (roots.length > 128) {
    const original = roots.splice(0);
    const merge = (start: number, end: number): GraphNode => {
      if (end - start === 1) return original[start];
      const mid = start + Math.ceil((end - start) / 2);
      const children = [merge(start, mid), merge(mid, end)];
      const x = Math.min(children[0].x, children[1].x);
      const y = Math.min(children[0].y, children[1].y);
      return {
        id: `community-group/${start}/${end}`, label: "Community groups", group: "",
        x, y, w: Math.max(...children.map((n) => n.x + n.w)) - x,
        h: Math.max(...children.map((n) => n.y + n.h)) - y,
        size: children[0].size + children[1].size, count: children[0].count + children[1].count,
        depth: 0, children,
      };
    };
    roots.push(merge(0, original.length));
  }
  const index = (node: GraphNode, depth: number, parent?: GraphNode) => {
    node.depth = depth;
    node.parent = parent;
    maxDepth = Math.max(maxDepth, depth);
    counts[depth] = (counts[depth] ?? 0) + 1;
    if (node.cell) ended[depth] = (ended[depth] ?? 0) + 1;
    for (const child of node.children) index(child, depth + 1, node);
  };
  for (const root of roots) index(root, 0);
  let previousLeaves = 0;
  const levelCounts = counts.map((count, depth) => {
    const total = count + previousLeaves;
    previousLeaves += ended[depth] ?? 0;
    return total;
  });
  return {
    roots, leaves,
    width: Math.max(1, xs[xs.length - 1] - 128),
    height: Math.max(1, ys[ys.length - 1] - 128),
    maxDepth, levelCounts,
  };
}

/** Deepest complete frontier within the simulation budget. */
export function graphBudgetDepth(layout: GraphLayout, budget: number): number {
  let depth = 0;
  while (depth < layout.maxDepth && layout.levelCounts[depth + 1] <= budget) depth++;
  return depth;
}

export interface GraphLevel {
  nodes: Map<string, GraphNode>;
  cellMap: Map<string, string>;
  outgoing: Map<string, CellEdge[]>;
  expanded: ReadonlySet<string>;
}

/** A colour pin follows its entity through group expansion, independently of pointer hover. */
export function graphReachAnchor(level: GraphLevel, hover: string | null, pinnedCell: string | null): string | null {
  if (pinnedCell !== null) return level.cellMap.get(pinnedCell) ?? null;
  return hover !== null && level.nodes.has(hover) ? hover : null;
}

/** Expand the spatial hierarchy only as far as the simulation budget can support initially. */
export function graphInitialExpanded(layout: GraphLayout, depth: number): Set<string> {
  const expanded = new Set<string>();
  const visit = (node: GraphNode) => {
    if (node.depth >= depth || node.children.length === 0 || node.classGroup) return;
    expanded.add(node.id);
    for (const child of node.children) visit(child);
  };
  for (const root of layout.roots) visit(root);
  return expanded;
}

/** Show every class, but leave each class's members collapsed initially. */
export function graphDefaultExpanded(layout: GraphLayout): Set<string> {
  const expanded = new Set<string>();
  const visit = (node: GraphNode) => {
    if (node.children.length === 0 || node.classGroup) return;
    expanded.add(node.id);
    for (const child of node.children) visit(child);
  };
  for (const root of layout.roots) visit(root);
  return expanded;
}

/** Recompute the visible frontier only when groups or enabled edge kinds change, not on pan. */
export function graphLevel(
  layout: GraphLayout, expanded: ReadonlySet<string>, edges: readonly CellEdge[],
): GraphLevel {
  const nodes = new Map<string, GraphNode>();
  const cellMap = new Map<string, string>();
  const mapLeaves = (node: GraphNode, target: GraphNode) => {
    if (node.cell) cellMap.set(node.cell.id, target.id);
    else for (const child of node.children) mapLeaves(child, target);
  };
  const visit = (node: GraphNode) => {
    if (expanded.has(node.id) && node.children.length > 0) {
      for (const child of node.children) visit(child);
    } else {
      nodes.set(node.id, node);
      mapLeaves(node, node);
    }
  };
  for (const root of layout.roots) visit(root);
  const grouped = new Map<string, Map<string, CellEdge>>();
  for (const edge of edges) {
    const from = cellMap.get(edge.from);
    const to = cellMap.get(edge.to);
    if (from === undefined || to === undefined || from === to) continue;
    let targets = grouped.get(from);
    if (!targets) grouped.set(from, (targets = new Map()));
    const previous = targets.get(to);
    if (previous) previous.weight += edge.weight;
    else targets.set(to, { from, to, weight: edge.weight });
  }
  const outgoing = new Map<string, CellEdge[]>();
  for (const [id, targets] of grouped) {
    outgoing.set(id, [...targets.values()].sort((a, b) => b.weight - a.weight || a.to.localeCompare(b.to)));
  }
  return { nodes, cellMap, outgoing, expanded };
}

/** Find the nearest expanded ancestor to collapse from a visible node. */
export function graphCollapseTarget(node: GraphNode | undefined, expanded: ReadonlySet<string>): string | null {
  let parent = node?.parent;
  while (parent) {
    if (parent.classGroup && expanded.has(parent.id)) return parent.id;
    parent = parent.parent;
  }
  return null;
}

/** The classes to collapse so that none of `nodes` (e.g. a whole selection) shows its members any more. */
export function graphCollapseTargets(
  nodes: Iterable<GraphNode | undefined>, expanded: ReadonlySet<string>,
): Set<string> {
  const targets = new Set<string>();
  for (const node of nodes) {
    const target = graphCollapseTarget(node, expanded);
    if (target !== null) targets.add(target);
  }
  return targets;
}

/** The collapsed groups among `nodes` (e.g. a whole selection) that can be opened to show their members. */
export function graphExpandTargets(
  nodes: Iterable<GraphNode | undefined>, expanded: ReadonlySet<string>,
): Set<string> {
  const targets = new Set<string>();
  for (const node of nodes) {
    if (node && !node.cell && node.children.length > 0 && !expanded.has(node.id)) targets.add(node.id);
  }
  return targets;
}

/** Collapse every class, leaving the other expanded groups as they are. */
export function graphCollapseAll(layout: GraphLayout, expanded: ReadonlySet<string>): Set<string> {
  const next = new Set(expanded);
  const visit = (node: GraphNode) => {
    if (node.classGroup) next.delete(node.id);
    for (const child of node.children) visit(child);
  };
  for (const root of layout.roots) visit(root);
  return next;
}

export function intersects(node: Pick<GraphNode, "x" | "y" | "w" | "h">, box: ViewBox): boolean {
  return node.x + node.w >= box.x && node.x <= box.x + box.w &&
    node.y + node.h >= box.y && node.y <= box.y + box.h;
}

/** Only the bounded detail frontier is scanned, never the underlying symbol graph. */
export function graphFrame(_layout: GraphLayout, level: GraphLevel, box: ViewBox) {
  const nodes: GraphNode[] = [];
  let omittedNodes = 0;
  for (const n of level.nodes.values()) {
    if (!intersects(n, box)) continue;
    if (nodes.length < GRAPH_NODE_LIMIT) nodes.push(n);
    else omittedNodes++;
  }
  const visible = new Set(nodes.map((n) => n.id));
  const edges: CellEdge[] = [];
  let omittedEdges = 0;
  for (const node of nodes) {
    for (const edge of level.outgoing.get(node.id) ?? []) {
      if (!visible.has(edge.to)) continue;
      if (edges.length < GRAPH_EDGE_LIMIT) edges.push(edge);
      else omittedEdges++;
    }

  }
  return { nodes, edges, omittedNodes, omittedEdges };
}

export interface GraphPoint { x: number; y: number }

export function graphSeed(index: number): GraphPoint {
  const radius = 65 * Math.sqrt(index + 0.5);
  const angle = index * Math.PI * (3 - Math.sqrt(5));
  return { x: radius * Math.cos(angle), y: radius * Math.sin(angle) };
}

/** Force positions belong to the simulation frontier; collapsed groups sit at their
 * descendants' centroid. Expanding never starts a new simulation or moves a leaf. */
export function positionGraph(
  layout: GraphLayout, basis: GraphLevel, level: GraphLevel, positions: ReadonlyMap<string, GraphPoint>,
) {
  const positioned = new Map<string, GraphNode>();
  const record = (node: GraphNode, point: GraphPoint, w: number, h: number) => {
    if (level.nodes.has(node.id)) positioned.set(node.id, { ...node, x: point.x - w / 2, y: point.y - h / 2, w, h });
  };
  const finer = (node: GraphNode, anchor: GraphNode, point: GraphPoint, region: number) => {
    const x = point.x + ((node.x + node.w / 2 - anchor.x) / anchor.w - 0.5) * region;
    const y = point.y + ((node.y + node.h / 2 - anchor.y) / anchor.h - 0.5) * region;
    const p = positions.get(node.id) ?? { x, y };
    record(node, p, Math.max(12, node.w / anchor.w * region), Math.max(12, node.h / anchor.h * region));
    const shifted = { x: point.x + p.x - x, y: point.y + p.y - y };
    if (level.expanded.has(node.id)) {
      for (const child of node.children) finer(child, anchor, shifted, region);
    }
  };
  const visit = (node: GraphNode): { x: number; y: number; count: number } => {
    let point = positions.get(node.id);
    if (basis.nodes.has(node.id)) {
      const p = point ?? { x: node.x + node.w / 2, y: node.y + node.h / 2 };
      const region = Math.max(120, Math.sqrt(node.count) * 32);
      record(node, p, region, node.count > 1 ? region : 56);
      if (level.expanded.has(node.id)) {
        for (const child of node.children) finer(child, node, p, region);
      }
      return { ...p, count: node.count };
    } else {
      let x = 0, y = 0, count = 0;
      for (const child of node.children) {
        const p = visit(child);
        x += p.x * p.count;
        y += p.y * p.count;
        count += p.count;
      }
      point = { x: x / Math.max(1, count), y: y / Math.max(1, count) };
    }
    const p = point ?? { x: node.x + node.w / 2, y: node.y + node.h / 2 };
    record(node, p, 120, 56);
    return { ...p, count: node.count };
  };
  for (const root of layout.roots) visit(root);
  return { ...level, nodes: positioned };
}

export function graphBounds(nodes: Iterable<GraphNode>): ViewBox {
  let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
  for (const n of nodes) {
    minX = Math.min(minX, n.x);
    minY = Math.min(minY, n.y);
    maxX = Math.max(maxX, n.x + n.w);
    maxY = Math.max(maxY, n.y + n.h);
  }
  return Number.isFinite(minX)
    ? { x: minX - 40, y: minY - 40, w: maxX - minX + 80, h: maxY - minY + 80 }
    : { x: 0, y: 0, w: 1, h: 1 };
}

function graphMembers(node: GraphNode): string[] {
  const members: string[] = [];
  const visit = (n: GraphNode) => {
    if (n.cell) members.push(n.cell.id);
    else for (const child of n.children) visit(child);
  };
  visit(node);
  return members;
}

/** Selection uses leaf ids so it survives zooming between symbols and groups. */
export function graphSelection(current: ReadonlySet<string>, node: GraphNode | undefined, additive: boolean): Set<string> {
  const next = new Set(additive ? current : []);
  if (!node) return next;
  const members = graphMembers(node);
  const remove = additive && members.every((id) => next.has(id));
  for (const id of members) {
    if (remove) next.delete(id);
    else next.add(id);
  }
  return next;
}
