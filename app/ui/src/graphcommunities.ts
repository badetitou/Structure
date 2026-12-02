import { DirectedGraph } from "graphology";
import louvain from "graphology-communities-louvain";
import type { EdgeGroup } from "./api";

export interface CommunityRequest { count: number; edges: EdgeGroup[] }
export interface CommunityResult { membership: Uint32Array; count: number }

/** Weighted directed Louvain; deterministic traversal keeps community labels reproducible. */
export function detectCommunities(input: CommunityRequest): CommunityResult {
  const graph = new DirectedGraph({ allowSelfLoops: false });
  for (let i = 0; i < input.count; i++) graph.addNode(String(i));
  for (const group of input.edges) for (const [to, weight] of group.targets) {
    if (group.from === to) continue;
    const from = String(group.from);
    const target = String(to);
    if (graph.hasDirectedEdge(from, target)) {
      graph.updateDirectedEdgeAttribute(from, target, "weight", (old: number) => old + weight);
    } else graph.addDirectedEdge(from, target, { weight });
  }
  const communities = louvain(graph, { randomWalk: false, fastLocalMoves: true });
  const membership = new Uint32Array(input.count);
  const labels = new Map<number, number>();
  for (let i = 0; i < input.count; i++) {
    const community = communities[String(i)];
    let label = labels.get(community);
    if (label === undefined) {
      label = labels.size;
      labels.set(community, label);
    }
    membership[i] = label;
  }
  return { membership, count: labels.size };
}
