import { forceCenter, forceCollide, forceLink, forceManyBody, forceSimulation } from "d3-force";
import type { SimulationLinkDatum, SimulationNodeDatum } from "d3-force";

export const FORCE_LINK_LIMIT = 50_000;

export interface ForceNode extends SimulationNodeDatum { id: string; radius?: number }
export interface ForceLink extends SimulationLinkDatum<ForceNode> { weight: number }
export type ForceRequest =
  | { kind: "start"; nodes: ForceNode[]; links: ForceLink[] }
  | { kind: "pin"; nodes: { id: string; x: number; y: number }[] };
export interface ForceResult { points: Float32Array; done: boolean }

/** d3's many-body force uses a Barnes-Hut quadtree rather than all node pairs. */
export function graphSimulation(nodes: ForceNode[], links: ForceLink[]) {
  return forceSimulation(nodes)
    .force("charge", forceManyBody<ForceNode>().strength(-900).theta(0.9))
    .force("link", forceLink<ForceNode, ForceLink>(links).id((n) => n.id)
      .distance(150).strength((link) => Math.min(0.4, 0.06 + Math.log2(link.weight + 1) * 0.025)))
    .force("collision", forceCollide<ForceNode>((node) => node.radius ?? 65).iterations(1))
    .force("center", forceCenter(0, 0))
    .alphaDecay(0.035)
    .velocityDecay(0.4);
}
