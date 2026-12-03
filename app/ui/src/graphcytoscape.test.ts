import cytoscape from "cytoscape";
import { afterEach, describe, expect, it } from "vitest";
import type { ElementDefinition } from "cytoscape";
import type { Matrix } from "./api";
import { graphDragPins, graphSelectedLeaves, updateGraph } from "./graphcytoscape";
import { graphInitialExpanded, graphLayout, graphLevel, positionGraph } from "./graphlayout";

const matrix: Matrix = {
  project: "test", language: "java", domains: ["a", "b", "c", "d"],
  layers: [{ id: "code", label: "Code", order: 0 }],
  cells: ["a", "b", "c", "d"].map((id) => ({ id, layer: "code", domain: id, size: 1 })),
  edges: [], httpEdges: [], rpcEdges: [],
  stats: { files: 1, symbols: 4, edges: 0, elapsed_ms: 0 },
};
const layout = graphLayout(matrix);
const detail = graphLevel(layout, graphInitialExpanded(layout, layout.maxDepth), []);
const cy = () => cytoscape({ headless: true, layout: { name: "preset" } });
const instances: ReturnType<typeof cy>[] = [];
function instance() {
  const graph = cy();
  instances.push(graph);
  return graph;
}
afterEach(() => { for (const graph of instances.splice(0)) graph.destroy(); });

describe("Cytoscape graph adapter", () => {
  it("reconciles opaque symbol ids without replacing nodes or resetting their selection", () => {
    const graph = instance();
    const a = "cell/app::Class.method(String[])";
    const b = "cluster/app/a/b";
    const nodes: ElementDefinition[] = [
      { data: { id: a, label: "a" }, position: { x: 1, y: 2 }, selected: true },
      { data: { id: b }, position: { x: 3, y: 4 } },
    ];
    updateGraph(graph, [...nodes, { data: { id: "edge/forward", source: a, target: b } }]);
    const original = graph.getElementById(a)[0];
    updateGraph(graph, [
      { ...nodes[0], data: { id: a, label: "renamed" }, position: { x: 10, y: 20 } },
      nodes[1], { data: { id: "edge/reverse", source: b, target: a } },
    ]);
    expect(graph.getElementById(a)[0]).toBe(original);
    expect(graph.getElementById(a).selected()).toBe(true);
    expect(graph.getElementById(a).position()).toEqual({ x: 10, y: 20 });
    expect(graph.getElementById(a).data("label")).toBe("renamed");
    expect(graph.getElementById("edge/forward").empty()).toBe(true);
    expect(graph.getElementById("edge/reverse").source().id()).toBe(b);
    updateGraph(graph, [nodes[0]]);
    expect(graph.nodes()).toHaveLength(1);
    expect(graph.edges()).toHaveLength(0);
  });

  it("keeps exact leaf selections through offscreen culling and collapsed-group selection", () => {
    const graph = instance();
    updateGraph(graph, [{ data: { id: detail.cellMap.get("a")! }, selected: true }]);
    expect(graphSelectedLeaves(graph, detail, new Set(["d"]))).toEqual(new Set(["a", "d"]));
    graph.nodes().unselect();
    expect(graphSelectedLeaves(graph, detail, new Set(["a", "d"]))).toEqual(new Set(["d"]));
    const coarse = graphLevel(layout, graphInitialExpanded(layout, 1), []);
    const first = coarse.cellMap.get("a")!;
    updateGraph(graph, [...coarse.nodes.keys()].map((id) => ({ data: { id }, selected: id === first })));
    expect(graphSelectedLeaves(graph, coarse, new Set())).toEqual(new Set(["a", "b"]));
    expect(graphSelectedLeaves(graph, coarse, new Set(["a"]))).toEqual(new Set(["a"]));
    graph.nodes().select();
    expect(graphSelectedLeaves(graph, coarse, new Set(["a"]))).toEqual(new Set(["a", "c", "d"]));
  });

  it("translates all simulation descendants when dragging a collapsed community", () => {
    const positions = new Map([...detail.nodes.keys()].map((id, i) => [id, { x: i * 100, y: i * 50 }]));
    const coarse = positionGraph(layout, detail, graphLevel(layout, graphInitialExpanded(layout, 1), []), positions);
    const id = coarse.cellMap.get("a")!;
    const pins = graphDragPins(detail, coarse, positions, new Map([[id, { x: 75, y: -30 }]]));
    expect(pins.size).toBe(2);
    for (const cell of ["a", "b"]) {
      const leaf = detail.cellMap.get(cell)!;
      const original = positions.get(leaf)!;
      expect(pins.get(leaf)).toEqual({ x: original.x + 75, y: original.y - 30 });
    }
    expect(pins.has(detail.cellMap.get("c")!)).toBe(false);
  });

  it("pins fine symbols beyond the simulation frontier without moving their coarse neighbours", () => {
    const basis = graphLevel(layout, new Set(), []);
    const root = [...basis.nodes.keys()][0];
    const positions = new Map([[root, { x: 100, y: 200 }]]);
    const finer = positionGraph(layout, basis, detail, positions);
    const id = detail.cellMap.get("d")!;
    const leaf = finer.nodes.get(id)!;
    const pins = graphDragPins(basis, finer, positions, new Map([[id, { x: -20, y: 40 }]]));
    expect(pins).toEqual(new Map([[id, { x: leaf.x + leaf.w / 2 - 20, y: leaf.y + leaf.h / 2 + 40 }]]));
  });
});
