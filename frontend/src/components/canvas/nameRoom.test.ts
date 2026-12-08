import { describe, expect, it } from "vitest";
import { namesToCut, namesToHide, type Name } from "./nameRoom";

// three parts in a row on screen, 40 px wide and 40 px apart; their names hang
// under them. Screen pixels, as fitNames measures them.
const parts = [0, 80, 160].map((x) => ({ x, y: 0, w: 40, h: 40 }));
const name = (x: number, w: number, fixed = false): Name => ({ box: { x, y: 44, w, h: 14 }, fixed });

describe("part names on a zoomed-out diagram", () => {
  it("leaves whole a name with room beside it", () => {
    expect(namesToCut([name(0, 40), name(80, 40), name(160, 40)], parts)).toEqual([false, false, false]);
  });

  it("cuts only the names that, shown whole, run into each other", () => {
    // the middle name is 110 px wide: it runs into the right one, not the left
    expect(namesToCut([name(0, 30), name(45, 110), name(156, 40)], parts)).toEqual([false, true, true]);
  });

  it("cuts a name that would run into another part's box", () => {
    const below = [...parts, { x: 0, y: 50, w: 40, h: 40 }];
    expect(namesToCut([name(0, 40), name(80, 40), name(160, 40), { box: { x: 0, y: 94, w: 40, h: 14 }, fixed: false }], below)).toEqual([
      true,
      false,
      false,
      false,
    ]);
  });

  it("never cuts the selected part's name; the one beside it is cut", () => {
    expect(namesToCut([name(0, 30), name(45, 110, true), name(156, 40)], parts)).toEqual([false, false, true]);
  });

  it("hides a name that still overlaps one kept, and keeps the selected one", () => {
    expect(namesToHide([name(0, 50), name(45, 50), name(160, 40)])).toEqual([false, true, false]);
    expect(namesToHide([name(0, 50), name(45, 50, true), name(160, 40)])).toEqual([true, false, false]);
  });
});
