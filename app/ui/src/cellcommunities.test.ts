import { describe, expect, it } from "vitest";
import { cellCommunities, communityColour } from "./cellcommunities";

const cells = ["ui:a", "ui:b", "data:c", "data:d", "data:lonely"].map((id) => ({ id, layer: id.split(":")[0] ?? "" }));
const e = (from: string, to: string, weight = 5) => ({ from, to, weight });

describe("cellCommunities", () => {
  it("groups densely linked cells across layers and drops singletons", () => {
    const r = cellCommunities(cells, [e("ui:a", "data:c"), e("data:c", "ui:a"), e("ui:b", "data:d"), e("data:d", "ui:b"), e("ui:a", "data:d", 1)]);
    expect(r.of.get("ui:a")).toBe(r.of.get("data:c"));
    expect(r.of.get("ui:b")).toBe(r.of.get("data:d"));
    expect(r.of.get("ui:a")).not.toBe(r.of.get("ui:b"));
    expect(r.of.has("data:lonely")).toBe(false);
    expect(r.count).toBe(2);
    expect(r.crossLayer).toBe(2);
  });

  it("ignores edges to unknown cells and handles no edges", () => {
    expect(cellCommunities(cells, [e("ui:a", "nope")]).count).toBe(0);
    expect(cellCommunities([], []).count).toBe(0);
  });

  it("gives distinct colours", () => {
    expect(communityColour(0)).not.toBe(communityColour(1));
  });
});
