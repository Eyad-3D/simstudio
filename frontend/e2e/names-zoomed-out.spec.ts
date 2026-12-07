// App pass 2, crowding 12: zoomed out to fit a big model, part names ran into
// each other ("Node FLWheel FL", "Vehicle Ta" under the next name). At 50 %
// and below a name keeps one line and never takes more room on the diagram than its
// part and a small gap; the full name is in the part's tooltip.
import { expect, test } from "@playwright/test";
import { openApp, openFromMenu } from "./app";

test.use({ viewport: { width: 1366, height: 768 } });

type Box = { x: number; y: number; width: number; height: number };
const overlap = (a: Box, b: Box) =>
  a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

test("the hybrid's part names do not overlap at its fit zoom or at 50 %", async ({ page }) => {
  await openApp(page);
  await openFromMenu(page, "P2 Hybrid Car");
  await expect(page.locator(".react-flow__node", { hasText: "Hybrid Control Unit" })).toHaveCount(1);
  for (const zoom of ["fit", "0.5"]) {
    await page.getByLabel("Zoom", { exact: true }).selectOption(zoom);
    await page.waitForTimeout(600);
    const names = (await page.locator("[data-node-name]").evaluateAll((ns) =>
      ns.map((n) => ({ text: n.textContent ?? "", box: n.getBoundingClientRect().toJSON() })),
    )) as { text: string; box: Box }[];
    expect(names.length).toBeGreaterThan(20);
    for (let i = 0; i < names.length; i++)
      for (let j = i + 1; j < names.length; j++)
        expect(overlap(names[i].box, names[j].box), `'${names[i].text}' and '${names[j].text}' at ${zoom}`).toBe(false);
    // at 50 % one line each, still readable; at the fit zoom (63 % in this
    // window) the names are whole, on one or two lines
    if (zoom === "0.5")
      for (const n of names) expect(n.box.height, `'${n.text}' on one line at ${zoom}`).toBeLessThan(18);
  }
  // the whole name is the part's tooltip
  await expect(page.locator("[data-node-box][title^='Hybrid Control Unit (']")).toHaveCount(1);
});
