<script lang="ts">
  import XIcon from "@lucide/svelte/icons/x";
  import ZoomIn from "@lucide/svelte/icons/zoom-in";
  import ZoomOut from "@lucide/svelte/icons/zoom-out";
  import Scan from "@lucide/svelte/icons/scan";
  import ArrowLeftRight from "@lucide/svelte/icons/arrow-left-right";
  import type { Component } from "svelte";
  import { Button } from "$lib/components/ui/button";
  import { Toggle } from "$lib/components/ui/toggle";
  import * as ToggleGroup from "$lib/components/ui/toggle-group";
  import * as Tooltip from "$lib/components/ui/tooltip";
  import { canAlign } from "../../aligned";
  import { lensSelectorVisible } from "../../lens";
  import ThemeSwitch from "../../ThemeSwitch.svelte";
  import { parseMode } from "../../mode";
  import { getViewContext } from "../../workspace/context";
  import { folderName } from "../../recent";
  import ImpactRange from "./ImpactRange.svelte";
  import OptionsButton from "./OptionsButton.svelte";
  import ViewsMenu from "./workspace/ViewsMenu.svelte";

  // The analysis screen's single top bar: project, matrix controls, views, theme, close.
  // Stats and other context live in the status bar.
  let {
    onZoomIn,
    onZoomOut,
    onFit,
    onClose,
    ready,
    embedded = false,
  }: {
    onZoomIn: () => void;
    onZoomOut: () => void;
    onFit: () => void;
    onClose: () => void;
    ready: boolean;
    embedded?: boolean;
  } = $props();

  const { lens, overlays: impact, actions, displays, capabilities, rules } = getViewContext();
  const options = lens.display;
  const graphActive = $derived(displays.activeId === "graph" || displays.activeId?.startsWith("graph-") === true);

  // Several projects: their names joined; else the project name or folder (none depends on the lens).
  const title = $derived(
    lens.analysed?.projects?.length
      ? lens.analysed.projects.map((p) => p.name).join(" + ")
      : lens.analysed?.project || folderName(lens.project),
  );
</script>

