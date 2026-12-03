import { describe, expect, it } from "vitest";
import { graphGravity, type GravityGroup } from "./graphgravity";
import type { GraphLevel, GraphPoint } from "./graphlayout";

const groups = new Map<string, GravityGroup>([
  ["front-a", { application: "front", community: "a" }],
  ["front-b", { application: "front", community: "b" }],
  ["back-a", { application: "back", community: "a" }],
  ["back-b", { application: "back", community: "b" }],
]);
const level: GraphLevel = {
  nodes: new Map(), outgoing: new Map(), expanded: new Set(),
  cellMap: new Map([...groups.keys()].map((id) => [id, id])),
};
const distance = (a: GraphPoint, b: GraphPoint) => Math.hypot(a.x - b.x, a.y - b.y);

describe("graph gravity layouts", () => {
  it("leaves free force without group attractors", () => {
    expect(graphGravity("free", groups, level).size).toBe(0);
  });

  it("offers different community, application and two-level centres without changing identities", () => {
    const communities = graphGravity("communities", groups, level);
    expect(communities.get("front-a")?.application).toBeUndefined();
    expect(communities.get("front-a")?.x).toBe(communities.get("back-a")?.x);
    expect(communities.get("front-a")?.x).not.toBe(communities.get("front-b")?.x);
    const apps = graphGravity("applications", groups, level);
    expect(apps.get("front-a")).toEqual(apps.get("front-b"));
    expect(apps.get("front-a")?.x).not.toBe(apps.get("back-a")?.x);
    const nested = graphGravity("nested", groups, level);
    expect(new Set([...nested.values()].map((p) => `${p.x},${p.y}`)).size).toBe(4);
    const within = distance(nested.get("front-a")!, nested.get("front-b")!);
    const between = Math.min(...["front-a", "front-b"].flatMap((a) =>
      ["back-a", "back-b"].map((b) => distance(nested.get(a)!, nested.get(b)!))));
    expect(between).toBeGreaterThan(within);
    expect([...nested.keys()].sort()).toEqual([...groups.keys()].sort());
    expect(graphGravity("nested", new Map([...groups].reverse()), level)).toEqual(nested);
  });

  it("averages targets for collapsed groups and keeps the worker input bounded", () => {
    const coarse = { ...level, cellMap: new Map([...groups.keys()].map((id) =>
      [id, id === "back-b" ? id : "aggregate"])) };
    const targets = graphGravity("nested", groups, coarse);
    const detailed = graphGravity("nested", groups, level);
    expect(targets.size).toBe(2);
    expect(targets.get("aggregate")).toEqual({
      x: ["front-a", "front-b", "back-a"].reduce((sum, id) => sum + detailed.get(id)!.x, 0) / 3,
      y: 0, application: undefined, group: undefined,
    });
    const many = new Map(Array.from({ length: 100_000 }, (_, i) => [
      `symbol-${i}`, { application: `app-${i % 2}`, community: `community-${i % 20}` },
    ]));
    const bounded = { ...level, cellMap: new Map([...many.keys()].map((id, i) => [id, `node-${i % 2000}`])) };
    const result = graphGravity("nested", many, bounded);
    expect(result.size).toBe(2000);
    for (const p of result.values()) expect(Number.isFinite(p.x) && Number.isFinite(p.y)).toBe(true);
  });

  it("puts layer rank on the row axis and communities on the column axis", () => {
    const layers = new Map([["front-a", 0], ["front-b", 0], ["back-a", 1], ["back-b", 1]]);
    const rows = graphGravity("layers", groups, level, layers);
    expect(rows.get("front-a")?.y).toBe(rows.get("front-b")?.y);
    expect(rows.get("back-a")?.y).toBeGreaterThan(rows.get("front-a")?.y ?? 0);
    expect(rows.get("front-a")?.layered).toBe(true);
    expect(rows.get("front-a")?.x).toBe(rows.get("front-b")?.x);
    const grid = graphGravity("layers-communities", groups, level, layers);
    expect(grid.get("front-a")?.x).toBe(grid.get("back-a")?.x);
    expect(grid.get("front-a")?.x).not.toBe(grid.get("front-b")?.x);
  });

  it("scales row spacing with the band height", () => {
    const layers = new Map([["front-a", 0], ["back-a", 1]]);
    const tall = graphGravity("layers", groups, level, layers, 800);
    expect(tall.get("back-a")?.y).toBe(800);
  });
});
