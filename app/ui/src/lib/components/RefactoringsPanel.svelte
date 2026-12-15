<script lang="ts">
  import { ScrollArea } from "$lib/components/ui/scroll-area";
  import {
    CONFIDENCE_LABEL, behaviourNote, coverageText, evidenceText, residualItemsText, stepOps,
    stepSummary, stepViewCell, stepsShownText,
  } from "../../refactorings";
  import type { RefactoringStep } from "../../generated/RefactoringStep";
  import { getViewContext } from "../../workspace/context";

  // The refactorings detected between a pull request's base and head: what was searched, the
  // steps, and the changes no step explains. Wording rules live in `refactorings.ts`.
  const { overlays, selection, actions } = getViewContext();

  const r = $derived(overlays.current?.refactorings ?? null);
  const stepsNote = $derived(r ? stepsShownText(r) : null);
  const warnings = $derived(overlays.current?.warnings ?? []);

  const confidenceClass = {
    exact: "bg-(--refactored)/30 text-foreground",
    likely: "bg-muted text-foreground",
    low: "border border-dashed text-muted-foreground",
  } as const;

  /** Selects the step's cell the matrix draws (the target's first). */
  function pick(step: RefactoringStep) {
    const view = selection.view;
    if (!view) return;
    const id = stepViewCell(step, view.cellMap);
    const cell = id === undefined ? undefined : view.cells.find((c) => c.id === id);
    if (cell) actions.selectCell(cell);
  }
</script>

<ScrollArea class="h-full">
  <div class="flex min-w-0 flex-col gap-3 px-3.5 py-2.5 text-xs">
    {#if overlays.multi}
      <p class="text-muted-foreground">Several overlays are shown. Show one to see its refactorings.</p>
    {:else if !overlays.current}
      <p class="text-muted-foreground">No impact shown. Refactorings are detected for pull requests.</p>
    {:else if !r}
      <p class="text-muted-foreground">
        Refactorings are only detected for pull requests; none were computed for this impact.
        {#if warnings.length > 0}See the warnings for why.{/if}
      </p>
      {#each warnings as w (w)}
        <p class="break-words text-muted-foreground" title={w}>{w}</p>
      {/each}
    {:else}
      <header class="flex flex-col gap-1">
        <p class="break-words text-muted-foreground" title={r.scope}>{r.scope}</p>
        <p class="font-medium">{coverageText(r)}</p>
      </header>

      <section class="flex flex-col gap-1.5" aria-label="Refactoring steps">
        {#if r.steps.length === 0}
          <p class="font-medium">No refactoring detected</p>
        {:else}
          <h3 class="font-medium">
            Refactorings ({r.steps.length}){#if stepsNote}<span class="font-normal text-muted-foreground">{" · "}{stepsNote}</span>{/if}
          </h3>
          <ul class="flex flex-col gap-1.5">
            {#each r.steps as step (step.id)}
              {@const note = behaviourNote(step)}
              {@const summary = stepSummary(step)}
              <li>
                <button
                  type="button"
                  class="flex w-full min-w-0 flex-col gap-1 rounded-md border px-2 py-1.5 text-left hover:bg-muted focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:outline-none"
                  title={summary}
                  onclick={() => pick(step)}
                >
                  <span class="flex min-w-0 items-center gap-1.5">
                    <span class="flex-none rounded-sm bg-muted px-1 font-mono text-[11px]">{stepOps(step)}</span>
                    <span class="min-w-0 flex-1 truncate font-medium">{summary}</span>
                  </span>
                  <span class="flex flex-wrap items-center gap-1">
                    <span class="rounded-full px-1.5 py-px {confidenceClass[step.confidence]}">{CONFIDENCE_LABEL[step.confidence]}</span>
                    {#if step.approximate}
                      <span class="rounded-full border px-1.5 py-px text-muted-foreground" title="Matched approximately, not exactly">approximate</span>
                    {/if}
                    {#if note}
                      <span class={note.warn ? "text-destructive" : "text-muted-foreground"} title={note.title || undefined}>{note.text}</span>
                    {/if}
                  </span>
                  {#if step.evidence.length > 0}
                    <span class="flex flex-wrap gap-x-2 text-muted-foreground">
                      {#each step.evidence as e, i (i)}
                        <span class="max-w-full truncate" title={evidenceText(e)}>{evidenceText(e)}</span>
                      {/each}
                    </span>
                  {/if}
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>

      {#if r.residual.length > 0}
        <section class="flex flex-col gap-1" aria-label="Changes not explained">
          <h3 class="font-medium">Changes not explained</h3>
          {#each r.residual as g (g.what)}
            {@const part = residualItemsText(g)}
            <div class="min-w-0">
              <div>
                <span class="font-medium">{g.total}</span> {g.what}{#if part}<span class="text-muted-foreground">{" · "}showing {part}</span>{/if}
              </div>
              <ul class="ml-3 list-disc text-muted-foreground">
                {#each g.items as item, i (i)}
                  <li class="truncate" title={item}>{item}</li>
                {/each}
              </ul>
            </div>
          {/each}
        </section>
      {/if}

      {#if r.not_looked_for.length > 0}
        <details>
          <summary class="cursor-pointer font-medium focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:outline-none">
            Not looked for ({r.not_looked_for.length})
          </summary>
          <ul class="ml-3 mt-1 list-disc text-muted-foreground">
            {#each r.not_looked_for as n (n)}
              <li class="break-words">{n}</li>
            {/each}
          </ul>
        </details>
      {/if}
      {#if r.limits.length > 0}
        <details>
          <summary class="cursor-pointer font-medium focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:outline-none">
            Limits ({r.limits.length})
          </summary>
          <ul class="ml-3 mt-1 list-disc text-muted-foreground">
            {#each r.limits as n (n)}
              <li class="break-words">{n}</li>
            {/each}
          </ul>
        </details>
      {/if}
    {/if}
  </div>
</ScrollArea>
