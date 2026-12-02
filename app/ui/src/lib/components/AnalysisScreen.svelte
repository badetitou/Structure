<script lang="ts">
  import { onMount } from "svelte";
  import XIcon from "@lucide/svelte/icons/x";
  import { Button } from "$lib/components/ui/button";
  import * as Tooltip from "$lib/components/ui/tooltip";
  import { matrixControl } from "./MatrixPanel.svelte";
  import Progress from "./Progress.svelte";
  import StatusBar from "./StatusBar.svelte";
  import Toolbar from "./Toolbar.svelte";
  import Workspace from "./workspace/Workspace.svelte";
  import { analysis } from "../../stores/analysis.svelte";
  import { load, reset, runImpact, watchRules } from "../../stores/session";
  import { createViewContext, setViewContext } from "../../workspace/context";

  // Analyses `paths`, shows the progress, then the workspace of panels (matrix, details, history, …)
  // between one compact top bar and a status bar.
  // `embedded` (viewer page): the impact is shown right after the analysis, and the git / project
  // controls (range, clear impact, close) are left out.
  let {
    paths,
    onExit,
    embedded = false,
  }: { paths: string[]; onExit: (error?: string) => void; embedded?: boolean } = $props();

  // The view context of this screen: the toolbar, status bar and every panel read and act through it.
  const ctx = setViewContext(createViewContext());
  let dismissedWarnings = $state.raw<readonly string[] | null>(null);

  // Zoom / fit act on the active matrix panel.
  const matrix = $derived(matrixControl.get(ctx.displays.activeId ?? "") ?? null);

  onMount(() => {
    let live = true;
    let unwatch = () => {};
    load(paths)
      .then(() => {
        if (!live) return;
        if (embedded) return runImpact(null, null);
        // Reload the matrix when the project's rules files change.
        unwatch = watchRules();
      })
      .catch((e) => live && onExit(`Analysis failed: ${String(e)}`));
    return () => {
      live = false;
      unwatch();
      reset();
    };
  });
</script>

<Tooltip.Provider>
  <div class="flex h-screen flex-col">
    <Toolbar
      ready={analysis.phase === "ready" && !!analysis.work}
      onZoomIn={() => matrix?.zoomIn()}
      onZoomOut={() => matrix?.zoomOut()}
      onFit={() => matrix?.fitView()}
      onClose={() => onExit()}
      {embedded}
    />
    {#if analysis.phase === "ready" && analysis.work}
      {#if ctx.rules.error}
        <div class="flex-none border-b px-4 py-1 text-[13px] text-destructive" role="alert">{ctx.rules.error}</div>
      {/if}
      {#if ctx.lens.warnings.length > 0 && ctx.lens.warnings !== dismissedWarnings}
        <div class="flex flex-none items-start gap-2 border-b border-(--warn-border) bg-(--warn-bg) px-4 py-1 text-[13px] text-(--warn-fg)" role="status" aria-label="Analysis warnings">
          <div class="max-h-24 min-w-0 flex-1 overflow-y-auto break-words">
            {#each ctx.lens.warnings as w}<div>⚠ {w}</div>{/each}
          </div>
          <Button
            variant="ghost"
            size="icon-sm"
            class="size-6 flex-none"
            aria-label="Dismiss warnings"
            title="Dismiss warnings for this analysis"
            onclick={() => { dismissedWarnings = ctx.lens.warnings; }}><XIcon /></Button
          >
        </div>
      {/if}
      <Workspace />
    {:else}
      <div class="min-h-0 flex-1"><Progress /></div>
    {/if}
    <StatusBar />
  </div>
</Tooltip.Provider>
