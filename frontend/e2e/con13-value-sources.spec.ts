// CON-13: where each parameter value comes from, shown and recorded in Properties.
import { expect, test } from "@playwright/test";
import { openApp, showPanel } from "./app";

test("CON-13: the example's values show their source, and a new one can be recorded", async ({ page }) => {
  await openApp(page);
  await page.locator(".react-flow__node", { hasText: "Vehicle" }).first().click();
  await showPanel(page, "Properties");
  const sources = page.getByTestId("value-sources");
  // mass, Cd and frontal area come from FASTSim's Cupra Born file
  await expect(sources.locator("summary")).toHaveText(/^Value sources: 3 of \d+ recorded, \d+ at the library default$/);
  await expect(page.getByLabel(/^Source: datasheet · agrees with its source/).first()).toBeVisible();
  await sources.locator("summary").click();
  await sources.getByLabel("Parameter to record a source for").selectOption({ label: "Wheelbase" });
  await sources.getByLabel("Source", { exact: true }).fill("Workshop drawing, 2026-10-07");
  await sources.getByLabel("Kind of source").selectOption("measured");
  await sources.getByLabel("Confidence").selectOption("2");
  await sources.getByRole("button", { name: "Save source" }).click();
  await expect(sources.locator("summary")).toHaveText(/^Value sources: 4 of \d+ recorded/);
  await expect(sources.getByText("Measured, source and method checked")).toBeVisible();
  await sources.getByRole("button", { name: "Forget the source of Wheelbase" }).click();
  await expect(sources.locator("summary")).toHaveText(/^Value sources: 3 of /);
});

test("app pass 2, defect 12: a sourced value changed since says it no longer matches its source", async ({ page }) => {
  await openApp(page);
  await page.locator(".react-flow__node", { hasText: "Vehicle" }).first().click();
  await showPanel(page, "Properties");
  const mass = page.locator('[data-properties-panel] input[aria-label="Vehicle Mass"]');
  await mass.fill("2500");
  await mass.press("Enter");
  await expect(page.getByLabel(/^Source: datasheet · no longer matches its source \(recorded for \d/).first()).toBeVisible();
  const sources = page.getByTestId("value-sources");
  await sources.locator("summary").click();
  await expect(sources.getByText(/^Datasheet, no longer matches its source \(recorded for \d/)).toBeVisible();
});
