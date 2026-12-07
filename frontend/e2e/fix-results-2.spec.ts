// Results-side defects the second pass through the app found (app pass 2,
// 7 Dec), each checked where a person sees it.
import { expect, test } from "@playwright/test";
import { openApp, openFromMenu, ribbonTab, runActiveCase, runButton, showPanel } from "./app";

test("app pass 2 #7: the X axis box keeps its width when Distance is off", async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await openApp(page);
  // (the project the app starts with has no runs: Results has no chart)
  // an example opened from the menu shows its stored result at once; the
  // FS acceleration's keeps the speed, not the distance driven
  await openFromMenu(page, "FS Electric (generic)");
  await ribbonTab(page, "Results").click();
  const x = page.getByLabel("X axis");
  await expect(x).toBeVisible();
  // Distance is off, with a short option; why is in the tooltip
  const distance = x.locator("option[value=distance]");
  await expect(distance).toBeDisabled();
  await expect(distance).toHaveText("Distance");
  await expect(x).toHaveAttribute("title", /Distance is off/);
  expect((await x.boundingBox())!.width).toBeLessThan(160);
});

test("app pass 2 #23: coming back to Messages shows the newest message", async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 600 });
  await openApp(page);
  // a few messages read from the panel's top, as before
  await showPanel(page, "Messages");
  const clear = page.getByTitle("Clear messages");
  await clear.click();
  await openFromMenu(page, "Efficient Electric Sedan");
  await showPanel(page, "Messages");
  const first = clear.locator("xpath=../..").locator(".flex-col-reverse > div > div").first();
  await expect(first).toBeVisible();
  expect((await first.boundingBox())!.y - (await clear.boundingBox())!.y).toBeLessThan(60);
  // more messages than the panel holds
  for (const name of ["P2 Hybrid Car", "FS Electric (generic)", "Battery Electric Car", "P2 Hybrid Car"])
    await openFromMenu(page, name);
  await showPanel(page, "Messages");
  await showPanel(page, "Problems");
  await showPanel(page, "Messages");
  await expect(page.getByText(/^Example 'P2 Hybrid Car' opened as a copy/).last()).toBeInViewport();
});

test("app pass 2 crowding 4: the result cards show their change whole, under the label Estimates", async ({ page }) => {
  test.setTimeout(180_000);
  await page.setViewportSize({ width: 1366, height: 768 });
  await openApp(page);
  await openFromMenu(page, "FS Electric (generic)");
  // a run of the first case (Acceleration 75 m), against its stored result
  await runActiveCase(page);
  await expect(runButton(page)).toBeEnabled({ timeout: 150_000 });
  const cards = page.getByRole("definition").filter({ hasText: "vs baseline" }).filter({ visible: true });
  await expect(cards.first()).toBeVisible();
  const cut = await page.locator("dl[aria-label='Headline results'] .truncate").evaluateAll((els) =>
    els.filter((e) => e.textContent?.includes("vs baseline") && e.scrollWidth > e.clientWidth).map((e) => e.textContent),
  );
  expect(cut).toEqual([]);
  // the word labels the row: it stands before the cards
  const label = page.getByTitle(/results are estimates/).filter({ hasText: /^Estimates$/ });
  const row = page.locator("dl[aria-label='Headline results']").filter({ visible: true });
  expect((await label.boundingBox())!.x).toBeLessThan((await row.boundingBox())!.x);
});
