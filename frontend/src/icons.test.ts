// Every part of the library has its own drawn icon: its `icon` key (with its
// id, where two parts share a key) finds a glyph, never the neutral fallback,
// and no two parts show the same one.
import { describe, expect, it } from "vitest";
import library from "./data/componentLibrary.json";
import { FALLBACK_ICON, componentIcon } from "./icons";

const parts = library.components;

describe("part icons", () => {
  it.each(parts.map((p) => [p.id, p.icon]))("%s (%s) has a drawn icon", (id, icon) => {
    expect(componentIcon(icon, id)).not.toBe(FALLBACK_ICON);
  });

  it("gives each part its own icon", () => {
    expect(new Set(parts.map((p) => componentIcon(p.icon, p.id))).size).toBe(parts.length);
  });

  it("falls back to a neutral glyph for an unknown key", () => {
    expect(componentIcon("no-such-icon")).toBe(FALLBACK_ICON);
  });
});