{#snippet iconBtn(Icon: Component, tip: string, onclick: () => void)}
  <Tooltip.Root>
    <Tooltip.Trigger>
      {#snippet child({ props })}
        <Button {...props} variant="ghost" size="icon-sm" aria-label={tip} {onclick}><Icon /></Button>
      {/snippet}
    </Tooltip.Trigger>
    <Tooltip.Content>{tip}</Tooltip.Content>
  </Tooltip.Root>
{/snippet}

{#snippet divider()}<span class="mx-1 h-5 w-px flex-none bg-border" aria-hidden="true"></span>{/snippet}

<header class="flex h-10 flex-none items-center gap-1.5 overflow-x-auto border-b bg-card px-2 whitespace-nowrap">
  <img src="/logo.svg" alt="Structure" class="size-6 flex-none" />
  <h1 class="m-0 max-w-56 truncate text-sm font-semibold" title={lens.paths.join("\n")}>{title}</h1>
  {#if ready}
  {@render divider()}
  {@render iconBtn(ZoomOut, "Zoom out", onZoomOut)}
  {@render iconBtn(ZoomIn, "Zoom in", onZoomIn)}
  {@render iconBtn(Scan, graphActive ? "Fit: show the whole graph" : "Fit: show the whole matrix", onFit)}
  {@render divider()}
  {#if !graphActive}
  <ToggleGroup.Root
    type="single"
    variant="outline"
    size="sm"
    aria-label="Matrix view"
    value={options.mode}
    onValueChange={(v) => v && actions.setMode(parseMode(v))}
  >
    <ToggleGroup.Item value="normal" aria-label="Normal view" class="px-2">Normal</ToggleGroup.Item>
    <ToggleGroup.Item value="dense" aria-label="Dense view" class="px-2">Dense</ToggleGroup.Item>
    <ToggleGroup.Item value="flame" aria-label="Flame view: deep domains, widths by size" class="px-2">Flame</ToggleGroup.Item>
  </ToggleGroup.Root>
  {/if}
  {#if lensSelectorVisible(lens.available)}
    <!-- The lens of the active matrix panel: how the backend groups the columns. -->
    <ToggleGroup.Root
      type="single"
      variant="outline"
      size="sm"
      aria-label={graphActive ? "Graph lens" : "Matrix lens"}
      value={lens.id}
      onValueChange={(v) => v && actions.setLens(v)}
    >
      {#each lens.available as l (l.id)}
        <ToggleGroup.Item value={l.id} aria-label={`Lens: ${l.label}`} class="px-2">{l.label}</ToggleGroup.Item>
      {/each}
    </ToggleGroup.Root>
  {/if}
  {#if !graphActive}
  <Tooltip.Root>
    <Tooltip.Trigger>
      {#snippet child({ props })}
        <Toggle
          {...props}
          variant="outline"
          size="sm"
          aria-label="Swap axes"
          pressed={options.transposed}
          onPressedChange={(on) => actions.setTransposed(on)}><ArrowLeftRight /></Toggle
        >
      {/snippet}
    </Tooltip.Trigger>
    <Tooltip.Content
      >Swap axes — {options.transposed ? "domains as rows, layers as columns" : "layers as rows, domains as columns"}</Tooltip.Content
    >
  </Tooltip.Root>
  {#if canAlign(lens.matrix?.projects, lens.matrix?.httpEdges ?? [], lens.matrix?.rpcEdges ?? [])}
    <Toggle
      variant="outline"
      size="sm"
      class="px-2"
      aria-label="Align projects: front and back domains on shared rows"
      pressed={options.aligned}
      onPressedChange={(v) => actions.setAligned(v)}>Align projects</Toggle
    >
  {/if}
  {/if}
  {#if !graphActive && (lens.matrix?.httpEdges.length ?? 0) > 0}
    <Toggle
      variant="outline"
      size="sm"
      class="px-2"
      aria-label="Show front-to-back HTTP links"
      pressed={options.showHttp}
      onPressedChange={(v) => actions.setShowHttp(v)}>HTTP links</Toggle
    >
  {/if}
  {#if !graphActive && (lens.matrix?.rpcEdges.length ?? 0) > 0}
    <Toggle
      variant="outline"
      size="sm"
      class="px-2"
      aria-label="Show GWT RPC links"
      pressed={options.showRpc}
      onPressedChange={(v) => actions.setShowRpc(v)}>RPC links</Toggle
    >
  {/if}
  {#if !graphActive && lens.matrix}
    <Toggle
      variant="outline"
      size="sm"
      class="px-2"
      aria-label="Read the matrix against the layer order"
      pressed={options.conformance}
      onPressedChange={(v) => actions.setConformance(v)}>Layer conformance</Toggle
    >
    <Toggle
      variant="outline"
      size="sm"
      class="px-2"
      aria-label="Colour cells by community"
      pressed={options.communities}
      onPressedChange={(v) => actions.setCommunities(v)}>Communities</Toggle
    >
  {/if}
  {#if !lens.multi && !embedded}
  {@render divider()}
  <ImpactRange />
  {#if capabilities.reindexSnapshot && lens.head !== null}
    <Button
      variant="outline"
      size="sm"
      disabled={impact.busy || rules.busy}
      title="Run a full SCIP index in this commit's detached snapshot. May take several minutes and requires its dependencies and build tools."
      onclick={() => actions.reindexSnapshot()}>Re-index commit</Button
    >
  {/if}
  <Button variant="outline" size="sm" disabled={!impact.selected || impact.busy} onclick={() => actions.clearImpact()}
    >Clear impact</Button
  >
  {#if impact.selectedOverlays.some((o) => !o.pinned)}
    <Button
      variant="outline"
      size="sm"
      disabled={impact.busy}
      title="Keep this impact as an overlay: the next impact is added next to it"
      onclick={() => actions.keepOverlays()}>Keep</Button
    >
  {/if}
  {/if}
  {/if}
  <span class="ml-auto flex flex-none items-center gap-1.5">
    {#if ready}<ViewsMenu />{/if}
    <ThemeSwitch />
    <OptionsButton />
    {#if !embedded}{@render iconBtn(XIcon, "Close project", onClose)}{/if}
  </span>
</header>
