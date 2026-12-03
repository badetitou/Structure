import { describe, expect, it } from "vitest";
import type { Matrix } from "./api";
import { BWD, FWD, edgeKind, hoverCellPaint } from "./cellstate";
import { adjacency, reach } from "./graph";
import {
  GRAPH_EDGE_LIMIT, GRAPH_NODE_LIMIT, graphBounds, graphBudgetDepth, graphCollapseAll, graphCollapseTarget,
  graphCollapseTargets, graphDefaultExpanded, graphExpandTargets,
  graphFrame, graphInitialExpanded, graphLayout, graphLevel, graphReachAnchor, graphSeed, graphSelection, positionGraph,
} from "./graphlayout";

function matrix(count: number): Matrix {
  return {
    project: "test",
    language: "java",
    domains: [],
    stats: { files: 1, symbols: count, edges: 0, elapsed_ms: 0 },
    layers: [{ id: "code", label: "Code", order: 0 }],
    cells: Array.from({ length: count }, (_, i) => ({
      id: `c${i}`, domain: `domain-${String(i).padStart(6, "0")}`, layer: "code", size: i + 1,
    })),
    edges: [], httpEdges: [], rpcEdges: [],
  };
}

describe("graph expand and collapse", () => {
  const atDepth = (layout: ReturnType<typeof graphLayout>, depth: number) =>
    graphLevel(layout, graphInitialExpanded(layout, depth), []);

  it("replaces a node selection on click and toggles individual symbols on Shift-click", () => {
    const layout = graphLayout(matrix(4));
    const first = graphSelection(new Set(), layout.leaves.get("c0"), false);
    const both = graphSelection(first, layout.leaves.get("c1"), true);
    expect([...both]).toEqual(["c0", "c1"]);
    expect([...graphSelection(both, layout.leaves.get("c0"), true)]).toEqual(["c1"]);
    expect([...graphSelection(both, layout.leaves.get("c2"), false)]).toEqual(["c2"]);
    expect([...first]).toEqual(["c0"]);
    expect(graphSelection(both, undefined, false).size).toBe(0);
    expect(graphSelection(both, undefined, true)).toEqual(both);
  });

  it("adds or removes a collapsed group without losing selections outside it", () => {
    const layout = graphLayout(matrix(4));
    const group = layout.roots[0].children[0];
    const selected = graphSelection(new Set(["c0", "c3"]), group, true);
    expect([...selected].sort()).toEqual(["c0", "c1", "c3"]);
    expect([...graphSelection(selected, group, true)]).toEqual(["c3"]);
    const detailed = atDepth(layout, layout.maxDepth);
    expect([...selected].map((id) => detailed.nodes.get(detailed.cellMap.get(id)!)?.cell?.id))
      .toEqual([...selected]);
  });

  it("expands and collapses groups independently, preserving the visible frontier and edge aggregation", () => {
    const layout = graphLayout(matrix(4));
    const root = layout.roots[0];
    const collapsed = graphLevel(layout, new Set(), []);
    expect([...collapsed.nodes.keys()]).toEqual([root.id]);
    expect(collapsed.cellMap.size).toBe(4);

    const expandedRoot = new Set([root.id]);
    const firstGroup = root.children[0];
    const mixed = new Set([root.id, firstGroup.id]);
    const level = graphLevel(layout, mixed, [
      { from: "c0", to: "c2", weight: 3 },
      { from: "c1", to: "c2", weight: 4 },
    ]);

    expect(level.nodes.has(root.id)).toBe(false);
    expect(level.nodes.has(firstGroup.id)).toBe(false);
    expect(level.nodes.size).toBe(3);
    expect(level.cellMap.size).toBe(4);
    expect([...level.outgoing.values()].flat().map((edge) => edge.weight).sort((a, b) => a - b)).toEqual([3, 4]);

    expect(graphCollapseTarget(level.nodes.get(root.children[1].id), mixed)).toBeNull();
    expect(graphCollapseTarget(level.nodes.get(firstGroup.children[0].id), expandedRoot)).toBeNull();
  });

  it("shows all class nodes while keeping their methods and fields collapsed", () => {
    const layout = graphLayout(matrix(4), new Map([["c0", ["c1", "c2"]]]));
    const expanded = graphDefaultExpanded(layout);
    const collapsed = graphLevel(layout, expanded, []);
    const classGroup = [...collapsed.nodes.values()].find((node) => node.classGroup)!;

    expect(classGroup).toBeDefined();
    expect([...collapsed.nodes.values()].filter((node) => node.cell).map((node) => node.cell?.id)).toEqual(["c3"]);
    expect(collapsed.cellMap.get("c0")).toBe(classGroup.id);
    expect(collapsed.cellMap.get("c1")).toBe(classGroup.id);
    expect(collapsed.cellMap.get("c2")).toBe(classGroup.id);

    const opened = graphLevel(layout, new Set([...expanded, classGroup.id]), []);
    expect([...opened.nodes.values()].filter((node) => node.cell).map((node) => node.cell?.id).sort())
      .toEqual(["c0", "c1", "c2", "c3"]);
    expect(graphCollapseTarget(opened.nodes.get("cell/c1"), opened.expanded)).toBe(classGroup.id);
  });

  it("collapses the classes of every selected member at once, or every class", () => {
    const layout = graphLayout(matrix(6), new Map([["c0", ["c1"]], ["c2", ["c3"]]]));
    const base = graphDefaultExpanded(layout);
    const classes = [...graphLevel(layout, base, []).nodes.values()].filter((n) => n.classGroup);
    expect(classes).toHaveLength(2);
    const opened = new Set([...base, ...classes.map((n) => n.id)]);
    const level = graphLevel(layout, opened, []);
    const members = ["cell/c1", "cell/c3", "cell/c4"].map((id) => level.nodes.get(id));
    expect(members.every(Boolean)).toBe(true);

    const targets = graphCollapseTargets(members, opened);
    expect([...targets].sort()).toEqual(classes.map((n) => n.id).sort());
    expect(graphCollapseTargets([undefined, level.nodes.get("cell/c4")], opened).size).toBe(0);
    // Already collapsed classes are not targets again.
    expect(graphCollapseTargets(members, base).size).toBe(0);

    const all = graphCollapseAll(layout, opened);
    expect(classes.some((n) => all.has(n.id))).toBe(false);
    expect([...all].sort()).toEqual([...base].sort());
    expect(opened.size).toBe(base.size + 2);
  });

  it("opens every collapsed group of a selection at once", () => {
    const layout = graphLayout(matrix(6), new Map([["c0", ["c1"]], ["c2", ["c3"]]]));
    const base = graphDefaultExpanded(layout);
    const level = graphLevel(layout, base, []);
    const classes = [...level.nodes.values()].filter((n) => n.classGroup);
    const leaf = [...level.nodes.values()].find((n) => n.cell);
    const targets = graphExpandTargets([...classes, leaf, undefined], base);
    expect([...targets].sort()).toEqual(classes.map((n) => n.id).sort());
    expect(graphExpandTargets(classes, new Set([...base, ...targets])).size).toBe(0);
  });

  it("preserves every cell and its size through coarse and detailed levels", () => {
    const m = matrix(17);
    const layout = graphLayout(m);
    const coarse = graphLevel(layout, new Set(), []);
    expect(coarse.nodes.size).toBe(1);
    expect([...coarse.nodes.values()][0].size).toBe(153);
    expect(new Set(coarse.cellMap.values()).size).toBe(1);
    const detailed = atDepth(layout, layout.maxDepth);
    expect(detailed.nodes.size).toBe(17);
    for (const c of m.cells) {
      const node = detailed.nodes.get(detailed.cellMap.get(c.id)!);
      expect(node?.cell?.members).toEqual([c.id]);
      expect(node?.size).toBe(c.size);
    }
  });

  it("aggregates directed edge weights, drops internal edges and keeps isolated cells", () => {
    const m = matrix(4);
    const layout = graphLayout(m);
    const level = graphLevel(layout, graphInitialExpanded(layout, 1), [
      { from: "c0", to: "c2", weight: 3 },
      { from: "c1", to: "c2", weight: 4 },
      { from: "c2", to: "c0", weight: 2 },
      { from: "c0", to: "c1", weight: 99 },
    ]);
    expect([...level.outgoing.values()].flat().map((e) => e.weight).sort((a, b) => a - b)).toEqual([2, 7]);
    expect(level.cellMap.size).toBe(4);
  });

  it("uses rendered node ids for transitive reaches and reached-by colours", () => {
    const layout = graphLayout(matrix(5));
    const level = atDepth(layout, layout.maxDepth);
    const withEdges = graphLevel(layout, level.expanded, [
      { from: "c0", to: "c1", weight: 1 },
      { from: "c1", to: "c2", weight: 1 },
      { from: "c3", to: "c0", weight: 1 },
    ]);
    const id = (cell: string) => withEdges.cellMap.get(cell)!;
    const adj = adjacency([...withEdges.outgoing.values()].flat());
    const hover = { id: id("c0"), fwd: reach(id("c0"), adj, "forward"), bwd: reach(id("c0"), adj, "backward") };
    expect(hoverCellPaint(id("c2"), hover).fill).toBe(FWD);
    expect(hoverCellPaint(id("c3"), hover).fill).toBe(BWD);
    expect(hoverCellPaint(id("c4"), hover).opacity).toBe(0.25);
    expect(edgeKind(id("c1"), id("c2"), hover, null)).toBe("fwd");
    expect(edgeKind(id("c3"), id("c0"), hover, null)).toBe("bwd");
  });

  it("keeps pinned reach colours after pointer leave or hovering another entity, across group expansion", () => {
    const layout = graphLayout(matrix(5));
    const edges = [{ from: "c0", to: "c1", weight: 1 }, { from: "c1", to: "c2", weight: 1 }];
    const detailed = graphLevel(layout, graphInitialExpanded(layout, layout.maxDepth), edges);
    const anchor = detailed.cellMap.get("c0")!;
    const other = detailed.cellMap.get("c4")!;
    expect(graphReachAnchor(detailed, null, "c0")).toBe(anchor);
    expect(graphReachAnchor(detailed, other, "c0")).toBe(anchor);
    const adj = adjacency([...detailed.outgoing.values()].flat());
    const pinned = { id: anchor, fwd: reach(anchor, adj, "forward"), bwd: reach(anchor, adj, "backward") };
    expect(hoverCellPaint(detailed.cellMap.get("c2")!, pinned).fill).toBe(FWD);
    expect(hoverCellPaint(other, pinned).opacity).toBe(0.25);
    const coarse = graphLevel(layout, new Set(), edges);
    expect(graphReachAnchor(coarse, null, "c0")).toBe(coarse.cellMap.get("c0"));
    expect(graphReachAnchor(detailed, other, null)).toBe(other);
    expect(graphReachAnchor(detailed, null, null)).toBeNull();
    expect(graphReachAnchor(detailed, other, "missing")).toBeNull();
  });

  it("has stable positions across expansion levels and culls offscreen nodes and links", () => {
    const layout = graphLayout(matrix(100));
    const level = atDepth(layout, layout.maxDepth);
    const withEdges = graphLevel(layout, level.expanded, [{ from: "c0", to: "c99", weight: 1 }]);
    const leaf = layout.leaves.get("c0")!;
    const box = { x: leaf.x + 1, y: leaf.y + 1, w: leaf.w - 2, h: leaf.h - 2 };
    const frame = graphFrame(layout, withEdges, box);
    expect(frame.nodes).toEqual([leaf]);
    expect(frame.edges).toEqual([]);
    expect(withEdges.nodes.get(leaf.id)).toBe(leaf);
    expect(graphFrame(layout, withEdges, { x: -100, y: -100, w: 1, h: 1 }).nodes).toEqual([]);
  });

  it("bounds drawing for a 100,000-cell graph without losing access to its last cell", () => {
    const layout = graphLayout(matrix(100_000));
    const level = atDepth(layout, layout.maxDepth);
    const full = graphFrame(layout, level, { x: 0, y: 0, w: layout.width, h: layout.height });
    expect(full.nodes).toHaveLength(GRAPH_NODE_LIMIT);
    expect(full.omittedNodes).toBe(100_000 - GRAPH_NODE_LIMIT);
    const last = layout.leaves.get("c99999")!;
    expect(graphFrame(layout, level, {
      x: last.x + 1, y: last.y + 1, w: last.w - 2, h: last.h - 2,
    }).nodes).toEqual([last]);
  });

  it("bounds dense edge drawing and reports omitted links", () => {
    const m = matrix(150);
    const layout = graphLayout(m);
    const edges = m.cells.flatMap((a) => m.cells.filter((b) => a !== b).map((b) => ({
      from: a.id, to: b.id, weight: 1,
    })));
    const frame = graphFrame(layout, graphLevel(layout, graphInitialExpanded(layout, layout.maxDepth), edges), {
      x: 0, y: 0, w: layout.width, h: layout.height,
    });
    expect(frame.edges).toHaveLength(GRAPH_EDGE_LIMIT);
    expect(frame.omittedEdges).toBe(150 * 149 - GRAPH_EDGE_LIMIT);
  });

  it("handles an empty analysis", () => {
    const layout = graphLayout(matrix(0));
    expect(graphBudgetDepth(layout, 2000)).toBe(0);
    expect(graphFrame(layout, graphLevel(layout, new Set(), []), { x: 0, y: 0, w: 100, h: 100 }).nodes).toEqual([]);
  });

  it("shows hundreds of nodes initially but bounds simulation for 100,000 symbols", () => {
    const layout = graphLayout(matrix(100_000));
    const depth = graphBudgetDepth(layout, 2000);
    expect(layout.levelCounts[depth]).toBeGreaterThanOrEqual(1000);
    expect(atDepth(layout, depth).nodes.size).toBeLessThanOrEqual(2000);
    expect(atDepth(layout, graphBudgetDepth(layout, 10_000)).nodes.size).toBeLessThanOrEqual(10_000);
  });

  it("coarsens at the force positions without moving detailed symbols", () => {
    const layout = graphLayout(matrix(4));
    const basis = atDepth(layout, layout.maxDepth);
    const points = new Map([...basis.nodes.keys()].map((id, i) => [id, { x: i * 100, y: 0 }]));
    const coarse = positionGraph(layout, basis, graphLevel(layout, new Set(), []), points);
    const root = [...coarse.nodes.values()][0];
    expect(root.x + root.w / 2).toBe(150);
    const detailed = positionGraph(layout, basis, basis, points);
    for (const n of detailed.nodes.values()) expect(n.x + n.w / 2).toBe(points.get(n.id)?.x);
    expect(graphBounds(detailed.nodes.values())).toEqual({ x: -100, y: -68, w: 500, h: 136 });
    expect(graphSeed(0)).toEqual(graphSeed(0));
    expect(graphSeed(1)).not.toEqual(graphSeed(0));
  });

  it("reveals every symbol beyond the simulation budget, including the last of 100,000", () => {
    const layout = graphLayout(matrix(100_000));
    const basis = atDepth(layout, graphBudgetDepth(layout, 2000));
    const points = new Map([...basis.nodes.keys()].map((id, i) => [id, graphSeed(i)]));
    const all = atDepth(layout, layout.maxDepth);
    const detailed = positionGraph(layout, basis, all, points);
    expect(detailed.nodes.size).toBe(100_000);
    const last = layout.leaves.get("c99999")!;
    expect(basis.nodes.has(last.id)).toBe(false);
    expect(detailed.nodes.get(last.id)?.cell?.id).toBe("c99999");
    const pinned = new Map(points).set(last.id, { x: 12345, y: 67890 });
    const moved = positionGraph(layout, basis, all, pinned).nodes.get(last.id)!;
    expect(moved.x + moved.w / 2).toBe(12345);
    expect(moved.y + moved.h / 2).toBe(67890);
  });

  it("bounds the simulation even with thousands of singleton communities", () => {
    const m = matrix(10_000);
    m.layers = m.cells.map((c, order) => ({ id: c.id, label: c.id, order }));
    m.cells = m.cells.map((c) => ({ ...c, layer: c.id }));
    const layout = graphLayout(m);
    const level = atDepth(layout, graphBudgetDepth(layout, 2000));
    expect(level.nodes.size).toBeLessThanOrEqual(2000);
    expect(level.cellMap.size).toBe(10_000);
    expect(layout.leaves.has("c9999")).toBe(true);
  });
});
