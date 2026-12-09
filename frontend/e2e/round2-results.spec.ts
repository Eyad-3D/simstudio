// Interface round 2 (owner, 8 Dec): the Results page on a laptop screen.
import { expect, test, type Page } from "@playwright/test";
import { openApp, openFromMenu, ribbonTab, runActiveCase, showPanel, showResults } from "./app";
import { importProject } from "./ui-helpers";

/** Sweep the Vehicle's mass over `steps` values (as STU-03 does). */
async function sweepVehicleMass(page: Page, steps: number): Promise<void> {
  await ribbonTab(page, "Home").click();
  await showPanel(page, "Cases & Parameters");
  const sweepElement = page.locator("select", { has: page.locator("option", { hasText: "Element…" }) }).nth(1);
  await sweepElement.selectOption({ label: "Vehicle" });
  await page.locator("input[type=number][max='200']").fill(String(steps));
  await page.getByRole("button", { name: `Run sweep (${steps})` }).click();
  await showResults(page);
}

test("round 2 #1: the verdict takes one line, and how the expected value was worked out is a fold", async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await openApp(page);
  await openFromMenu(page, "Battery Electric Car");
  await ribbonTab(page, "Results").click();
  // the hot day's stored result, whose expected value is a hand calculation
  await page.getByRole("region", { name: "Runs" }).getByRole("button", { name: /^Show .*hot day/ }).click();
  const strip = page.getByRole("region", { name: "Expected values" }).first();
  const verdict = strip.locator("li", { hasText: "Consumption" });
  const fold = verdict.locator("details");
  await expect(fold.locator("summary")).toHaveText("How 16.78 was worked out");
  const note = fold.getByText(/^Hand calculation: the WLTC case/);
  await expect(note).toBeHidden();
  // the verdict and the fold's label share one line
  expect((await verdict.boundingBox())!.height).toBeLessThan(24);
  // the hand calculations stay as they were
  await expect(strip).toContainText("Hand calculations: 2 passed");
  await fold.locator("summary").click();
  await expect(note).toBeVisible();
});

test("round 2 #2: several runs on one chart: each run named once, the chart gets the room", async ({ page }) => {
  const n = Date.now() % 100000;
  await page.setViewportSize({ width: 1366, height: 768 });
  await openApp(page);
  const example = await (await page.request.get("/api/examples/bev-car")).json();
  example.cases[0].duration = 60;
  await importProject(page, { ...example, id: `e2e-round2-${n}`, name: `E2E round 2 ${n}` });
  await runActiveCase(page); // a run of the case, the baseline below
  await sweepVehicleMass(page, 5);
  await page.getByRole("button", { name: "Overlay family" }).click();

  // the baseline drawn faint, as a stored result is by default
  const baseline = page.locator("select", { has: page.locator("option", { hasText: /^Previous run of this case/ }) });
  const plain = await baseline.locator("option", { hasText: /^City Cycle · \d\d:\d\d/ }).first().getAttribute("value");
  await baseline.selectOption(plain!);

  // the key: each run once, by its colour, the baseline last
  const key = page.getByRole("group", { name: "Chart key" });
  const runs = key.getByRole("list", { name: "Runs" }).getByRole("listitem");
  await expect(runs).toHaveCount(6);
  expect(new Set(await runs.allTextContents()).size).toBe(6);
  await expect(runs.last()).toHaveText(/^baseline · /);
  // no legend row per run and channel: the chart gets the room
  await expect(page.locator(".u-legend")).toHaveCount(0);
  const chart = page.getByRole("img", { name: /^Results chart: / });
  expect((await chart.locator("canvas").boundingBox())!.height).toBeGreaterThan(180);

  // each channel once, by its line style, in the order the channels were ticked
  const styles = key.getByRole("list", { name: "Channels" }).getByRole("listitem");
  const ticked = await styles.allTextContents();
  const soc = page.getByRole("checkbox", { name: /^SOC/ });
  await soc.uncheck();
  await soc.check();
  await expect(styles).toHaveText([...ticked.filter((s) => s !== "SOC"), "SOC"]);
  await expect(styles.first().locator("line")).not.toHaveAttribute("stroke-dasharray", /./);
  await expect(styles.nth(1).locator("line")).toHaveAttribute("stroke-dasharray", "5 3");

  // each run's values under the pointer: in the Cursors' table
  await page.getByRole("button", { name: "Cursors" }).click();
  await expect(page.getByRole("region", { name: "Cursor measurements" }).getByRole("row", { name: / · SOC/ })).toHaveCount(6);
});
