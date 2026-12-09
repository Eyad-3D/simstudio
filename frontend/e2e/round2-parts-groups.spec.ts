// The parts list's five groups (owner, 9 Dec): closed for a new user, a
// click drops one open, the app keeps it open at the next start, and one
// button expands them all. The other tests start with every group open
// (playwright.config.ts); this one starts with nothing stored.
import { expect, test, type Page } from "@playwright/test";
import { openApp } from "./ui-helpers";

test.use({ storageState: { cookies: [], origins: [] } });

const GROUPS = ["Vehicle & road", "Electric", "Engine & fuel cell", "Driveline & wheels", "Control & signals"];
const group = (page: Page, name: string) => page.getByRole("button", { name: new RegExp(`^${name}\\s*\\d+$`) });
const parts = (page: Page) => page.locator("[data-component-id]");

test("the parts list starts as five closed groups, keeps the one left open, and Expand all opens them all", async ({
  page,
}) => {
  await openApp(page);
  for (const g of GROUPS) await expect(group(page, g)).toHaveAttribute("aria-expanded", "false");
  await expect(parts(page)).toHaveCount(0);

  await group(page, "Driveline & wheels").click();
  await expect(group(page, "Driveline & wheels")).toHaveAttribute("aria-expanded", "true");
  await expect(parts(page)).toHaveCount(10);
  await expect(page.locator("[data-component-id='mech.gearbox']")).toBeVisible();

  // open again after the app is opened again
  await page.reload();
  await expect(page.locator(".react-flow__node").first()).toBeVisible();
  await expect(group(page, "Driveline & wheels")).toHaveAttribute("aria-expanded", "true");
  await expect(parts(page)).toHaveCount(10);

  await page.getByRole("button", { name: "Expand all", exact: true }).click();
  for (const g of GROUPS) await expect(group(page, g)).toHaveAttribute("aria-expanded", "true");
  await expect(parts(page)).toHaveCount(37);
  await page.getByRole("button", { name: "Collapse all", exact: true }).click();
  await expect(parts(page)).toHaveCount(0);
});
