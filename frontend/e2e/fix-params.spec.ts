// Layout fixes found by using the app (app-pass report): a value's help card
// never lies over its row's error (#12), a choice box shows its whole choice
// (#16), and a parameter's whole name shows in its part's window (#26;
// the docked panel keeps one line, GUI-34).
import { expect, test, type Locator } from "@playwright/test";
import { openApp, openParams, paramWindow, selectElement } from "./app";

/** Whether the element at the centre of `l` is `l` itself or inside it (nothing lies over it). */
const onTop = (l: Locator) =>
  l.evaluate((el) => {
    const r = el.getBoundingClientRect();
    const top = el.ownerDocument.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
    return !!top && (top === el || el.contains(top));
  });

test("#12: a value typed out of its limits shows its error, with no help card over it or the rows below", async ({ page }) => {
  await openApp(page);
  const win = await openParams(page, "E-Motor");
  const field = win.locator('tr[data-param="torque_scale_pct"] input');
  await field.click();
  await field.fill("-50");
  await field.press("Enter");
  await win.mouse.move(5, 5);
  const error = win.getByRole("alert").filter({ hasText: "Torque Scale must be above 0" });
  await expect(error).toBeVisible();
  await expect(win.locator(".ss-help-card:popover-open")).toHaveCount(0);
  expect(await onTop(error)).toBe(true);
  // the names of the rows below stay readable
  expect(await onTop(win.locator('tr[data-param="speed_scale_pct"] td').first())).toBe(true);
});

test("app pass 2 #15: a part's window shows a value's source tag whole, and a port's unit box fits the unit chosen", async ({ page }) => {
  await openApp(page);
  // (the node named exactly Vehicle, not Vehicle Monitor or Vehicle Task)
  let win = await paramWindow(page, () => page.locator(".react-flow__node").filter({ hasText: /^Vehicle$/ }).dblclick());
  const tag = win.locator('tr[data-param="mass_kg"] [data-testid="source-badge"]');
  await expect(tag).toHaveText("datasheet");
  expect(await tag.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await win.close();
  // the ports of a Monitor (a Script's are the same editor)
  win = await openParams(page, "Vehicle Monitor");
  const boxes = win.getByRole("combobox", { name: /^Unit of / });
  expect(await boxes.count()).toBeGreaterThan(1);
  const fit = await boxes.evaluateAll((els) =>
    els.map((el) => {
      const box = el as HTMLSelectElement;
      const ctx = box.ownerDocument.createElement("canvas").getContext("2d")!;
      const s = getComputedStyle(box);
      ctx.font = `${s.fontWeight} ${s.fontSize} ${s.fontFamily}`;
      return box.getBoundingClientRect().width >= ctx.measureText(box.options[box.selectedIndex].text).width + 16;
    }),
  );
  expect(fit.every(Boolean)).toBe(true);
});

test("#16: a choice box is wide enough for its longest choice", async ({ page }) => {
  await openApp(page);
  const win = await openParams(page, "Differential");
  const type = win.getByRole("combobox", { name: "Type", exact: true });
  await type.selectOption("Limited-slip");
  // the box is at least as wide as its longest choice's text (and its arrow)
  const fits = await type.evaluate((el: HTMLSelectElement) => {
    const ctx = document.createElement("canvas").getContext("2d")!;
    const s = getComputedStyle(el);
    ctx.font = `${s.fontWeight} ${s.fontSize} ${s.fontFamily}`;
    const longest = Math.max(...[...el.options].map((o) => ctx.measureText(o.text).width));
    return el.getBoundingClientRect().width >= longest + 16;
  });
  expect(fits).toBe(true);
});

test.describe("at 1366 x 768", () => {
  test.use({ viewport: { width: 1366, height: 768 } });

  test("#26, round 2 item 5: the narrow docked panel shows a name whole above its value, under the window's sections; the window shows it whole", async ({ page }) => {
    await openApp(page);
    await selectElement(page, "E-Motor");
    // docked: the name on a line of its own, nothing cut, the value under it
    const panel = page.locator("[data-properties-panel]");
    const docked = panel.locator('tr[data-param="max_speed_rpm"] td').first().locator("span").first();
    await expect(docked).toHaveText("Maximum Speed (0 = full-load curve's last point)");
    expect(await docked.evaluate((el) => el.scrollWidth <= el.clientWidth + 1 && el.scrollHeight <= el.clientHeight + 1)).toBe(true);
    const name = (await docked.boundingBox())!;
    const field = (await panel.locator('tr[data-param="max_speed_rpm"] input').boundingBox())!;
    expect(name.y + name.height).toBeLessThanOrEqual(field.y + 1);
    // the ports: one line, opened with a click
    await panel.getByTestId("part-ports").locator("summary").click();
    const port = panel.getByTitle("Positive Terminal (+)");
    await expect(port).toHaveText("Positive Terminal (+)");
    // the battery: the window's headings, Advanced folded
    await selectElement(page, "HV Battery Pack");
    await expect(panel.locator("details.ss-param-section > summary")).toHaveText([
      "Capacity and charge",
      "Voltage and resistance",
      "Limits",
      "Advanced",
    ]);
    await expect(panel.locator("details.ss-param-section", { has: page.locator("summary", { hasText: "Advanced" }) })).not.toHaveAttribute("open");
    // the window, which has the room: the whole name, nothing cut
    const win = await openParams(page, "E-Motor");
    const whole = win.locator('tr[data-param="max_speed_rpm"] td').first().locator("span").first();
    expect(await whole.evaluate((el) => el.scrollWidth <= el.clientWidth + 1 && el.scrollHeight <= el.clientHeight + 1)).toBe(true);
  });
});

test("app pass 2 #25: a part whose values and choices are all short (the Wheel) keeps a gap between each field and its unit", async ({ page }) => {
  await openApp(page);
  const win = await openParams(page, "Wheel RL");
  // from each field"s right edge to its unit"s text: the value column was
  // 5.5rem, 71.5 px at the 13 px root, narrower than a 72 px number field
  const gaps = await win.locator(".ss-param-sections tr[data-param]").evaluateAll((rows) =>
    rows.flatMap((tr) => {
      const [, value, unit] = tr.querySelectorAll("td");
      const field = value?.querySelector("input, select");
      if (!field || !unit?.textContent?.trim()) return [];
      const text = tr.ownerDocument.createRange();
      text.selectNodeContents(unit);
      return [text.getBoundingClientRect().left - field.getBoundingClientRect().right];
    }),
  );
  expect(gaps.length).toBeGreaterThan(5);
  for (const gap of gaps) expect(gap).toBeGreaterThanOrEqual(6);
});
