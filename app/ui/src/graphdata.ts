import type { Impact, Matrix, SymbolGraph } from "./api";

/** Reuse the LOD hierarchy with one leaf per real symbol, rooted in its matrix cell. */
export function symbolMatrix(matrix: Matrix, graph: SymbolGraph, communities?: Uint32Array): Matrix {
  const layerLabels = new Map(matrix.layers.map((l) => [l.id, l.label]));
  const occupied = new Set(graph.symbols.map((s) => s.cell));
  const edges = graph.edges.flatMap((group) => {
    const from = graph.symbols[group.from]?.id;
    return from === undefined ? [] : group.targets.flatMap(([index, weight]) => {
      const to = graph.symbols[index]?.id;
      return to === undefined ? [] : [{ from, to, weight }];
    });
  });
  const counts = new Map<number, number>();
  if (communities) for (const id of communities) counts.set(id, (counts.get(id) ?? 0) + 1);
  const groupOf = (index: number) => {
    const symbol = graph.symbols[index];
    if (!communities) return symbol.cell;
    const community = communities[index];
    return counts.get(community) === 1 ? `singletons/${symbol.cell}` : `community/${community}`;
  };
  const groups = new Map<string, string>();
  graph.symbols.forEach((s, i) => {
    const key = groupOf(i);
    groups.set(key, key.startsWith("community/") ? `Community ${communities ? communities[i] + 1 : ""}` :
      communities ? `Singleton communities / ${s.cell}` : key);
  });
  return {
    ...matrix,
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

/** On a symbol graph overlays refer to symbol ids, not to the matrix's quotient cells. */
export function symbolImpact(impact: Impact): Impact {
  return { ...impact, changed_cells: impact.changed_symbols, impacted_cells: impact.impacted_symbols };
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
