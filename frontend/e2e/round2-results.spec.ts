// Interface round 2 (owner, 8 Dec): the Results page on a laptop screen.
import { expect, test } from "@playwright/test";
import { openApp, openFromMenu, ribbonTab } from "./app";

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
