// The parts list's five groups (owner, 9 Dec): all closed at first, a click
// drops one open and closes it again, one button expands or collapses them
// all, the open ones are read back at the next start, and a search shows its
// parts whatever is closed.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it } from "vitest";
import libraryJson from "../../data/componentLibrary.json";
import { PARTS_GROUPS_KEY } from "../../storageKeys";
import { useProjectStore } from "../../store/projectStore";
import type { ComponentDef } from "../../types";
import { ComponentsPanel } from "./ComponentsPanel";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const json = libraryJson as unknown as { components: ComponentDef[]; awaitingEngine?: ComponentDef[] };
const library = [...json.components, ...(json.awaitingEngine ?? [])];
const GROUPS = ["Vehicle & road", "Electric", "Engine & fuel cell", "Driveline & wheels", "Control & signals"];

let root: Root | null = null;
beforeEach(() => {
  localStorage.clear();
  useProjectStore.setState({ library, cycles: [] });
});
afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = "";
});
function panel() {
  const host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  act(() => root!.render(<ComponentsPanel />));
  return host;
}
const headings = (host: HTMLElement) => [...host.querySelectorAll<HTMLButtonElement>("button[aria-expanded]")];
const heading = (host: HTMLElement, name: string) => headings(host).find((b) => b.textContent!.startsWith(name))!;
const rows = (host: HTMLElement) => [...host.querySelectorAll("[data-component-id]")].map((r) => r.getAttribute("data-component-id"));
const all = (host: HTMLElement) => host.querySelector<HTMLButtonElement>('button[aria-label$=" all"]')!;
const click = (b: HTMLElement) => act(() => b.click());
const stored = () => JSON.parse(localStorage.getItem(PARTS_GROUPS_KEY) ?? "null") as string[] | null;

it("starts as five closed groups, in order, with every part in one of them", () => {
  const host = panel();
  expect(headings(host).map((b) => b.textContent!.replace(/\d+$/, ""))).toEqual(GROUPS);
  expect(headings(host).every((b) => b.getAttribute("aria-expanded") === "false")).toBe(true);
  expect(rows(host)).toEqual([]);
  expect(all(host).getAttribute("aria-label")).toBe("Expand all");
  expect(new Set(library.map((d) => d.category))).toEqual(new Set(GROUPS));
});

it("a click drops a group open in its order, another closes it; several can be open", () => {
  const host = panel();
  click(heading(host, "Vehicle & road"));
  expect(rows(host)).toEqual(["vehicle.body", "driver.driver", "signal.driving_task", "signal.road_profile", "track.lap", "boundary.ambient"]);
  click(heading(host, "Engine & fuel cell"));
  expect(rows(host)).toHaveLength(10);
  expect(stored()).toEqual(["Vehicle & road", "Engine & fuel cell"]);
  click(heading(host, "Vehicle & road"));
  expect(rows(host)).toEqual(["engine.combustion", "fuel.tank", "fuelcell.stack", "fuel.h2_tank"]);
  expect(heading(host, "Vehicle & road").getAttribute("aria-expanded")).toBe("false");
});

it("Expand all opens every group and becomes Collapse all, which closes them", () => {
  const host = panel();
  click(heading(host, "Electric"));
  click(all(host));
  expect(rows(host)).toHaveLength(library.length);
  expect(all(host).getAttribute("aria-label")).toBe("Collapse all");
  expect(all(host).title).toBe("Collapse all");
  click(all(host));
  expect(rows(host)).toEqual([]);
  expect(stored()).toEqual([]);
  expect(all(host).getAttribute("aria-label")).toBe("Expand all");
});

it("the groups left open are open again at the next start", () => {
  localStorage.setItem(PARTS_GROUPS_KEY, JSON.stringify(["Control & signals", "No such group"]));
  const host = panel();
  expect(heading(host, "Control & signals").getAttribute("aria-expanded")).toBe("true");
  expect(rows(host)).toEqual([
    "signal.constant", "signal.script", "control.pid", "control.traction", "signal.lookup",
    "signal.map", "signal.monitor", "signal.fmu", "container.system",
  ]);
  // something unreadable stored: all closed
  act(() => root?.unmount());
  localStorage.setItem(PARTS_GROUPS_KEY, "{not json");
  expect(rows(panel())).toEqual([]);
});

it("a search shows the parts it finds, whatever is closed", () => {
  const host = panel();
  const search = host.querySelector<HTMLInputElement>('input[aria-label="Search components"]')!;
  act(() => {
    const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
    set.call(search, "brake");
    search.dispatchEvent(new Event("input", { bubbles: true }));
  });
  expect(rows(host)[0]).toBe("mech.brake");
  expect(heading(host, "Driveline & wheels").getAttribute("aria-expanded")).toBe("true");
});
