import { graphSimulation } from "./graphforce";
import type { ForceNode, ForceRequest, ForceResult } from "./graphforce";

let simulation: ReturnType<typeof graphSimulation> | undefined;
let nodes: ForceNode[] = [];
let byId = new Map<string, ForceNode>();
let ticks = 0;

function publish(done: boolean) {
  const points = new Float32Array(nodes.length * 2);
  nodes.forEach((node, i) => {
    const { x, y } = node;
    if (x === undefined || y === undefined || !Number.isFinite(x) || !Number.isFinite(y)) {
      throw new Error(`Invalid force position for symbol ${node.id}`);
    }
    points[i * 2] = x;
    points[i * 2 + 1] = y;
  });
  const message: ForceResult = { points, done };
  self.postMessage(message, { transfer: [points.buffer] });
}

self.onmessage = ({ data }: MessageEvent<ForceRequest>) => {
  if (data.kind === "start") {
    simulation?.stop();
    nodes = data.nodes;
    byId = new Map(nodes.map((n) => [n.id, n]));
    ticks = 0;
    simulation = graphSimulation(nodes, data.links)
      .on("tick", () => { if (++ticks % 8 === 0) publish(false); })
      .on("end", () => publish(true));
  } else {
    for (const point of data.nodes) {
      const node = byId.get(point.id);
      if (node) {
        node.x = node.fx = point.x;
        node.y = node.fy = point.y;
      }
    }
    simulation?.alpha(0.25).restart();
    publish(false);
  }
};
