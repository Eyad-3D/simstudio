// App pass 2, defect 26: at 1366 × 768 the Simulations ribbon's "Cases"
// caption fell half below the band, under the First steps bar. On every
// ribbon page each group's caption is wholly inside the band, under its
// group's controls.
import { expect, test } from "@playwright/test";
import { openApp, ribbonTab } from "./app";

test.use({ viewport: { width: 1366, height: 768 } });

test("every ribbon group's caption is inside the band, under its controls", async ({ page }) => {
  await openApp(page);
  for (const name of ["Project", "Home", "Simulations", "Parameters", "Results"]) {
    await ribbonTab(page, name).click();
    const band = page.locator("[data-ribbon-band]");
    await expect(band).toBeVisible();
    const bad = await band.evaluate((b) => {
      const box = b.getBoundingClientRect();
      return [...b.querySelectorAll("[data-ribbon-group]")].flatMap((g) => {
        const cap = g.querySelector("[data-ribbon-caption]")!.getBoundingClientRect();
        const body = g.firstElementChild!.getBoundingClientRect();
        const label = g.querySelector("[data-ribbon-caption]")!.textContent;
        return cap.top < box.top || cap.bottom > box.bottom + 0.5 || body.bottom > cap.top + 0.5
          ? [`${label}: caption ${cap.top}-${cap.bottom}, controls to ${body.bottom}, band ${box.top}-${box.bottom}`]
          : [];
      });
    });
    expect(bad, name).toEqual([]);
  }
});
