// App pass 2, defect 17: a click on the middle of Vehicle tests' Close did
// nothing. dockview draws its splitters at z-index 99 (dockview.css,
// `.dv-split-view-container .dv-sash-container .dv-sash`), on the page's own
// layer, and the bottom panel's splitter ran across the dialog, which was
// drawn at z-index 60. Every dialog's backdrop and every ribbon menu must be
// drawn above the splitters.
import { expect, it } from "vitest";

const SPLITTER_Z = 99;

const sources = import.meta.glob<string>(["../**/*.tsx", "!../**/*.test.tsx"], {
  query: "?raw",
  import: "default",
  eager: true,
});

it("every dialog and ribbon menu is drawn above the dock's splitters", () => {
  const low: string[] = [];
  let found = 0;
  for (const [file, text] of Object.entries(sources))
    for (const m of text.matchAll(/className="[^"]*(?:fixed inset-0|top-\[54px\])[^"]*"/g)) {
      found++;
      const z = /\bz-\[?(\d+)\]?/.exec(m[0]);
      if (!z || Number(z[1]) <= SPLITTER_Z) low.push(`${file}: ${m[0]}`);
    }
  expect(found).toBeGreaterThanOrEqual(15);
  expect(low).toEqual([]);
});
