// CON-06: one-click vehicle tests on the model as it is.
import { expect, test } from "@playwright/test";
import { openApp, ribbonTab } from "./app";

test("CON-06: chosen vehicle tests give their figures and what limits the top speed", async ({ page }) => {
  await openApp(page);
  await ribbonTab(page, "Simulations").click();
  await page.getByRole("button", { name: "Vehicle tests" }).click();
  const dialog = page.getByRole("dialog", { name: "Vehicle tests" });
  for (const name of ["Consumption and range at 50, 90 and 120 km/h", "Steepest grade at 30 km/h", "Virtual coast-down: road load A, B, C", "80-120 km/h"]) {
    await dialog.getByRole("checkbox", { name }).uncheck();
  }
  await dialog.getByRole("button", { name: "Run the tests" }).click();
  await expect(dialog.getByRole("cell", { name: "0-100 km/h", exact: true })).toBeVisible({ timeout: 60_000 });
  await expect(dialog.getByText("limited by E-Motor's maximum speed (16,000 1/min)")).toBeVisible();
  await expect(dialog.getByRole("cell", { name: /^7\.1\d* s$/ })).toBeVisible();
  // a real click on the middle of Close closes it: the bottom panel's
  // splitter lay over the dialog (app pass 2, defect 17)
  await dialog.getByRole("button", { name: "Close" }).click({ timeout: 5000 });
  await expect(dialog).toHaveCount(0);
  // opened again on the unchanged model: the same figures, with their time,
  // and the same tests chosen (app pass 2, slow task 10)
  await page.getByRole("button", { name: "Vehicle tests" }).click();
  await expect(dialog.getByRole("cell", { name: /^7\.1\d* s$/ })).toBeVisible();
  await expect(dialog.getByText(/^Run at \d{1,2}:\d{2}.* on the model as it is now\.$/)).toBeVisible();
  await expect(dialog.getByRole("checkbox", { name: "80-120 km/h" })).not.toBeChecked();
  await dialog.getByRole("button", { name: "Close" }).click();
  // a changed model: the figures no longer hold, so they are gone
  await ribbonTab(page, "Home").click();
  await page.locator("[data-component-id]", { hasText: "Power Consumer" }).first().click();
  await page.keyboard.press("Enter");
  await ribbonTab(page, "Simulations").click();
  await page.getByRole("button", { name: "Vehicle tests" }).click();
  await expect(dialog.getByRole("cell", { name: "0-100 km/h", exact: true })).toHaveCount(0);
  await expect(dialog.getByText(/^Run at /)).toHaveCount(0);
});
