<script lang="ts">
  import { getViewContext } from "../../workspace/context";
  import { MAX_BANDS } from "../../multioverlay";
  import { impactLabel, multiImpactLabel, selectionLabel, snapshotLabel, statsLabel } from "../../statusbar";

  // Context of the analysis, one line at the bottom of the window.
  const { lens, overlays: impact, selection } = getViewContext();
  const m = $derived(lens.matrix);
  // Several overlays drawn together: how many, and the cells they hit that the working tree lacks.
  const impactText = $derived(
    impact.multi && !impact.progress
      ? multiImpactLabel(impact.selectedIds.length, lens.missingCells)
      : impactLabel(impact.current, impact.progress),
  );
  const selectionText = $derived(selectionLabel(selection.selected, lens.matrix?.layers));
</script>

{#snippet sep()}<span class="text-border" aria-hidden="true">|</span>{/snippet}

<footer
  class="flex h-6 flex-none items-center gap-2 overflow-hidden border-t bg-card px-3 text-xs whitespace-nowrap text-muted-foreground"
  aria-label="Status bar"
>
  <span class="min-w-16 truncate" title={lens.paths.join("\n")}>{lens.paths.join(" + ")}</span>
  {#if m}
    {@render sep()}
    <span class="flex-none">{m.projects?.length ? `${m.projects.length} projects` : m.language}</span>
    {@render sep()}
    <span class="flex-none">{statsLabel(m.stats)}</span>
  {/if}
  {@render sep()}
  <span class="flex-none" class:text-foreground={!!impact.current?.matrix}>{snapshotLabel(impact.current)}</span>
  {#if impactText}
    {@render sep()}
    <span class="truncate">{impactText}</span>
  {/if}
  {#if impact.error}
    {@render sep()}
    <span class="max-w-[40%] flex-none truncate text-destructive" title={impact.error}>{impact.error}</span>
  {/if}
  {#if impact.lensError}
    {@render sep()}
    <span class="max-w-[40%] flex-none truncate text-destructive" title={impact.lensError}>{impact.lensError}</span>
  {/if}
  {#if selectionText}
    {@render sep()}
    <span class="truncate text-foreground">{selectionText}</span>
  {/if}
  <span class="ml-auto flex flex-none items-center gap-2.5">
    {#if impact.multi}
      <span class="flex items-center gap-1" title="One band per overlay hitting the cell, in its colour; a changed band has a mark along its top">
        <span class="flex">
          {#each impact.selectedOverlays.slice(0, MAX_BANDS) as o (o.id)}
            <span class="inline-block size-2" style:background-color="var({o.colour})"></span>
          {/each}
        </span>solid: changed · faded: impacted
      </span>
      <span class="flex items-center gap-1" title={`Cells hit by more than ${MAX_BANDS} of the overlays shown`}
        ><span class="inline-block size-2 bg-(--overlay-multiple)"></span>{MAX_BANDS + 1}+ overlays</span
      >
      {@render sep()}
    {:else if impact.current}
      <span class="flex items-center gap-1"
        ><span class="inline-block size-2 border border-(--changed-outline) bg-(--changed)"></span>changed</span
      >
      {#if impact.current.refactored_cells?.length}
        <span class="flex items-center gap-1" title="Cells whose changed lines are all explained by detected refactorings"
          ><span class="inline-block size-2 bg-(--refactored)"></span>refactored</span
        >
      {/if}
      {#if impact.current.refactorings?.moves.length}
        <span class="flex items-center gap-1" title="A refactoring moved something between two cells"
          ><span class="inline-block h-0 w-3 border-t-2 border-dashed border-(--edge-move)"></span>move</span
        >
      {/if}
      <span class="flex items-center gap-1" title="Impacted cells, by call distance from a change (1 to 5+)">
        <span class="flex">
          <span class="inline-block size-2 bg-(--impact-1)"></span>
          <span class="inline-block size-2 bg-(--impact-2)"></span>
          <span class="inline-block size-2 bg-(--impact-3)"></span>
          <span class="inline-block size-2 bg-(--impact-4)"></span>
          <span class="inline-block size-2 bg-(--impact-5)"></span>
        </span>impacted (distance 1 → 5+)
      </span>
      {@render sep()}
    {/if}
    <span class="flex items-center gap-1"><span class="inline-block size-2 bg-(--fwd)"></span>reaches</span>
    <span class="flex items-center gap-1"><span class="inline-block size-2 bg-(--bwd)"></span>reached by</span>
  </span>
</footer>
