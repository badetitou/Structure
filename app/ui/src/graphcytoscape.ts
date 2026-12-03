import type { Core, EdgeSingular, ElementDefinition, StylesheetJson } from "cytoscape";
import type { GraphNode, GraphLevel, GraphPoint } from "./graphlayout";

export const GRAPH_STYLES: StylesheetJson = [
  { selector: "node", style: {
    shape: "rectangle", label: "data(label)",
    width: "data(width)", height: "data(height)",
    "background-color": "data(fill)", "background-opacity": (node) => node.data("opacity"),
    "border-color": "data(border)", "border-width": "data(borderWidth)", "border-style": "solid",
    color: "data(text)", "font-size": 14, "font-family": "system-ui",
    "text-valign": "center", "text-halign": "center", "text-wrap": "ellipsis", "text-max-width": "data(width)",
    "min-zoomed-font-size": 9, "overlay-opacity": 0,
    "background-image": "data(bands)", "background-width": "100%", "background-height": "100%",
  } },
  { selector: "node[?aggregate]", style: { "border-style": "dashed" } },
  { selector: "node:selected", style: {
    "outline-color": "data(text)", "outline-width": "data(outlineWidth)", "outline-offset": "data(outlineWidth)",
  } },
  { selector: "edge", style: {
    width: "data(width)", "line-color": "data(colour)", "target-arrow-color": "data(colour)",
    "target-arrow-shape": "triangle", "curve-style": "straight",
    "line-style": (edge: EdgeSingular) => (edge.data("dashed") ? "dashed" : "solid"),
    opacity: (edge: EdgeSingular) => edge.data("opacity"), "overlay-opacity": 0,
  } },
  { selector: "core", style: {
    "selection-box-color": "#4c8bf5", "selection-box-border-color": "#4c8bf5", "selection-box-opacity": 0.15,
    "selection-box-border-width": 1, "active-bg-color": "#4c8bf5", "active-bg-opacity": 0.1, "active-bg-size": 15,
    "outside-texture-bg-color": "#000000", "outside-texture-bg-opacity": 0,
  } },
];

/** Reconcile rather than replace the instance: Cytoscape owns gestures and element identity. */
export function updateGraph(cy: Core, elements: ElementDefinition[]): void {
  const wanted = new Set(elements.map((e) => e.data.id));
  cy.batch(() => {
    cy.elements().filter((e) => !wanted.has(e.id())).remove();
    for (const definition of elements) {
      const id = definition.data.id;
      if (id === undefined) throw new Error("Graph elements require an id");
      const element = cy.getElementById(id);
      if (element.empty()) cy.add(definition);
      else {
        element.data(definition.data);
        if (definition.position && !element.grabbed()) element.position(definition.position);
        if (definition.selected !== undefined) {
          if (definition.selected) element.select();
          else element.unselect();
        }
      }
    }
  });
}

/** Preserve offscreen leaf selections when Cytoscape selects or unselects collapsed groups. */
export function graphSelectedLeaves(cy: Core, level: GraphLevel, previous: ReadonlySet<string>): Set<string> {
  const next = new Set(previous);
  const selectedRepresentatives = new Set([...previous].map((leaf) => level.cellMap.get(leaf)));
  for (const [leaf, id] of level.cellMap) {
    const node = cy.getElementById(id);
    if (node.empty()) continue;
    if (!node.selected()) next.delete(leaf);
    else if (!selectedRepresentatives.has(id)) next.add(leaf);
  }
  return next;
}

/** A dragged aggregate translates its simulation descendants; finer leaves get their own pins. */
export function graphDragPins(
  basis: GraphLevel, level: GraphLevel, positions: ReadonlyMap<string, GraphPoint>,
  deltas: ReadonlyMap<string, GraphPoint>,
): Map<string, GraphPoint> {
  const pins = new Map<string, GraphPoint>();
  const visit = (node: GraphNode, delta: GraphPoint) => {
    let ancestor = node.parent;
    while (ancestor && !basis.nodes.has(ancestor.id)) ancestor = ancestor.parent;
    if (basis.nodes.has(node.id) || ancestor) {
      const positioned = level.nodes.get(node.id);
      const point = positions.get(node.id) ?? (positioned
        ? { x: positioned.x + positioned.w / 2, y: positioned.y + positioned.h / 2 } : undefined);
      if (point) pins.set(node.id, { x: point.x + delta.x, y: point.y + delta.y });
    } else for (const child of node.children) visit(child, delta);
  };
  for (const [id, delta] of deltas) {
    const node = level.nodes.get(id);
    if (node) visit(node, delta);
  }
  return pins;
}

/** Cytoscape's colour parser needs RGB, while the shared theme uses modern CSS colour spaces. */
export function graphColours(element: HTMLElement): (token: string) => string {
  const styles = getComputedStyle(element);
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 1;
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) throw new Error("Cannot resolve graph theme colours: Canvas 2D is unavailable.");
  const cache = new Map<string, string>();
  return (token) => {
    const existing = cache.get(token);
    if (existing) return existing;
    const css = styles.getPropertyValue(token).trim();
    if (!css || !CSS.supports("color", css)) throw new Error(`Invalid graph theme colour: ${token}`);
    ctx.clearRect(0, 0, 1, 1);
    ctx.fillStyle = css;
    ctx.fillRect(0, 0, 1, 1);
    const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
    const colour = `rgb(${r},${g},${b})`;
    cache.set(token, colour);
    return colour;
  };
}
