<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { on } from "svelte/events";
  import { Button } from "$lib/components/ui/button";
  import { Toggle } from "$lib/components/ui/toggle";
  import type { Matrix, SymbolGraph } from "../../api";
  import { aggregateImpact, flatColumns, type ViewMatrix } from "../../domaintree";
  import { edgeKind, graphCellPaint } from "../../cellstate";
  import { adjacency, reach, visibleEdges } from "../../graph";
  import { cellGraphMatrix, matrixColours, symbolImpact, symbolMatrix } from "../../graphdata";
  import { GRAVITY_MODES, graphGravity, type GravityMode } from "../../graphgravity";
  import type { CommunityResult } from "../../graphcommunities";
  import { FORCE_LINK_LIMIT, type ForceRequest, type ForceResult } from "../../graphforce";
  import {
    graphBounds, graphBudgetDepth, graphFrame,     graphLayout, graphLevel, graphNodeRect, graphReachAnchor,
    graphSeed, positionGraph, type GraphNode, type GraphPoint,
  } from "../../graphlayout";
  import { hitOpacity, hitsTitle, overlayViews } from "../../multioverlay";
  import { fit, isFit, panBy, resize, toUser, wheelZoomFactor, zoomAtClamped, type ViewBox } from "../../viewport";
  import { getViewContext } from "../../workspace/context";

  let { matrix }: { matrix: Matrix } = $props();
  const helpId = $props.id();
  const { lens, overlays, selection, actions, displays, capabilities } = getViewContext();
  let canvas: HTMLCanvasElement;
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
  let colourPin = $state.raw<{ layout: ReturnType<typeof graphLayout>; cell: string } | null>(null);
  let picked = $state<string | null>(null);
  let theme = $state(0);
  let dpr = $state(1);
  let camera = $state.raw<{ layout: ReturnType<typeof graphLayout>; box: ViewBox; fitWidth: number } | null>(null);
  let coordinates = $state.raw<{ basis: ReturnType<typeof graphLevel>; points: Map<string, GraphPoint> } | null>(null);
  let pinned = $state.raw<{ layout: ReturnType<typeof graphLayout>; points: Map<string, GraphPoint> } | null>(null);
  let worker: Worker | null = null;
  const raw = $derived(loaded?.matrix === matrix ? loaded.graph : null);
  const partition = $derived(communities?.graph === raw ? communities.result.membership : undefined);
  const source = $derived(raw ? symbolMatrix(matrix, raw, partition) : cellGraphMatrix(matrix));
  const layout = $derived(graphLayout(source));
  const edges = $derived(visibleEdges(source.edges, source.httpEdges, lens.display.showHttp, source.rpcEdges, lens.display.showRpc));
  const basisDepth = $derived(graphBudgetDepth(layout, Math.min(limit ?? 2000, 10_000)));
  const basis = $derived(graphLevel(layout, basisDepth, edges));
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
  // Full chosen detail at fit; zooming out progressively merges back to matrix cells.
  const depth = $derived(Math.min(layout.maxDepth, Math.max(0,
    basisDepth + Math.floor(2 * Math.log2((camera?.layout === layout ? camera.fitWidth : fitted.w) / box.w) + 0.5))));
  const level0 = $derived(depth === basisDepth ? basis : graphLevel(layout, depth, edges));
  const level = $derived(positionGraph(layout, basis, level0, points));
  const frame = $derived(graphFrame(layout, level, box));
  const adj = $derived(adjacency([...level0.outgoing.values()].flat()));
  const pinnedColourCell = $derived(colourPin?.layout === layout ? colourPin.cell : null);
  const reachAnchor = $derived(graphReachAnchor(level0, hover, pinnedColourCell));
  const hoverReach = $derived(!impactOnly && reachAnchor
    ? { id: reachAnchor, fwd: reach(reachAnchor, adj, "forward"), bwd: reach(reachAnchor, adj, "backward") } : null);
  const focused = $derived(frame.nodes.find((n) => n.id === hover));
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
  const selected = $derived.by(() => {
    if (selection.lens !== lens.id) return new Set<string>();
    const members = new Set(selection.selected?.members ?? []);
    const ids = raw ? raw.symbols.filter((s) => members.has(s.cell)).map((s) => s.id) : [...members];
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
  function zoom(factor: number, x = width / 2, y = height / 2) {
    const p = toUser(box, x, y, width, height);
    move(zoomAtClamped(box, factor, p.x, p.y, fitted));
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
  function activate(node: GraphNode | undefined) {
    if (!node) return;
    const symbol = node.cell ? symbols.get(node.cell.id) : undefined;
    picked = symbol?.id ?? null;
    const cell = matrix.cells.find((c) => c.id === (symbol?.cell ?? (raw ? node.group : node.cell?.id)));
    if (cell) actions.selectCell({ ...cell, label: cell.domain, members: [cell.id] });
  }
  function expand(node: GraphNode | undefined) {
    if (!node || node.cell) return;
    move({ ...box, x: node.x + node.w / 2 - box.w / 2, y: node.y + node.h / 2 - box.h / 2 });
    zoomIn();
  }
  function toggleColourPin(node: GraphNode | undefined) {
    if (!node?.cell) { expand(node); return; }
    colourPin = pinnedColourCell === node.cell.id ? null : { layout, cell: node.cell.id };
  }

  onMount(() => {
    const observer = new ResizeObserver(([entry]) => {
      const w = Math.max(1, entry.contentRect.width);
      const h = Math.max(1, entry.contentRect.height);
      const next = camera?.layout === layout && !isFit(box, fitted) ? resize(box, width, w, h) : null;
      const fitWidth = camera?.layout === layout ? camera.fitWidth * w / width : 0;
      width = w;
      height = h;
      if (next) camera = { layout, box: next, fitWidth };
      else camera = null;
      dpr = window.devicePixelRatio || 1;
    });
    observer.observe(canvas);
    const themes = new MutationObserver(() => theme++);
    themes.observe(document.documentElement, { attributes: true, attributeFilter: ["class", "style"] });
    const resolutionChanged = () => { dpr = window.devicePixelRatio || 1; };
    window.addEventListener("resize", resolutionChanged);
    const offWheel = on(canvas, "wheel", (event) => {
      event.preventDefault();
      const p = point(event);
      zoom(wheelZoomFactor(event.deltaY, event.deltaMode, event.ctrlKey), p.x, p.y);
    }, { passive: false });
    return () => {
      observer.disconnect();
      themes.disconnect();
      window.removeEventListener("resize", resolutionChanged);
      offWheel();
    };
  });

  $effect(() => {
    const data = { frame, box, width, height, dpr, selected, hover, picked, singleImpact, multiImpact, theme, colours, raw, hoverReach, impactOnly };
    const request = requestAnimationFrame(() => {
      const ctx = canvas.getContext("2d");
      if (!ctx) {
        forceError = "Canvas 2D is unavailable on this device. Use the Matrix view instead.";
        return;
      }
      const pixelWidth = Math.round(data.width * data.dpr);
      const pixelHeight = Math.round(data.height * data.dpr);
      if (canvas.width !== pixelWidth) canvas.width = pixelWidth;
      if (canvas.height !== pixelHeight) canvas.height = pixelHeight;
      ctx.setTransform(data.dpr, 0, 0, data.dpr, 0, 0);
      ctx.globalAlpha = 1;
      const styles = getComputedStyle(canvas);
      const palette = new Map<string, string>();
      const colour = (token: string) => {
        let value = palette.get(token);
        if (value === undefined) {
          value = styles.getPropertyValue(token).trim();
          palette.set(token, value);
        }
        return value;
      };
      ctx.fillStyle = colour("--background");
      ctx.fillRect(0, 0, data.width, data.height);
      const rect = (n: GraphNode) => graphNodeRect(n, data.box, data.width);
      const nodes = new Map(data.frame.nodes.map((n) => [n.id, n]));
      const impact = data.multiImpact?.union ?? data.singleImpact;
      for (const edge of data.frame.edges) {
        const from = nodes.get(edge.from);
        const to = nodes.get(edge.to);
        if (!from || !to) continue;
        const a = rect(from), b = rect(to);
        const ax = a.x + a.w / 2, ay = a.y + a.h / 2;
        const bx = b.x + b.w / 2, by = b.y + b.h / 2;
        const dx = bx - ax, dy = by - ay;
        if (dx === 0 && dy === 0) continue;
        const t = Math.min(1, Math.abs((b.w / 2 + 2) / dx), Math.abs((b.h / 2 + 2) / dy));
        const tx = bx - dx * t, ty = by - dy * t;
        const angle = Math.atan2(dy, dx);
        const kind = edgeKind(edge.from, edge.to, data.hoverReach, data.impactOnly ? impact : null);
        ctx.strokeStyle = ctx.fillStyle = colour(kind === "fwd" ? "--fwd" : kind === "bwd" ? "--bwd" :
          kind === "imp" ? "--edge-impact" : "--edge");
        ctx.globalAlpha = (data.hoverReach || data.impactOnly) && kind === "def" ? 0.06 : 0.6;
        ctx.lineWidth = Math.min(2.5, 0.5 + Math.log2(edge.weight + 1) / 4);
        ctx.beginPath();
        ctx.moveTo(ax, ay);
        ctx.lineTo(tx, ty);
        ctx.stroke();
        ctx.beginPath();
        ctx.moveTo(tx, ty);
        ctx.lineTo(tx - 5 * Math.cos(angle - 0.45), ty - 5 * Math.sin(angle - 0.45));
        ctx.lineTo(tx - 5 * Math.cos(angle + 0.45), ty - 5 * Math.sin(angle + 0.45));
        ctx.closePath();
        ctx.fill();
      }
      ctx.globalAlpha = 1;
      for (const node of data.frame.nodes) {
        const r = rect(node);
        const cellId = data.raw && node.cell ? symbols.get(node.cell.id)?.cell : data.raw ? undefined : node.cell?.id;
        const paint = cellId ? data.colours.get(cellId) : undefined;
        const changed = impact.changed.has(node.id);
        const impacted = impact.impacted.has(node.id);
        const statePaint = graphCellPaint(node.id, `var(${paint?.token ?? "--band-fill"})`,
          data.hoverReach, data.impactOnly ? impact : null);
        ctx.fillStyle = colour("--background");
        ctx.fillRect(r.x, r.y, r.w, r.h);
        const stateToken = statePaint.fill.match(/^var\((--[^)]+)\)$/)?.[1];
        ctx.fillStyle = colour(stateToken ?? paint?.token ?? "--band-fill");
        ctx.globalAlpha = statePaint.opacity;
        ctx.fillRect(r.x, r.y, r.w, r.h);
        ctx.globalAlpha = 1;
        const hits = data.multiImpact?.hits.get(node.id);
        if (hits?.length && !data.impactOnly) {
          hits.slice(0, 3).forEach((hit, i) => {
            ctx.fillStyle = colour(hits.length > 3 ? "--overlay-multiple" : hit.colour);
            ctx.globalAlpha = hitOpacity(hit);
            ctx.fillRect(r.x + r.w * i / Math.min(3, hits.length), r.y, r.w / Math.min(3, hits.length), 3);
          });
          ctx.globalAlpha = 1;
        }
        const picked = node.cell?.id === data.picked;
        const highlight = picked || data.selected.has(node.id) || data.hover === node.id;
        ctx.globalAlpha = statePaint.opacity;
        ctx.strokeStyle = colour(changed ? "--changed" : impacted ? "--edge-impact" :
          highlight ? "--foreground" : "--band-stroke");
        ctx.lineWidth = highlight || changed ? 2.5 : 0.7;
        ctx.setLineDash(node.cell ? [] : [3, 2]);
        ctx.strokeRect(r.x, r.y, r.w, r.h);
        ctx.setLineDash([]);
        if (r.w >= 72 && r.h >= 28) {
          ctx.save();
          ctx.beginPath();
          ctx.rect(r.x + 4, r.y + 1, r.w - 8, r.h - 2);
          ctx.clip();
          ctx.fillStyle = colour("--foreground");
          ctx.font = "11px system-ui";
          ctx.fillText(node.cell?.label ?? node.label, r.x + 6, r.y + 16);
          if (r.h >= 44) {
            ctx.font = "10px system-ui";
            ctx.fillText(node.cell ? (data.raw ? symbols.get(node.cell.id)?.cell ?? node.group : node.group) :
              `${node.count} symbols`, r.x + 6, r.y + 31);
          }
          ctx.restore();
        }
        ctx.globalAlpha = 1;
      }
    });
    return () => cancelAnimationFrame(request);
  });

  function point(event: MouseEvent) {
    const bounds = canvas.getBoundingClientRect();
    return { x: event.clientX - bounds.left, y: event.clientY - bounds.top };
  }
  function hit(event: MouseEvent) {
    const p = point(event);
    for (let i = frame.nodes.length - 1; i >= 0; i--) {
      const n = frame.nodes[i];
      const r = graphNodeRect(n, box, width);
      if (p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h) return n;
    }
  }
  let drag: {
    id: number; x: number; y: number; startX: number; startY: number; moved: boolean;
    nodes: { id: string; x: number; y: number }[]; origin: GraphPoint;
  } | null = null;
  function pointerDown(event: PointerEvent) {
    if (event.button !== 0) return;
    canvas.focus();
    canvas.setPointerCapture(event.pointerId);
    const node = hit(event);
    const targets: { id: string; x: number; y: number }[] = [];
    const collect = (n: GraphNode) => {
      if (basis.nodes.has(n.id) || n.depth > basisDepth) {
        const positioned = level.nodes.get(n.id);
        const p = points.get(n.id) ?? (positioned ? { x: positioned.x + positioned.w / 2, y: positioned.y + positioned.h / 2 } : undefined);
        if (p) targets.push({ id: n.id, ...p });
      } else for (const child of n.children) collect(child);
    };
    if (node) collect(node);
    const p = point(event);
    drag = {
      id: event.pointerId, x: event.clientX, y: event.clientY,
      startX: event.clientX, startY: event.clientY, moved: false,
      nodes: targets, origin: toUser(box, p.x, p.y, width, height),
    };
    hover = node?.id ?? null;
  }
  function pointerMove(event: PointerEvent) {
    if (drag && drag.id === event.pointerId) {
      const currentDrag = drag;
      drag.moved ||= Math.hypot(event.clientX - drag.startX, event.clientY - drag.startY) > 4;
      if (drag.moved && drag.nodes.length) {
        // Freeze the camera while dragging; simulation ticks must not auto-fit under the pointer.
        if (camera?.layout !== layout) move(box);
        const p = point(event);
        const world = toUser(box, p.x, p.y, width, height);
        const moved = currentDrag.nodes.map((n) => ({
          id: n.id, x: n.x + world.x - currentDrag.origin.x, y: n.y + world.y - currentDrag.origin.y,
        }));
        const pins = new Map(pinned?.layout === layout ? pinned.points : []);
        for (const p of moved) pins.set(p.id, p);
        pinned = { layout, points: pins };
        const simulated = moved.filter((n) => basis.nodes.has(n.id));
        if (simulated.length) worker?.postMessage({ kind: "pin", nodes: simulated } satisfies ForceRequest);
      } else if (drag.moved) move(panBy(box, event.clientX - drag.x, event.clientY - drag.y, width, height));
      drag.x = event.clientX;
      drag.y = event.clientY;
    } else hover = hit(event)?.id ?? null;
  }
  function pointerUp(event: PointerEvent) {
    if (!drag || drag.id !== event.pointerId) return;
    if (!drag.moved) activate(hit(event));
    drag = null;
    canvas.releasePointerCapture(event.pointerId);
  }
  function keydown(event: KeyboardEvent) {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const keys = ["ArrowRight", "ArrowDown", "ArrowLeft", "ArrowUp"];
    if (keys.includes(event.key)) {
      const direction = keys.indexOf(event.key) < 2 ? 1 : -1;
      const at = frame.nodes.findIndex((n) => n.id === hover);
      hover = frame.nodes[(at + direction + frame.nodes.length) % frame.nodes.length]?.id ?? null;
    } else if (event.key === "Enter") activate(focused);
    else if (event.key === "p") toggleColourPin(focused);
    else if (event.key === " ") expand(focused);
    else if (event.key === "+" || event.key === "=") zoomIn();
    else if (event.key === "-") zoomOut();
    else if (event.key === "0") fitView();
    else if (event.key === "Escape") { colourPin = null; picked = null; actions.selectCell(null); }
    else if (["w", "a", "s", "d"].includes(event.key)) {
      move(panBy(box, event.key === "a" ? 80 : event.key === "d" ? -80 : 0,
        event.key === "w" ? 80 : event.key === "s" ? -80 : 0, width, height));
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
    <canvas
      bind:this={canvas}
      class="absolute inset-0 h-full w-full touch-none outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      aria-label="Code dependency graph"
      aria-describedby={helpId}
      tabindex="0"
      title={focused ? hitsTitle(focusedTitle,
        multiImpact?.hits.get(focused.id)) : "Drag nodes to pin; drag background to pan; scroll to zoom"}
      onpointerdown={pointerDown}
      onpointermove={pointerMove}
      onpointerup={pointerUp}
      onpointercancel={() => { drag = null; }}
      onlostpointercapture={() => { drag = null; }}
      onpointerleave={() => { hover = null; }}
      ondblclick={(event) => toggleColourPin(hit(event))}
      onkeydown={keydown}
    ></canvas>
    {#if pickedSymbol}
      <div class="pointer-events-none absolute top-2 right-2 max-w-[85%] rounded border bg-card/95 px-2 py-1 text-xs">
        <strong>{pickedSymbol.name}</strong> · {pickedSymbol.kind}
        <div class="break-all text-muted-foreground">{pickedSymbol.file}:{pickedSymbol.line}</div>
        <div>{matrix.cells.find((c) => c.id === pickedSymbol.cell)?.layer} / {matrix.cells.find((c) => c.id === pickedSymbol.cell)?.domain}</div>
      </div>
    {/if}
    <div class="pointer-events-none absolute bottom-2 left-2 max-w-[95%] rounded border bg-card/95 px-2 py-1 text-xs text-muted-foreground">
      <div>{frame.nodes.length} nodes / {raw?.total_symbols ?? matrix.cells.length} {raw ? "symbols" : "cells"} · {frame.edges.length} directed links</div>
      <div>Drag node to pin · drag background to pan · scroll to zoom</div>
      <div>Double-click entity to {pinnedColourCell !== null ? "change or release colour pin" : "pin reach colours"}</div>
      <div>{impactOnly ? "Colour: changed symbols / impact distance (1-5+)" : "Colour: matrix cell · existing category palette"}</div>
      <div>Layout: {GRAVITY_MODES.find((m) => m.id === layoutMode)?.label} · {applicationCount} application{applicationCount === 1 ? "" : "s"}</div>
      {#if communities?.graph === raw}<div>{communities.result.count} Louvain communities · zoom out to group, in for symbols</div>{/if}
      {#if raw && (raw.total_symbols > raw.symbols.length || raw.total_edges > raw.edges.reduce((n, e) => n + e.targets.length, 0))}
        <div>Loaded {raw.symbols.length}/{raw.total_symbols} symbols; {raw.edges.reduce((n, e) => n + e.targets.length, 0)}/{raw.total_edges} dependencies. Raise the symbol limit for more detail.</div>
      {/if}
      {#if frame.omittedNodes || frame.omittedEdges || forceEdges.length > FORCE_LINK_LIMIT}
        <div>Rendering limit: {frame.omittedNodes} nodes, {frame.omittedEdges} visible links omitted; simulation uses at most {FORCE_LINK_LIMIT.toLocaleString()} links.</div>
      {/if}
      {#if !capabilities.symbolGraph}<div>This backend exposes matrix cells only, not symbol dependencies.</div>{/if}
      {#if source.cells.length === 0 && !loading}<div>No symbols in this analysis.</div>{/if}
    </div>
    {#if loadError || forceError || communityError}
      <div class="absolute top-2 left-2 flex max-w-[90%] items-center gap-2 rounded border bg-card px-2 py-1 text-xs text-destructive" role="alert">
        <span>{loadError || forceError || communityError}</span>
        <Button size="sm" variant="outline" class="h-6" onclick={() => { retry++; resetLayout(); }}>Retry</Button>
      </div>
    {/if}
    <p id={helpId} class="sr-only">
      Arrow keys browse visible nodes; Enter selects a symbol and its matrix cell. Space expands a group.
      Double-click an entity or press P to pin its reach colours; repeat to unpin.
      Plus and minus zoom. W A S D pan; 0 fits the graph; Escape clears selection and the colour pin.
      Drag nodes to move and pin them; Reset layout releases pins. Only links between visible nodes are drawn.
    </p>
    <span class="sr-only" aria-live="polite">{focused ? `${focused.cell?.label ?? focused.label}, ${focused.count} symbols` : ""}</span>
  </div>
</div>
