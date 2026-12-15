<script lang="ts">
  import type { Tile } from "../../../layout";
  import { edgePath } from "../../../matrixgeom";
  import type { ViewMove } from "../../../refactorings";

  // A refactoring that moved something between two cells: a solid, thick arrow in the move
  // colour, apart from the thin grey dependency edges. A wide transparent stroke carries the
  // tooltip, as the visible one is thin.
  let { move, from, to }: { move: ViewMove; from: Tile; to: Tile } = $props();
  const d = $derived(edgePath(from, to));
</script>

<g class="move">
  <path class="hit" {d}><title>{move.title}</title></path>
  <path class="line" {d} marker-end="url(#a-move)" />
</g>

<style>
  path {
    fill: none;
  }
  .line {
    stroke: var(--edge-move);
    stroke-width: 2.5;
    stroke-dasharray: 8 3;
    pointer-events: none;
  }
  .hit {
    stroke: transparent;
    stroke-width: 12;
    pointer-events: stroke;
  }
</style>
