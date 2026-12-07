// Results-side defects the second pass through the app found (app pass 2,
// 7 Dec), each checked where a person sees it.
import { expect, test } from "@playwright/test";
import { openApp, ribbonTab } from "./app";

test("app pass 2 #7: the X axis box keeps its width when Distance is off", async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await openApp(page);
  // the example's stored result is shown at once
  await ribbonTab(page, "Results").click();
  const x = page.getByLabel("X axis");
  await expect(x).toBeVisible();
  // a short option; why Distance is off is in the tooltip
  await expect(x.locator("option[value=distance]")).toHaveText("Distance");
  expect((await x.boundingBox())!.width).toBeLessThan(160);
});
