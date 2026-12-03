import { describe, expect, it } from "vitest";
import type { GravityGroup } from "./graphgravity";
import { communityHulls, convexHull } from "./graphhulls";
import type { GraphLevel, GraphNode } from "./graphlayout";

const node = (id: string, x: number, y: number) => ({ id, x, y, w: 10, h: 10 }) as GraphNode;

describe("convex hull", () => {
  it("drops interior points", () => {
    const hull = convexHull([{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 10, y: 10 }, { x: 0, y: 10 }, { x: 5, y: 5 }]);
    expect(hull).toHaveLength(4);
  });
});

describe("community hulls", () => {
  const groups = new Map<string, GravityGroup>([
    ["a", { application: "app", community: "community/0" }],
    ["b", { application: "app", community: "community/0" }],
    ["c", { application: "app", community: "community/1" }],
    ["d", { application: "app", community: "singletons/x" }],
  ]);
  const level = {
    cellMap: new Map([["a", "a"], ["b", "b"], ["c", "c"], ["d", "d"]]),
    nodes: new Map([node("a", 0, 0), node("b", 100, 0), node("c", 0, 200), node("d", 50, 50)].map((n) => [n.id, n])),
  } as unknown as GraphLevel;

  it("draws only multi-node, non-singleton communities", () => {
    const hulls = communityHulls(groups, level);
    expect(hulls.map((h) => h.key)).toEqual(["community/0"]);
    expect(hulls[0].label).toBe("Community 1");
    expect(hulls[0].nodes).toBe(2);
  });

  it("leaves frontier nodes mixing communities out", () => {
    const mixed = { ...level, cellMap: new Map([["a", "m"], ["b", "m"], ["c", "c"], ["d", "d"]]) } as unknown as GraphLevel;
    expect(communityHulls(groups, mixed)).toEqual([]);
  });
});
