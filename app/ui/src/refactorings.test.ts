import { describe, expect, it } from "vitest";
import type { RefactoringStep } from "./generated/RefactoringStep";
import {
  behaviourNote, coverageText, evidenceText, moveTitle, nOfM, residualItemsText, stepCells, stepOps,
  stepSummary, stepViewCell, stepsShownText, viewMoves,
} from "./refactorings";

const step = (over: Partial<RefactoringStep> = {}): RefactoringStep => ({
  id: "s1", op: ["rename"], confidence: "exact", approximate: false, depends_on: [], behaviour_reason: "",
  evidence: [],
  roles: [
    { role: "source", side: "before", key: "a", label: "Svc.run", cell: "business:account" },
    { role: "target", side: "after", key: "b", label: "Svc.execute", cell: "business:order" },
  ],
  ...over,
});

describe("moves", () => {
  const move = { step: "s1", from: "business:account", to: "business:order", label: "AccountService" };
  it("words the title", () => {
    expect(moveTitle(move)).toBe("AccountService moved from business/account to business/order");
  });
  it("maps cells and skips undrawn or collapsed-together ones", () => {
    const map = new Map([["business:account", "business:account"], ["business:order", "business:order"]]);
    expect(viewMoves([move], map)).toHaveLength(1);
    expect(viewMoves([move], new Map([["business:account", "x"]]))).toEqual([]);
    expect(viewMoves([move], new Map([["business:account", "g"], ["business:order", "g"]]))).toEqual([]);
    expect(viewMoves(undefined, map)).toEqual([]);
  });
  it("merges moves of one pair into one arrow", () => {
    const map = new Map([["business:account", "A"], ["business:order", "B"]]);
    const v = viewMoves([move, { ...move, step: "s2", label: "Other" }], map);
    expect(v).toHaveLength(1);
    expect(v[0].title.split("\n")).toHaveLength(2);
  });
});

describe("step text", () => {
  it("summarises source -> target", () => {
    expect(stepSummary(step())).toBe("Svc.run → Svc.execute");
    expect(stepSummary(step({ roles: [step().roles[0]] }))).toBe("Svc.run");
    expect(stepSummary(step({ roles: [] }))).toBe("s1");
  });
  it("joins composite operators", () => {
    expect(stepOps(step({ op: ["rename", "move-type"] }))).toBe("rename + move-type");
  });
  it("formats N of M and evidence", () => {
    expect(nOfM(1, 3)).toBe("1 of 3");
    expect(nOfM(3, 3)).toBe("3");
    expect(evidenceText({ kind: "callers_retargeted", shown: 1, total: 1 })).toBe("callers_retargeted 1 of 1");
    expect(evidenceText({ kind: "name_similarity", value: 0.871 })).toBe("name_similarity 87%");
    expect(evidenceText({ kind: "same_body" })).toBe("same_body");
  });
  it("says nothing of unknown behaviour", () => {
    expect(behaviourNote(step())).toBeNull();
    expect(behaviourNote(step({ preserves_behaviour: true }))?.text).toBe("references updated");
    const n = behaviourNote(step({ preserves_behaviour: false, behaviour_reason: "arity changed" }));
    expect(n).toEqual({ text: "behaviour may change", title: "arity changed", warn: true });
  });
  it("words coverage, caps and residual", () => {
    expect(coverageText({ explained: 4, total: 9 })).toBe("4 of 9 changes explained");
    expect(stepsShownText({ steps: [step()], steps_total: 5 })).toBe("showing 1 of 5 steps");
    expect(stepsShownText({ steps: [step()], steps_total: 1 })).toBeNull();
    expect(residualItemsText({ what: "x", total: 10, items: ["a", "b"] })).toBe("2 of 10");
    expect(residualItemsText({ what: "x", total: 2, items: ["a", "b"] })).toBeNull();
  });
  it("finds the cells of a step, target first", () => {
    expect(stepCells(step())).toEqual(["business:order", "business:account"]);
    expect(stepViewCell(step(), new Map([["business:account", "V"]]))).toBe("V");
    expect(stepViewCell(step(), new Map())).toBeUndefined();
  });
});
