import { describe, expect, it } from "vitest";
import { absentCells, edgeConformance, layerRanks } from "./conformance";

const layers = [
  { id: "unknown", label: "?", order: 99 },
  { id: "ui", label: "UI", order: 0 },
  { id: "business", label: "Business", order: 1 },
  { id: "data", label: "Data", order: 2 },
];
const ranks = layerRanks(layers);
const cells = [
  { id: "ui:a", layer: "ui" },
  { id: "business:b", layer: "business" },
  { id: "business:c", layer: "business" },
  { id: "data:d", layer: "data" },
  { id: "unknown:u", layer: "unknown" },
];
const byId = new Map(cells.map((c) => [c.id, c]));

describe("conformance", () => {
  it("ranks declared layers, unknown last and unranked", () => {
    expect([...ranks]).toEqual([["ui", 0], ["business", 1], ["data", 2]]);
  });

  it("classifies edges against the layer order", () => {
    expect(edgeConformance("ui:a", "business:b", byId, ranks)).toBe("next");
    expect(edgeConformance("ui:a", "data:d", byId, ranks)).toBe("skip");
    expect(edgeConformance("business:b", "business:c", byId, ranks)).toBe("same");
    expect(edgeConformance("data:d", "ui:a", byId, ranks)).toBe("back");
    expect(edgeConformance("ui:a", "unknown:u", byId, ranks)).toBeNull();
    expect(edgeConformance("ui:a", "nope", byId, ranks)).toBeNull();
  });

  it("strips the project prefix of aligned layers", () => {
    const aligned = new Map([["x", { id: "x", layer: "p|ui" }], ["y", { id: "y", layer: "p|data" }]]);
    expect(edgeConformance("x", "y", aligned, ranks)).toBe("skip");
  });

  it("finds cells above the bottom that reach nothing lower", () => {
    const edges = [
      { from: "ui:a", to: "business:b", weight: 1 },
      { from: "business:c", to: "business:b", weight: 1 },
      { from: "data:d", to: "ui:a", weight: 1 },
    ];
    expect([...absentCells(cells, edges, ranks)]).toEqual(["business:b", "business:c"]);
  });
});
