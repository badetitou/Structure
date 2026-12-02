import { describe, expect, it } from "vitest";
import { graphSimulation, type ForceNode } from "./graphforce";
import { graphSeed } from "./graphlayout";

describe("force graph", () => {
  it("uses dependencies to bring connected symbols closer and keeps isolated symbols", () => {
    const nodes: ForceNode[] = Array.from({ length: 60 }, (_, i) => ({ id: String(i), ...graphSeed(i) }));
    const simulation = graphSimulation(nodes, [{ source: "0", target: "59", weight: 10 }]).stop();
    const distance = () => Math.hypot((nodes[0].x ?? 0) - (nodes[59].x ?? 0), (nodes[0].y ?? 0) - (nodes[59].y ?? 0));
    const before = distance();
    simulation.tick(160);
    expect(distance()).toBeLessThan(before / 2);
    expect(nodes).toHaveLength(60);
    for (const n of nodes) expect(Number.isFinite(n.x) && Number.isFinite(n.y)).toBe(true);
  });

  it("respects a dragged node's pin while its neighbours continue arranging", () => {
    const nodes: ForceNode[] = [
      { id: "pinned", x: 300, y: 200, fx: 300, fy: 200 },
      { id: "free", x: -300, y: -200 },
    ];
    const simulation = graphSimulation(nodes, [{ source: "pinned", target: "free", weight: 1 }]).stop();
    simulation.tick(100);
    expect(nodes[0].x).toBe(300);
    expect(nodes[0].y).toBe(200);
    expect(nodes[1].x).not.toBe(-300);
  });

  it("keeps application islands separated despite cross-application links, with pins respected", () => {
    const nodes: ForceNode[] = Array.from({ length: 40 }, (_, i) => ({
      id: String(i), ...graphSeed(i), application: i < 20 ? "front" : "back",
      group: i < 20 ? "front" : "back", targetX: i < 20 ? -2000 : 2000, targetY: 0,
    }));
    nodes[0].fx = -1800;
    nodes[0].fy = 100;
    const links = Array.from({ length: 20 }, (_, i) => ({ source: String(i), target: String(i + 20), weight: 10 }));
    graphSimulation(nodes, links).stop().tick(200);
    const centre = (group: ForceNode[]) => ({
      x: group.reduce((sum, n) => sum + n.x!, 0) / group.length,
      y: group.reduce((sum, n) => sum + n.y!, 0) / group.length,
    });
    const front = centre(nodes.slice(0, 20)), back = centre(nodes.slice(20));
    const spread = Math.max(...nodes.map((n) => {
      const c = n.application === "front" ? front : back;
      return Math.hypot(n.x! - c.x, n.y! - c.y);
    }));
    expect(Math.hypot(front.x - back.x, front.y - back.y)).toBeGreaterThan(3 * spread);
    expect(front.x).toBeLessThan(-1500);
    expect(back.x).toBeGreaterThan(1500);
    expect(nodes[0].x).toBe(-1800);
    expect(nodes[0].y).toBe(100);
  });
});
