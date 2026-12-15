import type { Impact, Matrix, SymbolGraph } from "./api";
import { graphApplication, symbolGravityGroups, type GravityGroup } from "./graphgravity";

export type GraphProjection = Matrix & {
  gravityGroups: ReadonlyMap<string, GravityGroup>;
  classMembers: ReadonlyMap<string, readonly string[]>;
};

/** Reuse the expand/collapse hierarchy with one leaf per real symbol, rooted in its matrix cell. */
export function symbolMatrix(matrix: Matrix, graph: SymbolGraph, communities?: Uint32Array): GraphProjection {
  const layerLabels = new Map(matrix.layers.map((l) => [l.id, l.label]));
  const occupied = new Set(graph.symbols.map((s) => s.cell));
  const edges = graph.edges.flatMap((group) => {
    const from = graph.symbols[group.from]?.id;
    return from === undefined ? [] : group.targets.flatMap(([index, weight]) => {
      const to = graph.symbols[index]?.id;
      return to === undefined ? [] : [{ from, to, weight }];
    });
  });
  const gravityGroups = symbolGravityGroups(matrix, graph, communities);
  const classes = new Set(graph.symbols
    .filter((symbol) => symbol.kind === "class" || symbol.kind === "interface" || symbol.kind === "enum")
    .map((symbol) => symbol.id));
  const classMembers = new Map<string, string[]>();
  for (const symbol of graph.symbols) {
    if (symbol.kind !== "method" && symbol.kind !== "constructor" && symbol.kind !== "field") continue;
    const hash = symbol.id.lastIndexOf("#");
    const javaClass = hash < 0 ? "" : symbol.id.slice(0, hash);
    const memberDot = symbol.id.indexOf(".", hash + 1);
    const typeScriptClass = memberDot < 0 ? "" : symbol.id.slice(0, memberDot);
    const owner = classes.has(javaClass) ? javaClass : classes.has(typeScriptClass) ? typeScriptClass : null;
    if (owner) classMembers.set(owner, [...(classMembers.get(owner) ?? []), symbol.id]);
  }
  const groupOf = (index: number) => {
    const symbol = graph.symbols[index];
    if (!communities) return symbol.cell;
    const group = gravityGroups.get(symbol.id)!;
    return matrix.projects && matrix.projects.length > 1
      ? JSON.stringify([group.application, group.community]) : group.community!;
  };
  const groups = new Map<string, string>();
  graph.symbols.forEach((s, i) => {
    const key = groupOf(i);
    const group = gravityGroups.get(s.id)!;
    const label = group.community?.startsWith("community/") ? `Community ${communities ? communities[i] + 1 : ""}` :
      communities ? `Singleton communities / ${s.cell}` : key;
    groups.set(key, matrix.projects && matrix.projects.length > 1 ? `${group.application} / ${label}` : label);
  });
  return {
    ...matrix,
    gravityGroups,
    classMembers,
    layers: communities ? [...groups].map(([id, label], order) => ({ id, label, order })) :
      matrix.cells.filter((c) => occupied.has(c.id)).map((cell, order) => ({
      id: cell.id,
      label: `${layerLabels.get(cell.layer) ?? cell.layer} / ${cell.domain}`,
      order,
    })),
    domains: graph.symbols.map((s) => s.name),
    cells: graph.symbols.map((s, i) => ({ id: s.id, layer: groupOf(i), domain: s.name, size: 1 })),
    edges, httpEdges: [], rpcEdges: [],
  };
}

/** Keep application boundaries in the fallback cell graph's group hierarchy too. */
export function cellGraphMatrix(matrix: Matrix): GraphProjection {
  const gravityGroups = new Map(matrix.cells.map((c) => [c.id, {
    application: graphApplication(matrix, c.domain), community: null,
  }]));
  if (!matrix.projects || matrix.projects.length <= 1) return { ...matrix, gravityGroups, classMembers: new Map() };
  const layers = new Map<string, string>();
  const names = new Map(matrix.layers.map((l) => [l.id, l.label]));
  const cells = matrix.cells.map((c) => {
    const application = gravityGroups.get(c.id)!.application;
    const layer = JSON.stringify([application, c.layer]);
    layers.set(layer, `${application} / ${names.get(c.layer) ?? c.layer}`);
    return { ...c, layer };
  });
  return {
    ...matrix, gravityGroups, cells, layers: [...layers].map(([id, label], order) => ({ id, label, order })),
    classMembers: new Map(),
  };
}

/** On a symbol graph overlays refer to symbol ids, not to the matrix's quotient cells. */
export function symbolImpact(impact: Impact): Impact {
  return {
    ...impact,
    changed_cells: impact.changed_symbols,
    impacted_cells: impact.impacted_symbols,
    ...(impact.refactored_cells && { refactored_cells: [] }),
  };
}

/** Use the existing categorical palette, indexed by both matrix coordinates. */
export function matrixColours(matrix: Matrix) {
  const domains = new Map(matrix.domains.map((d, i) => [d, i]));
  const layers = new Map(matrix.layers.map((l, i) => [l.id, i]));
  return new Map(matrix.cells.map((cell) => [cell.id, {
    token: `--lane-${((domains.get(cell.domain) ?? 0) + 3 * (layers.get(cell.layer) ?? 0)) % 8}`,
    strength: 1,
  }]));
}
