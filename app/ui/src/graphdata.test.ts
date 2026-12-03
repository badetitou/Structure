import { describe, expect, it } from "vitest";
import type { Impact, Matrix, SymbolGraph } from "./api";
import { cellGraphMatrix, matrixColours, symbolImpact, symbolMatrix } from "./graphdata";
import { graphDefaultExpanded, graphLayout, graphLevel } from "./graphlayout";

const matrix: Matrix = {
  project: "p", language: "java",
  layers: [{ id: "ui", label: "UI", order: 0 }, { id: "core", label: "Core", order: 1 }],
  domains: ["orders", "users"],
  cells: [
    { id: "ui:orders", layer: "ui", domain: "orders", size: 1 },
    { id: "core:orders", layer: "core", domain: "orders", size: 1 },
    { id: "core:users", layer: "core", domain: "users", size: 1 },
  ],
  edges: [], httpEdges: [], rpcEdges: [],
  stats: { files: 1, symbols: 4, edges: 1, elapsed_ms: 0 },
};
const graph: SymbolGraph = {
  symbols: [
    { id: "A", name: "Controller", kind: "class", file: "A.java", line: 1, cell: "ui:orders" },
    { id: "A#submit(1)", name: "submit", kind: "method", file: "A.java", line: 2, cell: "ui:orders" },
    { id: "B", name: "Service", kind: "class", file: "B.java", line: 1, cell: "core:orders" },
  ],
  edges: [{ from: 1, targets: [[2, 3]] }],
  total_symbols: 3, total_edges: 1,
};

describe("symbol graph projection", () => {
  it("renders real symbols including members, without inventing cell-level dependencies", () => {
    const projected = symbolMatrix(matrix, graph);
    expect(projected.cells.map((c) => c.id)).toEqual(["A", "A#submit(1)", "B"]);
    expect(projected.cells[1].layer).toBe("ui:orders");
    expect(projected.edges).toEqual([{ from: "A#submit(1)", to: "B", weight: 3 }]);
    expect(projected.layers.map((l) => l.id)).toEqual(["ui:orders", "core:orders"]);
    expect(projected.classMembers).toEqual(new Map([["A", ["A#submit(1)"]]]));

    const layout = graphLayout(projected, projected.classMembers);
    const defaultLevel = graphLevel(layout, graphDefaultExpanded(layout), projected.edges);
    const classGroup = [...defaultLevel.nodes.values()].find((node) => node.classGroup)!;
    expect(defaultLevel.nodes.has("cell/A#submit(1)")).toBe(false);
    expect(defaultLevel.cellMap.get("A#submit(1)")).toBe(classGroup.id);
    const open = graphLevel(layout, new Set([...defaultLevel.expanded, classGroup.id]), projected.edges);
    expect(open.nodes.has("cell/A#submit(1)")).toBe(true);
  });

  it("uses the existing categorical palette with both matrix coordinates", () => {
    const colours = matrixColours(matrix);
    expect(colours.get("ui:orders")?.token).not.toBe(colours.get("core:orders")?.token);
    expect(colours.get("core:users")?.token).not.toBe(colours.get("core:orders")?.token);
    for (const colour of colours.values()) {
      expect(colour.token).toMatch(/^--lane-[0-7]$/);
      expect(colour.strength).toBe(1);
    }
  });

  it("groups by detected communities without changing symbol identity or matrix colours", () => {
    const projected = symbolMatrix(matrix, graph, new Uint32Array([0, 0, 1]));
    expect(projected.cells.map((c) => c.id)).toEqual(["A", "A#submit(1)", "B"]);
    expect(projected.cells[0].layer).toBe(projected.cells[1].layer);
    expect(projected.cells[0].layer).not.toBe(projected.cells[2].layer);
    expect(projected.edges).toEqual([{ from: "A#submit(1)", to: "B", weight: 3 }]);
  });

  it("recognizes TypeScript class members by their generated symbol ids", () => {
    const graph: SymbolGraph = {
      symbols: [
        { id: "src/button.ts#Button", name: "Button", kind: "class", file: "src/button.ts", line: 1, cell: "ui:orders" },
        { id: "src/button.ts#Button.render", name: "render", kind: "method", file: "src/button.ts", line: 2, cell: "ui:orders" },
        { id: "src/button.ts#Button.label", name: "label", kind: "field", file: "src/button.ts", line: 3, cell: "ui:orders" },
      ],
      edges: [], total_symbols: 3, total_edges: 0,
    };
    expect(symbolMatrix(matrix, graph).classMembers).toEqual(new Map([
      ["src/button.ts#Button", ["src/button.ts#Button.render", "src/button.ts#Button.label"]],
    ]));
  });

  it("maps overlays by exact symbol id rather than colouring every symbol of a changed cell", () => {
    const impact: Impact = {
      base: "a", head: null, changed_files: [],
      changed_symbols: ["A"], impacted_symbols: [{ id: "B", distance: 1 }],
      changed_cells: ["ui:orders"], impacted_cells: [{ id: "core:orders", distance: 1 }],
    };
    expect(symbolImpact(impact).changed_cells).toEqual(["A"]);
    expect(symbolImpact(impact).impacted_cells).toEqual([{ id: "B", distance: 1 }]);
  });

  it("keeps applications separate in the group hierarchy even when a community spans frontend and backend", () => {
    const multi = { ...matrix, projects: [
      { name: "front", root: "/front", language: "typescript" as const },
      { name: "front-api", root: "/back", language: "java" as const },
    ] };
    const symbols = graph.symbols.map((s, i) => ({ ...s, file: `${i === 2 ? "front-api" : "front"}/${s.file}` }));
    const projected = symbolMatrix(multi, { ...graph, symbols }, new Uint32Array([0, 0, 0]));
    expect(projected.cells[0].layer).toBe(projected.cells[1].layer);
    expect(projected.cells[0].layer).not.toBe(projected.cells[2].layer);
    expect(projected.gravityGroups.get("A")?.application).toBe("front");
    expect(projected.gravityGroups.get("B")?.application).toBe("front-api");
    expect(projected.gravityGroups.get("A")?.community).toBe(projected.gravityGroups.get("B")?.community);
    const fallback = cellGraphMatrix({ ...multi, cells: [
      { ...matrix.cells[0], id: "front", domain: "front/orders" },
      { ...matrix.cells[0], id: "back", domain: "front-api/orders" },
    ] });
    expect(fallback.cells[0].layer).not.toBe(fallback.cells[1].layer);
    expect(fallback.gravityGroups.get("back")?.application).toBe("front-api");
  });
});
