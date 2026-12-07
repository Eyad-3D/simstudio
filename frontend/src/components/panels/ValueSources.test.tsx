import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import type { ComponentDef, ElementInstance } from "../../types";
import { SourceBadge, sourceMatches, sourceWords } from "./ValueSources";

test("a recorded source says its kind and how sure it is in words, not as a number", () => {
  expect(sourceWords({ source: "", kind: "generated", confidence: 0 })).toBe("Generated, not checked");
  expect(sourceWords({ source: "", kind: "measured", confidence: 2 })).toBe("Measured, source and method checked");
});

test("a value changed since its source was recorded no longer matches it (app pass 2, defect 12)", () => {
  const def = {
    id: "battery.generic",
    parameters: [
      { key: "usable_kwh", label: "Usable Capacity", type: "number", default: 50 },
      { key: "ocv", label: "OCV", type: "table1d", default: { "0": 3.2, "100": 4.1 } },
    ],
  } as unknown as ComponentDef;
  const el = (overrides: Record<string, unknown>, value: unknown, tableValue?: unknown) =>
    ({
      id: "b",
      parameterOverrides: overrides,
      parameterSources: {
        usable_kwh: { source: "FASTSim", kind: "datasheet", confidence: 1, ...(value === undefined ? {} : { value }) },
        ocv: { source: "cell sheet", kind: "datasheet", confidence: 1, value: tableValue },
      },
    }) as unknown as ElementInstance;
  expect(sourceMatches(el({ usable_kwh: 62 }, 62), def, "usable_kwh")).toBe(true);
  const changed = el({ usable_kwh: 40 }, 62);
  expect(sourceMatches(changed, def, "usable_kwh")).toBe(false);
  expect(sourceWords(changed.parameterSources!.usable_kwh, false)).toBe(
    "Datasheet, no longer matches its source (recorded for 62)",
  );
  // back to the library default the source was recorded for: it matches again
  expect(sourceMatches(el({}, 50), def, "usable_kwh")).toBe(true);
  // a source from before the value was kept: not known, so not claimed either way
  expect(sourceMatches(el({ usable_kwh: 40 }, undefined), def, "usable_kwh")).toBeNull();
  // a table: the same numbers in another key order still match; another number does not
  expect(sourceMatches(el({}, 50, { "100": 4.1, "0": 3.2 }), def, "ocv")).toBe(true);
  expect(sourceMatches(el({ ocv: { "0": 3.3, "100": 4.1 } }, 50, { "0": 3.2, "100": 4.1 }), def, "ocv")).toBe(false);
});

test("the chip beside a value names its kind only; how sure, in words, is in its tooltip (app pass 2, message 16)", () => {
  const html = renderToStaticMarkup(<SourceBadge src={{ source: "FASTSim", kind: "datasheet", confidence: 1 }} />);
  expect(html).toMatch(/>datasheet<\/span>$/);
  expect(html).toContain('title="datasheet · agrees with its source · FASTSim"');
  // a part's window shows it whole; the docked panel may cut it short (app pass 2, crowding 15)
  expect(html).toContain("whitespace-nowrap");
  expect(html).not.toContain("truncate");
  const docked = renderToStaticMarkup(<SourceBadge src={{ source: "FASTSim", kind: "datasheet", confidence: 1 }} compact />);
  expect(docked).toContain("truncate");
});
