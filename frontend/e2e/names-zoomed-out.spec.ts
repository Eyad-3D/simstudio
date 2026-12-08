// Part names keep 12 px on screen, so on a zoomed-out diagram a name takes
// more room than its part. App pass 2 saw names run into each other at 39 to
// 50 % ("Node FLWheel FL"); the one-line cut that followed then cut every
// name at 50 % and below, also with free room beside it ("Whee…", "Brake…").
// Now a name is cut (one line, "…") only where, shown whole, it would run into
// another part or name, and no two names overlap, from the fit zoom down to
// the smallest zoom. A cut name's full text is in its part's tooltip.
import { expect, test, type Page } from "@playwright/test";
import { dockTab, nameRuleBroken, openApp, openExample, partNames, zoomOf } from "./ui-helpers";

test.use({ viewport: { width: 1366, height: 768 } });

const EXAMPLES = ["Battery Electric Car", "Efficient Electric Sedan", "P2 Hybrid Car", "FS Electric"];

async function check(page: Page, where: string) {
  await page.waitForTimeout(500); // a zoom animates for 200 ms; the names follow a frame later
  const names = await partNames(page);
  expect(names.length, where).toBeGreaterThan(15);
  expect(nameRuleBroken(names), where).toEqual([]);
  return names;
}

test("part names: whole where there is room, cut where not, never overlapping", async ({ page }) => {
  test.setTimeout(180_000);
  await openApp(page);
  await dockTab(page, "Messages").click(); // the tray open: a smaller diagram
  const zoom = page.getByLabel("Zoom", { exact: true });
  for (const example of EXAMPLES) {
    await openExample(page, example);
    await zoom.selectOption("fit");
    await check(page, `${example} at its fit zoom`);
    await zoom.selectOption("0.5");
    const half = await check(page, `${example} at 50 %`);
    // the defect: at 50 % every name was cut; most have room beside them
    expect(half.filter((n) => !n.cut && !n.hidden).length, `${example}: whole names at 50 %`).toBeGreaterThan(
      half.length / 2,
    );
    await page.getByTitle("Zoom out").click(); // about 42 %
    await check(page, `${example} at ${Math.round((await zoomOf(page))! * 100)} %`);
    for (let i = 0; i < 12 && (await zoomOf(page))! > 0.151; i++) await page.getByTitle("Zoom out").click();
    expect(await zoomOf(page)).toBeCloseTo(0.15, 2);
    await check(page, `${example} at the smallest zoom`);
  }
});

test("the selected part's name is whole, and the names beside it make room", async ({ page }) => {
  await openApp(page);
  await openExample(page, "P2 Hybrid Car");
  await page.getByLabel("Zoom", { exact: true }).selectOption("0.5");
  await page.waitForTimeout(500);
  const part = page.locator(".react-flow__node", { hasText: "Hybrid Control Unit" });
  await part.locator("[data-node-box]").click();
  await page.waitForTimeout(300);
  const names = await check(page, "the hybrid at 50 % with a part selected");
  const selected = names.find((n) => n.text === "Hybrid Control Unit")!;
  expect(selected.cut || selected.hidden).toBe(false);
  // the whole name is the part's tooltip
  await expect(page.locator("[data-node-box][title^='Hybrid Control Unit (']")).toHaveCount(1);
});
