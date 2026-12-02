import { describe, expect, it } from "vitest";
import { detectCommunities } from "./graphcommunities";

describe("Louvain graph communities", () => {
  it("groups densely linked symbols despite a weak connection between communities", () => {
    const edges = Array.from({ length: 8 }, (_, from) => ({
      from,
      targets: Array.from({ length: 8 }, (_, to): [number, number] => [to, 20])
        .filter(([to]) => to !== from && Math.floor(to / 4) === Math.floor(from / 4)),
    }));
    edges[3].targets.push([4, 1]);
    const result = detectCommunities({ count: 8, edges });
    expect(result.count).toBe(2);
    expect(new Set(result.membership.slice(0, 4)).size).toBe(1);
    expect(new Set(result.membership.slice(4, 8)).size).toBe(1);
    expect(result.membership[0]).not.toBe(result.membership[4]);
    expect(detectCommunities({ count: 8, edges }).membership).toEqual(result.membership);
  });

  it("retains isolated symbols, including an entirely disconnected graph", () => {
    const result = detectCommunities({ count: 1000, edges: [] });
    expect(result.membership).toHaveLength(1000);
    expect(new Set(result.membership).size).toBe(1000);
    expect(detectCommunities({ count: 0, edges: [] }).membership).toHaveLength(0);
  });
});
