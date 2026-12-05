// Shared steps for the browser tests. Selectors prefer what a user sees
// (roles, labels, button text) so the tests survive styling changes.
import { expect, type Locator, type Page } from "@playwright/test";

/** Load the app and wait until the example model is drawn on the canvas. */
export async function openApp(page: Page): Promise<void> {
  // a new browser context opens the example as a new copy, with an id of its
  // own and so an empty run history (runs are stored per project, RES-02);
  // as a returning user who skips the Start page (ux16-start.spec.ts)
  await page.addInitScript(() => localStorage.setItem("lightsim-open-last", "1"));
  await page.goto("/");
  await expect(page.locator(".react-flow__node").first()).toBeVisible();
}

/** A part's parameters open in a window of their own, a pop-up page:
 *  `ask` is what asks for it (a double-click on the part, a table's Edit…
 *  button, Enter on it). Returns the window once its form is drawn. */
export async function paramWindow(page: Page, ask: () => Promise<unknown>): Promise<Page> {
  const [win] = await Promise.all([page.waitForEvent("popup"), ask()]);
  await expect(win.getByRole("textbox", { name: "Name", exact: true })).toBeVisible();
  return win;
}

/** Double-click part `label` on the diagram: its parameter window. */
export function openParams(page: Page, label: string): Promise<Page> {
  return paramWindow(page, () => page.locator(".react-flow__node", { hasText: label }).first().dblclick());
}

/** A ribbon tab: Project, Home, Simulations, Parameters, Results. */
export function ribbonTab(page: Page, name: string): Locator {
  return page.getByRole("button", { name, exact: true });
}

/** Bring a dock panel (Messages, Problems, Signal Plot, …) to the front.
 *  A tab that already shows its panel is left alone, because clicking the
 *  active tab of a collapsible panel group can fold it away. The tab's name
 *  may carry a suffix such as a problem count ("Problems (2 …)"). */
export async function showPanel(page: Page, title: string): Promise<void> {
  const name = new RegExp(`^${title.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}(?: \\(|$)`);
  const tab = page.getByRole("tab", { name }).first();
  const showing = await tab.evaluate((el) => {
    const content = el.closest(".dv-groupview")?.querySelector(".dv-content-container");
    return Boolean(el.closest(".dv-active-tab")) && (content?.getBoundingClientRect().height ?? 0) > 0;
  });
  if (!showing) await tab.click();
}

/** Charts drawn on screen with at least one line in them. A chart is a
 *  canvas, named for screen readers by what it shows ("Results chart: SOC,
 *  …; t [s] 0 to 600"). Hidden panels (such as the model workspace kept
 *  behind the Results page) can hold charts too, so only visible ones count. */
export function drawnLines(page: Page): Locator {
  return page.getByRole("img", { name: /^(Results chart|X-Y chart|Sweep chart|Signal Plot): \S/ }).filter({ visible: true });
}

/** The x range a chart shows, read from its name ("…; t [s] 120 to 240"). */
export async function xRange(chart: Locator): Promise<[number, number]> {
  const m = /(-?[\d,.]+) to (-?[\d,.]+)$/.exec((await chart.getAttribute("aria-label")) ?? "");
  if (!m) throw new Error("the chart's name has no range");
  return [Number(m[1].replace(/,/g, "")), Number(m[2].replace(/,/g, ""))];
}

/** The range of a chart's y axis for `unit`, read from its name
 *  ("Results chart: SOC, …; % 88.7 to 90.1, kW -13 to 26; t [s] 0 to 600"). */
export async function yRange(chart: Locator, unit: string): Promise<[number, number]> {
  const name = (await chart.getAttribute("aria-label")) ?? "";
  const axes = name.split("; ")[1] ?? "";
  const m = new RegExp(`(?:^|, )${unit.replace(/[.*+?^${}()|[\]\\/]/g, "\\$&")} (-?[\\d,.]+) to (-?[\\d,.]+)(?:,|$)`).exec(axes);
  if (!m) throw new Error(`the chart's name has no ${unit} axis: ${name}`);
  return [Number(m[1].replace(/,/g, "")), Number(m[2].replace(/,/g, ""))];
}

/** Open the full summary table under the chart: with one run it is folded
 *  under "All summary values", the headline numbers above the chart (RES-30). */
export async function openSummary(page: Page): Promise<Locator> {
  const all = page.locator("details").filter({ has: page.getByText(/^All summary values/) });
  if (!(await all.evaluate((d) => (d as HTMLDetailsElement).open))) await all.locator("summary").click();
  return all;
}

/** A headline number above the Results chart, by its summary label. */
export function headlineTile(page: Page, label: string): Locator {
  return page.getByLabel("Headline results").getByTitle(label, { exact: true });
}

/** Row `i` of the table of runs in Results (newest first until a heading is
 *  clicked): its tick, which draws the run, and the button that shows it first. */
export function runRow(page: Page, i: number): { row: Locator; tick: Locator; show: Locator } {
  const row = page.getByRole("region", { name: "Runs" }).locator("tbody tr").nth(i);
  return { row, tick: row.getByRole("checkbox"), show: row.getByRole("button", { name: /^Show / }) };
}

