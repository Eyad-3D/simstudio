// Interface round 2, item 7: a library part's tooltip is four short lines
// that can be read while the pointer rests there: its name, one sentence,
// its ports in brief and where the rest is. The full description is in the
// part's window and Help; how to add a part is at the foot of the panel.
import { expect, test } from "@playwright/test";
import { openApp } from "./ui-helpers";

test("a library part's tooltip: its name, one sentence, its ports, and where the rest is", async ({ page }) => {
  await openApp(page);
  await expect(page.locator("[data-component-id='motor.emotor']")).toHaveAttribute(
    "title",
    [
      "E-Motor",
      "An electric motor with its inverter: it drives a shaft from electric power and recovers energy when it brakes (recuperation).",
      "Ports: + and −, shaft, Traction Command in; speed, torque, power, losses out.",
      "More: double-click a placed part, then Help.",
    ].join("\n"),
  );
  // every part of the library says it the same way, without the long text
  const tips = await page
    .locator("[data-component-id]")
    .evaluateAll((rows) => rows.map((r) => [r.textContent ?? "", r.getAttribute("title") ?? ""]));
  expect(tips.length).toBeGreaterThan(30);
  for (const [row, tip] of tips) {
    const lines = tip.split("\n");
    expect(lines, row).toHaveLength(4);
    expect(row.startsWith(lines[0]), tip).toBe(true);
    expect(lines[2], row).toMatch(/^Ports: \S/);
    expect(tip.length, row).toBeLessThan(330);
  }
  // how to add a part is still said, once, at the foot of the panel
  await expect(page.getByText(/double-click to add; or click a part, then the diagram\.$/)).toBeVisible();
});
