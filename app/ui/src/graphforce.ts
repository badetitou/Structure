import { forceCenter, forceCollide, forceLink, forceManyBody, forceSimulation, forceX, forceY } from "d3-force";
import type { SimulationLinkDatum, SimulationNodeDatum } from "d3-force";

export const FORCE_LINK_LIMIT = 50_000;

export interface ForceNode extends SimulationNodeDatum {
  id: string; radius?: number; targetX?: number; targetY?: number; application?: string; group?: string;
  /** Pulled hard onto its layer row (targetY), only loosely towards targetX. */
  layered?: boolean;
}
export interface ForceLink extends SimulationLinkDatum<ForceNode> { weight: number }
export type ForceRequest =
  | { kind: "start"; nodes: ForceNode[]; links: ForceLink[] }
  | { kind: "pin"; nodes: { id: string; x: number; y: number }[] };
export interface ForceResult { points: Float32Array; done: boolean }

/** d3's many-body force uses a Barnes-Hut quadtree rather than all node pairs. */
export function graphSimulation(nodes: ForceNode[], links: ForceLink[]) {
  const grouped = nodes.some((n) => n.targetX !== undefined);
  const separation = (link: ForceLink) => {
    const a = link.source, b = link.target;
    if (typeof a !== "object" || typeof b !== "object") return 1;
    if (a.application && b.application && a.application !== b.application) return 3;
    return a.group && b.group && a.group !== b.group ? 2 : 1;
  };
  const simulation = forceSimulation(nodes)
    .force("charge", forceManyBody<ForceNode>().strength(-900).theta(0.9))
    .force("link", forceLink<ForceNode, ForceLink>(links).id((n) => n.id)
      .distance((link) => 150 * separation(link))
      .strength((link) => Math.min(0.4, 0.06 + Math.log2(link.weight + 1) * 0.025) / separation(link) ** 2))
    .force("collision", forceCollide<ForceNode>((node) => node.radius ?? 65).iterations(1))
    .alphaDecay(0.035)
    .velocityDecay(0.4);
  return grouped ? simulation
    .force("gravity-x", forceX<ForceNode>((n) => n.targetX ?? 0).strength((n) => n.layered ? (n.group ? 0.1 : 0.015) : 0.06))
    .force("gravity-y", forceY<ForceNode>((n) => n.targetY ?? 0).strength((n) => n.layered ? 0.35 : 0.06))
    : simulation.force("center", forceCenter(0, 0));
}
