<script lang="ts">
  import { onMount, untrack } from "svelte";
  import cytoscape from "cytoscape";
  import type { Core, ElementDefinition } from "cytoscape";
  import { Button } from "$lib/components/ui/button";
  import { Toggle } from "$lib/components/ui/toggle";
  import type { Matrix, SymbolGraph } from "../../api";
  import { aggregateImpact, flatColumns, type ViewCell, type ViewMatrix } from "../../domaintree";
  import { edgeKind, graphCellPaint } from "../../cellstate";
  import { adjacency, reach, visibleEdges } from "../../graph";
  import { cellGraphMatrix, matrixColours, symbolImpact, symbolMatrix } from "../../graphdata";
  import { GRAVITY_MODES, graphGravity, type GravityMode } from "../../graphgravity";
  import type { CommunityResult } from "../../graphcommunities";
  import { FORCE_LINK_LIMIT, type ForceRequest, type ForceResult } from "../../graphforce";
  import { GRAPH_STYLES, graphColours, graphDragPins, graphSelectedLeaves, updateGraph } from "../../graphcytoscape";
  import {
    graphBounds, graphBudgetDepth, graphCollapseTarget, graphDefaultExpanded, graphFrame, graphInitialExpanded,
    graphLayout, graphLevel, graphReachAnchor,
    graphSeed, graphSelection, positionGraph, type GraphNode, type GraphPoint,
  } from "../../graphlayout";
  import { hitOpacity, hitsTitle, overlayViews } from "../../multioverlay";
  import { fit, resize, type ViewBox } from "../../viewport";
  import { getViewContext } from "../../workspace/context";

  let { matrix }: { matrix: Matrix } = $props();
  const helpId = $props.id();
  const { lens, overlays, selection, actions, displays, capabilities } = getViewContext();
  let container: HTMLDivElement;
  let renderer = $state.raw<Core | null>(null);
  let rendererError = $state("");
  let syncing = false;
  let gesture = $state(false);
  let width = $state(1);
  let height = $state(1);
  let limit = $state<number | null>(2000);
  let impactOnly = $state(false);
  let layoutMode = $state<GravityMode>("free");
  let retry = $state(0);
  let loaded = $state.raw<{ matrix: Matrix; graph: SymbolGraph } | null>(null);
  let loadError = $state("");
  let loading = $state(false);
  let forceError = $state("");
  let communityError = $state("");
  let communityBusy = $state(false);
  let communities = $state.raw<{ graph: SymbolGraph; result: CommunityResult } | null>(null);
  let running = $state(false);
  let reset = $state(0);
  let hover = $state<string | null>(null);
  let focusedId = $state<string | null>(null);
  let colourPin = $state.raw<{ layout: ReturnType<typeof graphLayout>; cell: string } | null>(null);
  let picked = $state<string | null>(null);
  let nodeSelection = $state.raw<{
    layout: ReturnType<typeof graphLayout>; ids: ReadonlySet<string>; shared: ViewCell | null;
  } | null>(null);
  let theme = $state(0);
  let camera = $state.raw<{ layout: ReturnType<typeof graphLayout>; box: ViewBox; fitWidth: number } | null>(null);
  let coordinates = $state.raw<{ basis: ReturnType<typeof graphLevel>; points: Map<string, GraphPoint> } | null>(null);
  let pinned = $state.raw<{ layout: ReturnType<typeof graphLayout>; points: Map<string, GraphPoint> } | null>(null);
  let expansion = $state.raw<{ layout: ReturnType<typeof graphLayout>; ids: ReadonlySet<string> } | null>(null);
  let worker: Worker | null = null;
  const raw = $derived(loaded?.matrix === matrix ? loaded.graph : null);
  const partition = $derived(communities?.graph === raw ? communities.result.membership : undefined);
  const source = $derived(raw ? symbolMatrix(matrix, raw, partition) : cellGraphMatrix(matrix));
  const layout = $derived(graphLayout(source, source.classMembers));
  const edges = $derived(visibleEdges(source.edges, source.httpEdges, lens.display.showHttp, source.rpcEdges, lens.display.showRpc));
  const basisDepth = $derived(graphBudgetDepth(layout, Math.min(limit ?? 2000, 10_000)));
  const basisExpanded = $derived(graphInitialExpanded(layout, basisDepth));
  const defaultExpanded = $derived(raw ? graphDefaultExpanded(layout) : basisExpanded);
  const expanded = $derived(expansion?.layout === layout ? expansion.ids : defaultExpanded);
  const basis = $derived(graphLevel(layout, basisExpanded, edges));
  const seeds = $derived(new Map([...basis.nodes.keys()].map((id, i) => [id, graphSeed(i)])));
  const points = $derived.by(() => {
    const points = new Map(coordinates?.basis === basis ? coordinates.points : seeds);
    if (pinned?.layout === layout) for (const [id, point] of pinned.points) points.set(id, point);
    return points;
  });
  const positionedBasis = $derived(positionGraph(layout, basis, basis, points));
  const bounds = $derived(graphBounds(positionedBasis.nodes.values()));
  const fitted = $derived.by(() => {
    const b = fit(bounds.w, bounds.h, width, height);
    return { ...b, x: b.x + bounds.x, y: b.y + bounds.y };
  });
  const box = $derived(camera?.layout === layout ? camera.box : fitted);
  const level0 = $derived(graphLevel(layout, expanded, edges));
  const level = $derived(positionGraph(layout, basis, level0, points));
  const frame = $derived(graphFrame(layout, level, box));
  const adj = $derived(adjacency([...level0.outgoing.values()].flat()));
  const pinnedColourCell = $derived(colourPin?.layout === layout ? colourPin.cell : null);
  const reachAnchor = $derived(graphReachAnchor(level0, hover, pinnedColourCell));
  const hoverReach = $derived(!impactOnly && reachAnchor
    ? { id: reachAnchor, fwd: reach(reachAnchor, adj, "forward"), bwd: reach(reachAnchor, adj, "backward") } : null);
  const focused = $derived(frame.nodes.find((n) => n.id === hover));
  const actionNode = $derived(frame.nodes.find((n) => n.id === focusedId) ?? focused);
  const collapseTarget = $derived(graphCollapseTarget(actionNode, expanded));
  const symbols = $derived(new Map((raw?.symbols ?? []).map((s) => [s.id, s])));
  const hoveredSymbol = $derived(focused?.cell ? symbols.get(focused.cell.id) : undefined);
  const focusedTitle = $derived(hoveredSymbol
    ? `${hoveredSymbol.name} (${hoveredSymbol.kind})\n${hoveredSymbol.file}:${hoveredSymbol.line}\nMatrix cell: ${hoveredSymbol.cell}`
    : focused ? `${focused.label}: ${focused.count} symbols` : "");
  const pickedSymbol = $derived(picked ? symbols.get(picked) : undefined);
  const colours = $derived(matrixColours(matrix));
  const singleImpact = $derived(aggregateImpact(
    overlays.current && raw ? symbolImpact(overlays.current) : overlays.current, level.cellMap,
  ));
  const multiImpact = $derived(overlays.multi ? overlayViews(
    overlays.selectedOverlays.map((o) => raw ? { ...o, impact: symbolImpact(o.impact) } : o), level.cellMap,
  ) : null);
  const chosen = $derived(nodeSelection?.layout === layout && nodeSelection.shared === selection.selected
    && selection.lens === lens.id ? nodeSelection.ids : null);
  const selected = $derived.by(() => {
    if (selection.lens !== lens.id) return new Set<string>();
    const members = new Set(selection.selected?.members ?? []);
    const ids = chosen ? [...chosen] : raw ? raw.symbols.filter((s) => members.has(s.cell)).map((s) => s.id) : [...members];
    return new Set(ids.flatMap((id) => {
      const mapped = level.cellMap.get(id);
      return mapped ? [mapped] : [];
    }));
  });
  const view = $derived<ViewMatrix>({
    columns: flatColumns(matrix.domains),
    cells: matrix.cells.map((c) => ({ ...c, label: c.domain, members: [c.id] })),
    edges: matrix.edges, httpEdges: matrix.httpEdges, rpcEdges: matrix.rpcEdges,
    cellMap: new Map(matrix.cells.map((c) => [c.id, c.id])),
  });
  const pinCount = $derived(pinned?.layout === layout ? pinned.points.size : 0);
  const forceEdges = $derived([...basis.outgoing.values()].flat());
  const applicationCount = $derived(new Set([...source.gravityGroups.values()].map((g) => g.application)).size);

  $effect(() => {
    const graph = raw;
    if (!graph) return;
    communityBusy = true;
    communityError = "";
    if (typeof Worker === "undefined") {
      communityError = "This browser does not support background community detection.";
      communityBusy = false;
      return;
    }
    let w: Worker;
    try {
      w = new Worker(new URL("../../graphcommunities.worker.ts", import.meta.url), { type: "module" });
    } catch (error) {
      if (!(error instanceof DOMException)) throw error;
      communityError = `Cannot start community detection: ${error.message}`;
      communityBusy = false;
      return;
    }
    w.onmessage = ({ data }: MessageEvent<CommunityResult>) => {
      communities = { graph, result: data };
      communityBusy = false;
    };
    w.onerror = (error) => {
      communityError = `Community detection failed: ${error.message}`;
      communityBusy = false;
    };
    w.postMessage({ count: graph.symbols.length, edges: graph.edges });
    return () => w.terminate();
  });
  $effect(() => {
    const current = matrix;
    const count = limit;
    void retry;
    if (!capabilities.symbolGraph || lens.matrix !== current) return;
    let active = true;
    loading = true;
    loadError = "";
    actions.symbolGraph(count).then((graph) => {
      if (!active) return;
      const cells = new Set(current.cells.map((c) => c.id));
      if (graph.symbols.some((s) => !cells.has(s.cell))) {
        throw new Error("The symbol graph does not match this matrix. This browser sample may not include symbol data for the selected project.");
      }
      loaded = { matrix: current, graph };
    }).catch((error: unknown) => {
      if (active) loadError = `Cannot load symbol graph: ${String(error)}`;
    }).finally(() => { if (active) loading = false; });
    return () => { active = false; };
  });
  $effect(() => {
    actions.publishView(view);
    return () => actions.publishView(null);
  });
  $effect(() => {
    const cells = view.cells;
    void displays.activeId;
    untrack(() => actions.syncSelection(cells));
  });
  $effect(() => {
    const current = basis;
    if (raw && !partition && !communityError) { running = false; return; }
    const initial = seeds;
    const targets = graphGravity(layoutMode, source.gravityGroups, current);
    const links = forceEdges.slice(0, FORCE_LINK_LIMIT).map((e) => ({ source: e.from, target: e.to, weight: e.weight }));
    void reset;
    // Pins persist through zoom, but belong to this dataset and simulation frontier.
    const pins = untrack(() => pinned?.layout === layout ? pinned.points : new Map<string, GraphPoint>());
    const nodes = [...current.nodes.keys()].map((id) => {
      const p = pins.get(id) ?? initial.get(id) ?? { x: 0, y: 0 };
      const target = targets.get(id);
      return {
        id, ...p, radius: Math.max(65, Math.sqrt(current.nodes.get(id)?.count ?? 1) * 24),
        ...(target ? { targetX: target.x, targetY: target.y, application: target.application, group: target.group } : {}),
        ...(pins.has(id) ? { fx: p.x, fy: p.y } : {}),
      };
    });
    if (!nodes.length) {
      running = false;
      return;
    }
    if (typeof Worker === "undefined") {
      forceError = "This browser does not support background workers for the force layout.";
      running = false;
      return;
    }
    let w: Worker;
    try {
      w = new Worker(new URL("../../graphforce.worker.ts", import.meta.url), { type: "module" });
    } catch (error) {
      if (!(error instanceof DOMException)) throw error;
      forceError = `Cannot start force layout: ${error.message}`;
      running = false;
      return;
    }
    worker = w;
    running = true;
    forceError = "";
    w.onmessage = ({ data }: MessageEvent<ForceResult>) => {
      coordinates = { basis: current, points: new Map(nodes.map((n, i) => [
        n.id, { x: data.points[i * 2], y: data.points[i * 2 + 1] },
      ])) };
      running = !data.done;
    };
    w.onerror = (error) => {
      forceError = `Force layout failed: ${error.message}`;
      running = false;
    };
    w.postMessage({ kind: "start", nodes, links } satisfies ForceRequest);
    return () => {
      w.terminate();
      if (worker === w) worker = null;
    };
  });

  function move(next: ViewBox) {
    camera = { layout, box: next, fitWidth: camera?.layout === layout ? camera.fitWidth : fitted.w };
  }
  function zoom(factor: number) {
    renderer?.zoom({ level: renderer.zoom() * factor, renderedPosition: { x: width / 2, y: height / 2 } });
  }
  export function zoomIn() { zoom(1.5); }
  export function zoomOut() { zoom(1 / 1.5); }
  export function fitView() { camera = null; }
  function resetLayout() {
    pinned = null;
    colourPin = null;
    coordinates = null;
    camera = null;
    reset++;
  }
  function activate(node: GraphNode | undefined, additive = false) {
    if (!node && additive) return;
    const ids = graphSelection(chosen ?? new Set<string>(), node, additive);
    const anchor = node?.cell && ids.has(node.cell.id) ? node.cell.id : ids.values().next().value;
    selectNodes(ids, anchor);
  }
  function selectNodes(ids: ReadonlySet<string>, anchor = ids.values().next().value) {
    const symbol = anchor === undefined ? undefined : symbols.get(anchor);
    picked = symbol?.id ?? null;
    const cell = matrix.cells.find((c) => c.id === (symbol?.cell ?? anchor));
    actions.selectCell(cell ? { ...cell, label: cell.domain, members: [cell.id] } : null);
    nodeSelection = { layout, ids, shared: selection.selected };
  }
  function expandGroup(node: GraphNode | undefined) {
    if (!node || node.cell || expanded.has(node.id)) return;
    expansion = { layout, ids: new Set(expanded).add(node.id) };
    hover = focusedId = node.children[0]?.id ?? null;
  }
  function collapseGroup() {
    if (!collapseTarget) return;
    const ids = new Set(expanded);
    ids.delete(collapseTarget);
    expansion = { layout, ids };
    hover = focusedId = collapseTarget;
  }
  function toggleColourPin(node: GraphNode | undefined) {
    if (!node?.cell) return;
    colourPin = pinnedColourCell === node.cell.id ? null : { layout, cell: node.cell.id };
  }

  onMount(() => {
    let cy: Core;
    try {
      cy = cytoscape({
        container, elements: [], style: GRAPH_STYLES,
        layout: { name: "preset", fit: false },
        boxSelectionEnabled: true, selectionType: "single",
        minZoom: 1e-8, maxZoom: 1e8,
      });
    } catch (error) {
      rendererError = `Cannot start Cytoscape: ${String(error)}`;
      return;
    }
    renderer = cy;
    let disposed = false;
    let pendingSelection = false;
    let replaceSelection = false;
    let previousTap: string | null = null;
    let doubleTapNode: string | null = null;
    let anchor: string | undefined;
    let dragged = false;
    let dragPoints: ReadonlyMap<string, GraphPoint> = new Map();
    let dragLevel = level;
    const starts = new Map<string, GraphPoint>();
    const syncSelection = () => {
      if (syncing || pendingSelection) return;
      pendingSelection = true;
      queueMicrotask(() => {
        pendingSelection = false;
        if (disposed) return;
        const ids = graphSelectedLeaves(cy, level0, replaceSelection ? new Set() : chosen ?? new Set());
        selectNodes(ids, anchor && ids.has(anchor) ? anchor : undefined);
        replaceSelection = false;
        anchor = undefined;
      });
    };
    cy.on("tap", (event) => {
      const original: MouseEvent | TouchEvent | undefined = event.originalEvent;
      const additive = original && (original.shiftKey || original.ctrlKey || original.metaKey || original.altKey);
      const tapped = event.target === cy ? null : event.target.id();
      doubleTapNode = !additive && tapped === previousTap ? tapped : null;
      previousTap = tapped;
      focusedId = tapped;
      replaceSelection = !additive;
      anchor = event.target === cy ? undefined : level.nodes.get(event.target.id())?.cell?.id;
      syncSelection();
    });
    cy.on("select unselect", "node", syncSelection);
    cy.on("tapstart", () => container.focus({ preventScroll: true }));
    cy.on("mouseover", "node", (event) => { hover = focusedId = event.target.id(); });
    cy.on("mouseout", "node", () => { hover = null; });
    cy.on("dbltap", "node", (event) => {
      if (doubleTapNode !== event.target.id()) return;
      const node = level.nodes.get(event.target.id());
      if (node?.cell) toggleColourPin(node);
      else expandGroup(node);
    });
    cy.on("viewport", () => {
      if (syncing) return;
      const zoom = cy.zoom(), pan = cy.pan();
      move({ x: -pan.x / zoom, y: -pan.y / zoom, w: width / zoom, h: height / zoom });
    });
    cy.on("grabon", () => {
      move(box);
      gesture = true;
      dragged = false;
      const displayed = new Map(points);
      cy.nodes().forEach((node) => {
        if (basis.nodes.has(node.id())) displayed.set(node.id(), { ...node.position() });
      });
      dragPoints = displayed;
      dragLevel = level;
      starts.clear();
    });
    cy.on("grab", "node", (event) => { starts.set(event.target.id(), { ...event.target.position() }); });
    cy.on("drag", () => { dragged = true; });
    cy.on("freeon", () => {
      if (dragged) {
        const deltas = new Map<string, GraphPoint>();
        for (const [id, start] of starts) {
          const point = cy.getElementById(id).position();
          deltas.set(id, { x: point.x - start.x, y: point.y - start.y });
        }
        const moved = graphDragPins(basis, dragLevel, dragPoints, deltas);
        const pins = new Map(pinned?.layout === layout ? pinned.points : []);
        for (const [id, point] of moved) pins.set(id, point);
        pinned = { layout, points: pins };
        const simulated = [...moved].filter(([id]) => basis.nodes.has(id)).map(([id, point]) => ({ id, ...point }));
        if (simulated.length) worker?.postMessage({ kind: "pin", nodes: simulated } satisfies ForceRequest);
      }
      starts.clear();
      gesture = false;
    });
    cy.on("boxstart", () => { move(box); gesture = true; });
    cy.on("boxend", () => {
      queueMicrotask(() => {
        if (disposed) return;
        syncSelection();
        gesture = false;
      });
    });
    const observer = new ResizeObserver(([entry]) => {
      const oldWidth = width;
      width = Math.max(1, entry.contentRect.width);
      height = Math.max(1, entry.contentRect.height);
      if (camera?.layout === layout) move(resize(camera.box, oldWidth, width, height));
      cy.resize();
    });
    observer.observe(container);
    const themes = new MutationObserver(() => theme++);
    themes.observe(document.documentElement, { attributes: true, attributeFilter: ["class", "style"] });
    return () => {
      disposed = true;
      observer.disconnect();
      themes.disconnect();
      cy.destroy();
      renderer = null;
    };
  });

  const palette = $derived.by(() => {
    void theme;
    if (!renderer) return { rgb: null, error: "" };
    try { return { rgb: graphColours(container), error: "" }; }
    catch (error) { return { rgb: null, error: `Graph theme failed: ${String(error)}` }; }
  });

  $effect(() => {
    const cy = renderer, rgb = palette.rgb;
    if (!cy || !rgb || gesture) return;
    const data = { frame, box, width, selected, hover, picked, singleImpact, multiImpact, colours, raw, hoverReach, impactOnly, fitted };
    const request = requestAnimationFrame(() => {
      try {
        const impact = data.multiImpact?.union ?? data.singleImpact;
        const elements: ElementDefinition[] = data.frame.nodes.map((node) => {
          const cellId = data.raw && node.cell ? symbols.get(node.cell.id)?.cell : data.raw ? undefined : node.cell?.id;
          const paint = cellId ? data.colours.get(cellId) : undefined;
          const changed = impact.changed.has(node.id);
          const impacted = impact.impacted.has(node.id);
          const statePaint = graphCellPaint(node.id, `var(${paint?.token ?? "--band-fill"})`,
            data.hoverReach, data.impactOnly ? impact : null);
          const stateToken = statePaint.fill.match(/^var\((--[^)]+)\)$/)?.[1];
          const hits = data.multiImpact?.hits.get(node.id);
          const bands = !data.impactOnly && hits?.length ? hits.slice(0, 3).map((hit, i) =>
            `<rect x="${i * 120 / Math.min(3, hits.length)}" width="${120 / Math.min(3, hits.length)}" height="4" fill="${rgb(hits.length > 3 ? "--overlay-multiple" : hit.colour)}" opacity="${hitOpacity(hit)}"/>`).join("") : "";
          const highlight = node.cell?.id === data.picked || data.selected.has(node.id) || data.hover === node.id;
          return {
            group: "nodes", data: {
              id: node.id, label: node.cell?.label ?? `+ ${node.label} (${node.count})`,
              width: Math.max(8, Math.min(180, node.w * data.width / data.box.w * 0.85)) * data.box.w / data.width,
              height: Math.max(8, Math.min(60, node.h * data.width / data.box.w * 0.85)) * data.box.w / data.width,
              fill: rgb(stateToken ?? paint?.token ?? "--band-fill"), opacity: statePaint.opacity,
              border: rgb(changed ? "--changed" : impacted ? "--edge-impact" : highlight ? "--foreground" : "--band-stroke"),
              borderWidth: (highlight || changed ? 2.5 : 0.7) * data.box.w / data.width, aggregate: !node.cell,
              outlineWidth: 3 * data.box.w / data.width,
              text: rgb("--foreground"),
              bands: bands ? `data:image/svg+xml;utf8,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="120" height="40">${bands}</svg>`)}` : "none",
            },
            position: { x: node.x + node.w / 2, y: node.y + node.h / 2 },
            selected: data.selected.has(node.id),
          };
        });
        for (const edge of data.frame.edges) {
          const kind = edgeKind(edge.from, edge.to, data.hoverReach, data.impactOnly ? impact : null);
          elements.push({ group: "edges", selectable: false, data: {
            id: `edge/${JSON.stringify([edge.from, edge.to])}`, source: edge.from, target: edge.to,
            colour: rgb(kind === "fwd" ? "--fwd" : kind === "bwd" ? "--bwd" : kind === "imp" ? "--edge-impact" : "--edge"),
            opacity: (data.hoverReach || data.impactOnly) && kind === "def" ? 0.06 : 0.6,
            width: Math.min(2.5, 0.5 + Math.log2(edge.weight + 1) / 4) * data.box.w / data.width,
          } });
        }
        syncing = true;
        updateGraph(cy, elements);
        cy.minZoom(data.width / data.fitted.w * 0.1);
        const zoom = data.width / data.box.w;
        const pan = { x: -data.box.x * zoom, y: -data.box.y * zoom };
        const currentPan = cy.pan();
        if (Math.abs(cy.zoom() - zoom) > zoom * 1e-10
          || Math.abs(currentPan.x - pan.x) > 1e-6 || Math.abs(currentPan.y - pan.y) > 1e-6) {
          cy.viewport({ zoom, pan });
        }
        rendererError = "";
      } catch (error) { rendererError = `Graph rendering failed: ${String(error)}`; }
      finally { syncing = false; }
    });
    return () => cancelAnimationFrame(request);
  });
  function keydown(event: KeyboardEvent) {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const keys = ["ArrowRight", "ArrowDown", "ArrowLeft", "ArrowUp"];
    if (keys.includes(event.key)) {
      const direction = keys.indexOf(event.key) < 2 ? 1 : -1;
      const at = frame.nodes.findIndex((n) => n.id === hover);
      hover = focusedId = frame.nodes[(at + direction + frame.nodes.length) % frame.nodes.length]?.id ?? null;
    } else if (event.key === "Enter") activate(actionNode, event.shiftKey);
    else if (event.key === "p") toggleColourPin(actionNode);
    else if (event.key === " ") expandGroup(actionNode);
    else if (event.key === "Backspace") collapseGroup();
    else if (event.key === "+" || event.key === "=") zoomIn();
    else if (event.key === "-") zoomOut();
    else if (event.key === "0") fitView();
    else if (event.key === "Escape") {
      colourPin = null; picked = null; nodeSelection = null; actions.selectCell(null);
      renderer?.nodes().unselect();
    }
    else if (["w", "a", "s", "d"].includes(event.key)) {
      renderer?.panBy({ x: event.key === "a" ? 80 : event.key === "d" ? -80 : 0,
        y: event.key === "w" ? 80 : event.key === "s" ? -80 : 0 });
    } else return;
    event.preventDefault();
  }
</script>

<div class="relative flex min-h-0 min-w-0 flex-1 flex-col">
  <div class="z-10 flex flex-none flex-wrap items-center gap-2 border-b bg-card px-2 py-1 text-xs">
    <label class="flex items-center gap-1">
      Layout
      <select aria-label="Graph layout" bind:value={layoutMode}
        title="Choose one gravity centre, community islands, application islands, or both"
        class="rounded border bg-background px-1 py-0.5"
        onchange={() => { pinned = null; coordinates = null; camera = null; }}
      >
        {#each GRAVITY_MODES as mode}
          <option value={mode.id} disabled={(mode.id === "communities" || mode.id === "nested") && !partition}>
            {mode.label}
          </option>
        {/each}
      </select>
    </label>
    <label class="flex items-center gap-1">
      Symbols
      <select aria-label="Graph symbol limit" bind:value={limit} class="rounded border bg-background px-1 py-0.5">
        <option value={500}>500</option>
        <option value={2000}>2,000</option>
        <option value={5000}>5,000</option>
        <option value={10000}>10,000</option>
        <option value={null}>All symbols</option>
      </select>
    </label>
    <Button size="sm" variant="outline" class="h-6 px-2 text-xs" onclick={resetLayout}>Reset layout</Button>
    <Button size="sm" variant="outline" class="h-6 px-2 text-xs"
      disabled={!actionNode || !!actionNode.cell || expanded.has(actionNode?.id ?? "")}
      onclick={() => expandGroup(actionNode)}>Expand</Button>
    <Button size="sm" variant="outline" class="h-6 px-2 text-xs"
      disabled={!collapseTarget} onclick={collapseGroup}>Collapse class</Button>
    <Toggle
      variant="outline"
      size="sm"
      class="h-6 px-2 text-xs"
      aria-label="Show impact distances only"
      title="Hide category colours and show only changed symbols and impact distances"
      pressed={impactOnly}
      disabled={!overlays.current && !overlays.multi && !impactOnly}
      onPressedChange={(on) => { impactOnly = on; }}
    >Impact distances</Toggle>
    {#if pinnedColourCell !== null}
      <Button size="sm" variant="outline" class="h-6 px-2 text-xs"
        title="Release pinned reach colours (Escape)"
        onclick={() => { colourPin = null; }}>Unpin colours</Button>
    {/if}
    <span class="text-muted-foreground" role="status">{loading ? "Loading symbols..." : communityBusy ? "Detecting communities..." : running ? "Arranging..." : "Force layout"}{pinCount ? ` / ${pinCount} pinned` : ""}</span>
  </div>
  <div class="relative min-h-0 min-w-0 flex-1">
    <!-- Cytoscape is a keyboard-operated application, not a document element. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      bind:this={container}
      class="absolute inset-0 h-full w-full touch-none outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      aria-label="Code dependency graph"
      aria-describedby={helpId}
      role="application"
      tabindex="0"
      title={focused ? hitsTitle(focusedTitle,
        multiImpact?.hits.get(focused.id)) : "Drag nodes to pin; drag background to pan; scroll to zoom"}
      onpointerleave={() => { hover = null; }}
      onkeydown={keydown}
    ></div>
    {#if pickedSymbol && (chosen?.size ?? 0) <= 1}
      <div class="pointer-events-none absolute top-2 right-2 max-w-[85%] rounded border bg-card/95 px-2 py-1 text-xs">
        <strong>{pickedSymbol.name}</strong> · {pickedSymbol.kind}
        <div class="break-all text-muted-foreground">{pickedSymbol.file}:{pickedSymbol.line}</div>
        <div>{matrix.cells.find((c) => c.id === pickedSymbol.cell)?.layer} / {matrix.cells.find((c) => c.id === pickedSymbol.cell)?.domain}</div>
      </div>
    {/if}
    <div class="pointer-events-none absolute bottom-2 left-2 max-w-[95%] rounded border bg-card/95 px-2 py-1 text-xs text-muted-foreground">
      <div>{frame.nodes.length} nodes / {raw?.total_symbols ?? matrix.cells.length} {raw ? "symbols" : "cells"} · {frame.edges.length} directed links</div>
      <div>Drag node to pin · drag background to pan · scroll to zoom</div>
      <div>Shift-click to toggle · Shift-drag to box-select · drag selected nodes to move them</div>
      {#if chosen?.size}<div role="status">{chosen.size} {raw ? "symbol" : "cell"}{chosen.size === 1 ? "" : "s"} selected · Escape clears selection</div>{/if}
      <div>Classes start collapsed. Double-click or press Space to show their methods and fields; Backspace collapses the class again</div>
      <div>Double-click a symbol to {pinnedColourCell !== null ? "change or release colour pin" : "pin reach colours"}</div>
      <div>{impactOnly ? "Colour: changed symbols / impact distance (1-5+)" : "Colour: matrix cell · existing category palette"}</div>
      <div>Layout: {GRAVITY_MODES.find((m) => m.id === layoutMode)?.label} · {applicationCount} application{applicationCount === 1 ? "" : "s"}</div>
      {#if communities?.graph === raw}<div>{communities.result.count} Louvain communities · expand groups to inspect symbols</div>{/if}
      {#if raw && (raw.total_symbols > raw.symbols.length || raw.total_edges > raw.edges.reduce((n, e) => n + e.targets.length, 0))}
        <div>Loaded {raw.symbols.length}/{raw.total_symbols} symbols; {raw.edges.reduce((n, e) => n + e.targets.length, 0)}/{raw.total_edges} dependencies. Raise the symbol limit for more detail.</div>
      {/if}
      {#if frame.omittedNodes || frame.omittedEdges || forceEdges.length > FORCE_LINK_LIMIT}
        <div>Rendering limit: {frame.omittedNodes} nodes, {frame.omittedEdges} visible links omitted; simulation uses at most {FORCE_LINK_LIMIT.toLocaleString()} links.</div>
      {/if}
      {#if !capabilities.symbolGraph}<div>This backend exposes matrix cells only, not symbol dependencies.</div>{/if}
      {#if source.cells.length === 0 && !loading}<div>No symbols in this analysis.</div>{/if}
    </div>
    {#if loadError || forceError || communityError || rendererError || palette.error}
      <div class="absolute top-2 left-2 flex max-w-[90%] items-center gap-2 rounded border bg-card px-2 py-1 text-xs text-destructive" role="alert">
        <span>{loadError || forceError || communityError || rendererError || palette.error}</span>
        <Button size="sm" variant="outline" class="h-6" onclick={() => { retry++; resetLayout(); }}>Retry</Button>
      </div>
    {/if}
    <p id={helpId} class="sr-only">
      Arrow keys browse visible nodes; Enter selects a symbol and its matrix cell. Space expands a class to show its members.
      Backspace collapses the class containing the selected member; the toolbar provides Expand and Collapse class controls.
      Shift-click or Shift-Enter toggles nodes in a group selection. Drag a selected node to move the group.
      Shift-drag the background to draw a selection rectangle and add enclosed visible nodes.
      Double-click a class to show its members. Double-click a symbol or press P to pin its reach colours; repeat to unpin.
      Plus and minus zoom. W A S D pan; 0 fits the graph; Escape clears selection and the colour pin.
      Drag nodes to move and pin them; Reset layout releases pins. Only links between visible nodes are drawn.
    </p>
    <span class="sr-only" aria-live="polite">{focused ? `${focused.cell?.label ?? focused.label}, ${focused.count} symbols` : ""}</span>
  </div>
</div>
