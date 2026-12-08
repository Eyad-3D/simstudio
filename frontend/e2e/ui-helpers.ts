// Shared steps for the diagram, layout and chart checks (UX-01, UX-06,
// GUI-01, RES-03, RES-04). They run under the repo's Playwright setup
// (`npm run build && npm run test:e2e`) against the real engine. Every test
// gets a fresh browser context, so the saved layout and theme start empty,
// as on a first launch.
import { expect, type Page } from "@playwright/test";

/** Load the app, wait for the example model and for the mount-time fits
 *  (the canvas re-fits 400 and 900 ms after it mounts). */
export async function openApp(page: Page): Promise<void> {
  // a new browser context opens the example as a new copy, with an id of its
  // own and so an empty run history (runs are stored per project, RES-02);
  // as a returning user who skips the Start page (ux16-start.spec.ts)
  await page.addInitScript(() => localStorage.setItem("lightsim-open-last", "1"));
  await page.goto("/");
  await expect(page.locator(".react-flow__node").first()).toBeVisible();
  await page.waitForTimeout(1200);
}

/** Current diagram zoom (the scale of React Flow's viewport). */
export function zoomOf(page: Page): Promise<number | null> {
  return page.evaluate(() => {
    const v = document.querySelector(".react-flow__viewport");
    const m = v && getComputedStyle(v).transform.match(/matrix\(([^,]+)/);
    return m ? +(+m[1]).toFixed(3) : null;
  });
}

/** The diagram's box and its share of the window, in %. */
export function canvasShare(page: Page): Promise<{ w: number; h: number; pct: number }> {
  return page.evaluate(() => {
    const r = document.querySelector(".react-flow")!.getBoundingClientRect();
    return {
      w: Math.round(r.width),
      h: Math.round(r.height),
      pct: +(((r.width * r.height) / (innerWidth * innerHeight)) * 100).toFixed(1),
    };
  });
}

/** Whether the part named `label` covers another part's box or name, or
 *  its name covers one (each name as drawn under its box). */
export function coversAPart(page: Page, label: string): Promise<boolean> {
  return page.evaluate((label) => {
    const parts = [...document.querySelectorAll(".react-flow__node")].map((n) => ({
      name: n.querySelector("[data-node-name]")?.textContent?.trim() ?? "",
      rects: [...n.querySelectorAll("[data-node-box], [data-node-name]")].map((e) => e.getBoundingClientRect()),
    }));
    const me = parts.find((p) => p.name === label);
    if (!me) throw new Error(`no part named ${label}`);
    const hit = (a: DOMRect, b: DOMRect) => a.x < b.right && b.x < a.right && a.y < b.bottom && b.y < a.bottom;
    return parts.some((p) => p !== me && p.rects.some((r) => me.rects.some((m) => hit(m, r))));
  }, label);
}

/** Nodes on screen, overlapping pairs, and nodes not wholly inside the view. */
export function nodeLayout(page: Page): Promise<{ count: number; overlaps: number; offscreen: number }> {
  return page.evaluate(() => {
    const boxes = [...document.querySelectorAll(".react-flow__node")].map((n) => n.getBoundingClientRect());
    let overlaps = 0;
    for (let i = 0; i < boxes.length; i++)
      for (let j = i + 1; j < boxes.length; j++) {
        const a = boxes[i];
        const b = boxes[j];
        if (a.x < b.right && b.x < a.right && a.y < b.bottom && b.y < a.bottom) overlaps++;
      }
    const pane = document.querySelector(".react-flow")!.getBoundingClientRect();
    const offscreen = boxes.filter(
      (b) => b.x < pane.x || b.y < pane.y || b.right > pane.right || b.bottom > pane.bottom,
    ).length;
    return { count: boxes.length, overlaps, offscreen };
  });
}

export type NameBox = { x: number; y: number; w: number; h: number };
export interface PartName {
  text: string;
  /** the part's tooltip */
  title: string;
  /** the name as shown, and as it would be shown whole */
  box: NameBox;
  whole: NameBox;
  part: NameBox;
  cut: boolean;
  hidden: boolean;
}

/** Every part's name on the diagram: as shown, and as it would be shown whole
 *  (the cuts lifted for a moment and put back, nameRoom.ts). */
export function partNames(page: Page): Promise<PartName[]> {
  return page.evaluate(() => {
    const box = (e: Element) => {
      const r = e.getBoundingClientRect();
      return { x: r.left, y: r.top, w: r.width, h: r.height };
    };
    const nodes = [...document.querySelectorAll(".react-flow__node")].flatMap((n) => {
      const part = n.querySelector("[data-node-box]");
      const label = n.querySelector(".ss-node-label");
      const name = n.querySelector("[data-node-name]");
      return part && label && name ? [{ part, label, name }] : [];
    });
    const shown = nodes.map((n) => ({
      text: n.name.textContent ?? "",
      title: n.part.getAttribute("title") ?? "",
      box: box(n.name),
      part: box(n.part),
      cut: n.label.hasAttribute("data-name-cut"),
      hidden: n.label.hasAttribute("data-name-hidden"),
    }));
    for (const n of nodes) n.label.removeAttribute("data-name-cut");
    const whole = nodes.map((n) => box(n.name));
    nodes.forEach((n, i) => n.label.toggleAttribute("data-name-cut", shown[i].cut));
    return shown.map((s, i) => ({ ...s, whole: whole[i] }));
  });
}

/** Whether two boxes come closer than `gap` px. */
export const near = (a: NameBox, b: NameBox, gap = 0) =>
  a.x < b.x + b.w + gap && b.x < a.x + a.w + gap && a.y < b.y + b.h + gap && b.y < a.y + a.h + gap;

/** The rule for part names, as messages (empty when it holds): no two names
 *  shown overlap; a name is cut or gives way only where, shown whole, it would
 *  run into another part or name (2 px apart); its full text is then in its
 *  part's tooltip. */
export function nameRuleBroken(names: PartName[]): string[] {
  const broken: string[] = [];
  const shown = names.filter((n) => !n.hidden);
  for (let i = 0; i < shown.length; i++)
    for (let j = i + 1; j < shown.length; j++)
      if (near(shown[i].box, shown[j].box)) broken.push(`'${shown[i].text}' overlaps '${shown[j].text}'`);
  names.forEach((n, i) => {
    if (!n.cut && !n.hidden) return;
    const crowded =
      names.some((m, j) => j !== i && (near(n.whole, m.part, 2) || near(n.whole, m.whole, 2)));
    if (!crowded) broken.push(`'${n.text}' is cut though it has room`);
    if (!n.title.startsWith(n.text)) broken.push(`'${n.text}' is cut and its tooltip does not give it`);
  });
  return broken;
}

/** Height of the bottom tray (34 px when collapsed to its tabs) and of the
 *  whole model workspace. */
export function trayAndDock(page: Page): Promise<{ tray: number; dock: number }> {
  return page.evaluate(() => ({
    tray: Math.round(document.querySelector(".dv-edge-group")!.getBoundingClientRect().height),
    dock: Math.round(
      document.querySelector("[aria-label='Model workspace panels']")!.getBoundingClientRect().height,
    ),
  }));
}

/** Width of each dock group, keyed by its first tab's title. */
export function groupWidths(page: Page): Promise<Record<string, number>> {
  return page.evaluate(() =>
    Object.fromEntries(
      [...document.querySelectorAll(".dv-groupview")].map((g) => [
        g.querySelector(".dv-tab")?.textContent?.trim() ?? "",
        Math.round(g.getBoundingClientRect().width),
      ]),
    ),
  );
}

/** A dock tab by its title (the accessible name may add a problem count). */
export function dockTab(page: Page, title: string) {
  return page.locator(".dv-tab", { hasText: new RegExp(`^${title}`) }).first();
}

export async function ribbonButton(page: Page, label: string): Promise<void> {
  await page.locator("button", { hasText: new RegExp(`^${label}$`) }).first().click();
}

/** Ribbon > New, then Blank project on the Start page. */
export async function newProject(page: Page): Promise<void> {
  await ribbonButton(page, "New");
  await page.getByRole("button", { name: /^Blank project/ }).click();
  await discardIfAsked(page);
  await expect(page.locator(".react-flow__node")).toHaveCount(0);
  await page.waitForTimeout(300);
}

/** Ribbon > Open > the example whose menu entry contains `name`. */
export async function openExample(page: Page, name: string): Promise<void> {
  await ribbonButton(page, "Open");
  await page.locator("[role=menuitem]", { hasText: name }).first().click();
  await discardIfAsked(page);
  await expect(page.locator(".react-flow__node").first()).toBeVisible();
  await page.waitForTimeout(800); // the re-fit runs 120 ms later and animates for 200 ms
}

/** Answer an unsaved-work prompt (Save / Don't save / Cancel) with "Don't save". */
async function discardIfAsked(page: Page): Promise<void> {
  const discard = page.locator("button", { hasText: /^(Don.t save|Discard)/ });
  await page.waitForTimeout(300);
  if (await discard.count()) await discard.first().click();
}

/** Import a project from an in-memory file through the hidden file input. */
export async function importProject(page: Page, project: unknown): Promise<void> {
  await page
    .locator("input[type=file]")
    .first()
    .setInputFiles({ name: "project.json", mimeType: "application/json", buffer: Buffer.from(JSON.stringify(project)) });
  await discardIfAsked(page);
  await page.waitForTimeout(1500);
}

/** Drop a library part on the diagram at a pane-relative point (HTML5 DnD). */
export async function dropComponent(page: Page, name: string, x: number, y: number): Promise<void> {
  const src = page.locator(".ss-tree-row[draggable=true]", { hasText: new RegExp(`^${name}`) }).first();
  const box = (await page.locator(".react-flow__pane").first().boundingBox())!;
  const dt = await page.evaluateHandle(() => new DataTransfer());
  await src.dispatchEvent("dragstart", { dataTransfer: dt });
  const target = page.locator(".react-flow").first();
  const at = { dataTransfer: dt, clientX: box.x + x, clientY: box.y + y };
  await target.dispatchEvent("dragover", at);
  await target.dispatchEvent("drop", at);
  await page.waitForTimeout(400);
}

/** Zoom the diagram out with the mouse wheel over its middle. */
export async function wheelZoomOut(page: Page, delta = 600): Promise<void> {
  const box = (await page.locator(".react-flow").first().boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.wheel(0, delta);
  await page.waitForTimeout(300);
}
