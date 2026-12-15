// Pure helpers of the refactoring views (matrix move arrows, the Refactorings panel). The
// wording follows the detection's contract: unknown behaviour renders nothing, counted evidence
// is "N of M", and what was searched is the scope line, never a claim about the whole PR.
import type { CellMove } from "./generated/CellMove";
import type { Confidence } from "./generated/Confidence";
import type { RefactoringStep } from "./generated/RefactoringStep";
import type { Refactorings } from "./generated/Refactorings";
import type { ResidualGroup } from "./generated/ResidualGroup";
import type { StepEvidence } from "./generated/StepEvidence";

/** A move between two cells drawn in the view (ids of the view's cells). */
export interface ViewMove {
  key: string;
  step: string;
  from: string;
  to: string;
  label: string;
  title: string;
}

/** `business:account` -> `business/account`. */
export function cellName(id: string): string {
  return id.replace(":", "/");
}

/** "AccountService moved from business/account to business/order". */
export function moveTitle(m: CellMove): string {
  return `${m.label} moved from ${cellName(m.from)} to ${cellName(m.to)}`;
}

/** The moves whose two cells map onto distinct cells of the view (`cellMap`: matrix cell id ->
 * view cell id); a move with an undrawn cell is skipped. Moves of one cell pair share an arrow,
 * their titles joined. */
export function viewMoves(moves: readonly CellMove[] | undefined, cellMap: ReadonlyMap<string, string>): ViewMove[] {
  const out = new Map<string, ViewMove>();
  for (const m of moves ?? []) {
    const from = cellMap.get(m.from);
    const to = cellMap.get(m.to);
    if (from === undefined || to === undefined || from === to) continue;
    const key = `${from}\u0000${to}`;
    const prev = out.get(key);
    if (prev) {
      prev.title += `\n${moveTitle(m)}`;
      prev.label += `, ${m.label}`;
    } else out.set(key, { key, step: m.step, from, to, label: m.label, title: moveTitle(m) });
  }
  return [...out.values()];
}

/** Label of the role named `name`, if any. */
function roleLabel(step: RefactoringStep, name: string): string | undefined {
  return step.roles.find((r) => r.role === name)?.label;
}

/** "Svc.run → Svc.execute" from the source and target roles; else the distinct labels of the roles. */
export function stepSummary(step: RefactoringStep): string {
  const s = roleLabel(step, "source");
  const t = roleLabel(step, "target");
  if (s !== undefined && t !== undefined) return s === t ? s : `${s} → ${t}`;
  const labels = [...new Set(step.roles.map((r) => r.label))];
  return labels.join(", ") || step.id;
}

/** "rename", or "rename + move-type" for a composite. */
export function stepOps(step: RefactoringStep): string {
  return step.op.length > 0 ? step.op.join(" + ") : "refactoring";
}

export const CONFIDENCE_LABEL: Record<Confidence, string> = { exact: "exact", likely: "likely", low: "low" };

/** "N of M" when only part of the total is shown, else just the count. */
export function nOfM(shown: number, total: number): string {
  return shown < total ? `${shown} of ${total}` : `${total}`;
}

/** One evidence fact: "callers_retargeted 1 of 1", "name_similarity 87%", else its kind. */
export function evidenceText(e: StepEvidence): string {
  if (e.shown !== undefined && e.total !== undefined) return `${e.kind} ${e.shown} of ${e.total}`;
  if (e.value !== undefined) return `${e.kind} ${Math.round(e.value * 100)}%`;
  return e.kind;
}

/** What a step says about behaviour: nothing when unknown (never "safe"). */
export function behaviourNote(step: RefactoringStep): { text: string; title: string; warn: boolean } | null {
  if (step.preserves_behaviour === true) return { text: "references updated", title: "", warn: false };
  if (step.preserves_behaviour === false) {
    return { text: "behaviour may change", title: step.behaviour_reason, warn: true };
  }
  return null;
}

/** "12 of 30 changes explained". */
export function coverageText(r: Pick<Refactorings, "explained" | "total">): string {
  return `${r.explained} of ${r.total} changes explained`;
}

/** "showing N of M steps" when the list is capped, else null. */
export function stepsShownText(r: Pick<Refactorings, "steps" | "steps_total">): string | null {
  return r.steps.length < r.steps_total ? `showing ${r.steps.length} of ${r.steps_total} steps` : null;
}

/** "added entities: 12" with the "N of M" form for the items listed. */
export function residualItemsText(g: ResidualGroup): string | null {
  if (g.items.length === 0) return null;
  return g.items.length < g.total ? `${g.items.length} of ${g.total}` : null;
}

/** Cell ids of a step's roles, target first (what a click on the step selects). */
export function stepCells(step: RefactoringStep): string[] {
  const roles = [...step.roles].sort((a, b) => Number(b.role === "target") - Number(a.role === "target"));
  return [...new Set(roles.flatMap((r) => (r.cell ? [r.cell] : [])))];
}

/** First cell of the step that the view draws, as a view cell id. */
export function stepViewCell(step: RefactoringStep, cellMap: ReadonlyMap<string, string>): string | undefined {
  for (const c of stepCells(step)) {
    const v = cellMap.get(c);
    if (v !== undefined) return v;
  }
  return undefined;
}