/** The runs in the table, as their labels name them ("City Cycle · 09:12:30"). */
export function runNames(page: Page): Promise<string[]> {
  return page
    .getByRole("region", { name: "Runs" })
    .getByRole("button", { name: /^Show / })
    .evaluateAll((bs) => bs.map((b) => b.getAttribute("data-run-label")!));
}

/** The global Run button in the ribbon header (runs the active case). */
export function runButton(page: Page): Locator {
  return page.getByTitle(/^Run the active case/);
}

/** The notice a run, sweep or study ends with (UX-21). */
export function finishNotice(page: Page): Locator {
  return page.getByLabel("Run finished");
}

/** A run the app refuses: a lap case, a Formula Student event or a
 *  battery built from cells, which do not run in
 *  this version yet. The run ends failed, and Problems shows the refusal
 *  with its code. */
export async function expectRefused(page: Page, code: string): Promise<void> {
  await expect(finishNotice(page)).toContainText("failed: see Messages", { timeout: 60_000 });
  await ribbonTab(page, "Home").click();
  await showPanel(page, "Problems");
  await expect(page.getByText(/^Not run/).filter({ hasText: `[${code}` }).first()).toBeVisible();
}

/** Wait for a run or sweep to end and show its results. The page stays
 *  where it was when the run ended, with a notice that offers the results
 *  (UX-21): its Show results opens the Results page. A run started on the
 *  Results page is drawn there as it goes. */
export async function showResults(page: Page, timeout = 60_000): Promise<void> {
  const search = page.getByPlaceholder("Search channels…");
  const show = finishNotice(page).getByRole("button", { name: "Show results" });
  await expect(show.or(search)).toBeVisible({ timeout });
  if (await show.isVisible()) await show.click();
  await expect(search).toBeVisible();
}

/** Run the active case and show the Results page listing its channels. */
export async function runActiveCase(page: Page): Promise<void> {
  await runButton(page).click();
  await showResults(page);
}

/** The project name in the ribbon header gains a " •" while there are
 *  unsaved changes. */
export async function expectProject(
  page: Page,
  name: string,
  { unsaved }: { unsaved: boolean },
): Promise<void> {
  if (unsaved) {
    await expect(page.getByText(`${name} •`, { exact: true })).toBeVisible();
  } else {
    await expect(page.getByText(name, { exact: true }).first()).toBeVisible();
    await expect(page.getByText(`${name} •`, { exact: true })).toHaveCount(0);
  }
}

/** Log lines in the Messages panel matching `text` (shows the panel). */
export async function logLines(page: Page, text: string | RegExp): Promise<Locator> {
  await showPanel(page, "Messages");
  return page.getByText(text);
}

/** Drag a component from the library onto the canvas, at `at` on the pane.
 *  (A part can also be added by the keyboard, addComponent, or by a click
 *  on its row and then on the diagram.) */
export async function dragComponent(page: Page, name: string, at: { x: number; y: number }) {
  const parts = page.locator(".react-flow__node");
  const before = await parts.count();
  await (await row(page, name)).dragTo(page.locator(".react-flow__pane").first(), { targetPosition: at });
  // Playwright drops a drag it decides never started (it decides on the
  // first mouse move after the press), and the drop is then lost without a
  // word: say so here rather than at a later check
  await expect(parts, `the drag of '${name}' added no part to the diagram`).toHaveCount(before + 1);
  await page.getByPlaceholder("Search components…").fill("");
}

/** Add a library part the keyboard way (Enter on its row in Components): it
 *  lands in the middle of the diagram, without a drag. */
export async function addComponent(page: Page, name: string) {
  const parts = page.locator(".react-flow__node");
  const before = await parts.count();
  await (await row(page, name)).press("Enter");
  await expect(parts).toHaveCount(before + 1);
  await page.getByPlaceholder("Search components…").fill("");
}

/** The part's row in Components, found by searching for it. */
async function row(page: Page, name: string): Promise<Locator> {
  await showPanel(page, "Components");
  await page.getByPlaceholder("Search components…").fill(name);
  return page
    .locator("[draggable=true]")
    .filter({ has: page.getByText(name, { exact: true }) })
    .first();
}

/** Pick a project from the ribbon's Open menu by its exact name (an entry
 *  also shows when it was saved, or its file, and its description). */
export async function openFromMenu(page: Page, name: string): Promise<void> {
  await ribbonTab(page, "Home").click();
  await page.getByRole("button", { name: "Open", exact: true }).click();
  await page
    .getByRole("menuitem")
    .filter({ has: page.getByText(name, { exact: true }) })
    .click();
}

/** Select an element through the Elements tree and show its Properties. */
export async function selectElement(page: Page, label: string): Promise<void> {
  await showPanel(page, "Elements");
  await page
    .locator("button.ss-tree-row")
    .filter({ has: page.getByText(label, { exact: true }) })
    .first()
    .click();
  await showPanel(page, "Properties");
}
