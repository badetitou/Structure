import { describe, expect, it } from "vitest";
import type { Matrix } from "./api";
import { BAND_HEIGHT, BAND_MAX, BAND_MIN, clampBand, edgeLook, edgeRole, layerConformance, layerRanks, nodeLayers } from "./graphlayers";
import type { GraphLevel } from "./graphlayout";

const matrix = {
  layers: [
    { id: "data", label: "Data", order: 2 },
    { id: "ui", label: "UI", order: 0 },
    { id: "empty", label: "Empty", order: 1 },
    { id: "svc", label: "Service", order: 3 },
  ],
  cells: [
    { id: "ui/a", layer: "ui", domain: "a", size: 1 },
    { id: "data/a", layer: "data", domain: "a", size: 1 },
    { id: "svc/a", layer: "svc", domain: "a", size: 1 },
  ],
} as unknown as Matrix;

describe("layer ranks", () => {
  it("orders occupied layers by matrix order and skips empty ones", () => {
    const { layers, leaves } = layerRanks(matrix);
    expect(layers.map((l) => l.id)).toEqual(["ui", "data", "svc"]);
    expect(leaves.get("ui/a")).toBe(0);
    expect(leaves.get("svc/a")).toBe(2);
  });
});

describe("edge roles", () => {
  it("reads edges against the layer order", () => {
    expect(edgeRole(0, 1)).toBe("down");
    expect(edgeRole(1, 1)).toBe("same");
    expect(edgeRole(0, 2)).toBe("skip");
    expect(edgeRole(2, 0)).toBe("back");
    expect(edgeRole(undefined, 1)).toBeNull();
    expect(edgeRole(0, null)).toBeNull();
  });

  it("counts back-calls and reports layer pairs with no direct dependency", () => {
    const leaves = new Map([["u", 0], ["d", 1], ["s", 2]]);
    const result = layerConformance([
      { from: "u", to: "d" }, { from: "d", to: "u" }, { from: "u", to: "s" }, { from: "x", to: "u" },
    ], leaves, 3);
    expect(result.back).toBe(1);
    expect(result.backBy).toEqual([0, 1, 0]);
    expect(result.skip).toBe(1);
    expect(result.absent).toEqual([1]);
  });

  it("marks a node aggregating several layers as mixed", () => {
    const level = { cellMap: new Map([["a", "n"], ["b", "n"], ["c", "m"]]) } as unknown as GraphLevel;
    const out = nodeLayers(level, new Map([["a", 0], ["b", 1], ["c", 2]]));
    expect(out.get("n")).toBeNull();
    expect(out.get("m")).toBe(2);
  });
});

describe("edge visibility", () => {
  it("hides plain edges in focus mode but keeps violations and focused ones", () => {
    expect(edgeLook("down", "def", "focus", false).show).toBe(false);
    expect(edgeLook("back", "def", "focus", false)).toEqual({ show: true, dashed: true, violation: true });
    expect(edgeLook("down", "fwd", "focus", false).show).toBe(true);
    expect(edgeLook("down", "def", "focus", true).show).toBe(true);
    expect(edgeLook("down", "def", "all", false).show).toBe(true);
    expect(edgeLook("skip", "def", "all", false).dashed).toBe(true);
  });
});

describe("row height", () => {
  it("stays within the slider range and falls back on garbage", () => {
    expect(clampBand(10)).toBe(BAND_MIN);
    expect(clampBand(99_999)).toBe(BAND_MAX);
    expect(clampBand(400.4)).toBe(400);
    expect(clampBand(Number.NaN)).toBe(BAND_HEIGHT);
  });
});
