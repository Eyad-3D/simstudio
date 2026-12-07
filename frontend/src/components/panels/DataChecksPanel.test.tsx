import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, expect, it, vi } from "vitest";
import { useProjectStore } from "../../store/projectStore";
import { useUIStore } from "../../store/uiStore";
import libraryJson from "../../data/componentLibrary.json";
import type { ComponentDef, Project, SimRun } from "../../types";
import { DataBusPanel } from "./DataBusPanel";
import { DataChecksPanel } from "./DataChecksPanel";
import { MessagesPanel } from "./MessagesPanel";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
// jsdom lays nothing out (Messages scrolls to its last line)
Element.prototype.scrollIntoView = () => {};
const libraryById = Object.fromEntries(
  (libraryJson as { components: ComponentDef[] }).components.map((d) => [d.id, d]),
);

let root: Root | null = null;
afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = "";
  useProjectStore.setState({ project: null, dataChecks: null, checksError: null, refused: null, runs: [], messages: [] });
  vi.restoreAllMocks();
});
async function show(node: React.ReactNode) {
  const host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  await act(async () => root!.render(node));
  return host;
}

const project = (mass: number): Project => ({
  id: "p",
  name: "P",
  systems: [
    {
      id: "root",
      name: "P",
      parentId: null,
      elements: [
        { id: "el-1", componentDefId: "vehicle.body", label: "Vehicle", position: { x: 0, y: 0 }, parameterOverrides: { mass_kg: mass } },
      ],
      connections: [],
    },
  ],
  dataBusConnections: [],
  cases: [{ id: "c", name: "City", duration: 10, timeStep: 0.1 }],
});

it("says the Data Checks could not run, and why, instead of a clean '0 errors'", async () => {
  useProjectStore.setState({ project: project(1500), dataChecks: null, checksError: "the engine could not be reached" });
  const host = await show(<DataChecksPanel />);
  expect(host.textContent).toContain("The Data Checks could not run: the engine could not be reached");
  expect(host.textContent).toContain("Nothing has been checked yet");
  expect(host.textContent).toContain("Not checked");
  expect(host.textContent).not.toContain("0 errors");
  expect(host.textContent).not.toContain("Not checked yet. The model is checked by itself");

  // with earlier checks: they stay listed, said to be from the last check that ran
  act(() => useProjectStore.setState({ dataChecks: [{ level: "warning", text: "Brake has no Brake Command signal." }] }));
  expect(host.textContent).toContain("The rows below are from the last check that ran.");
  expect(host.textContent).toContain("Brake has no Brake Command signal.");
  // and the notice goes once they run again
  act(() => useProjectStore.setState({ checksError: null }));
  expect(host.querySelector("[role=alert]")).toBeNull();
});

it("marks the last run's problems once the model has changed since that run", async () => {
  const before = project(1500);
  const run: SimRun = {
    id: "r",
    caseId: "c",
    caseName: "City",
    startedAt: 0,
    status: "failed",
    snapshot: { project: before, case: before.cases[0], appVersion: null, liveEdits: [] },
    result: { caseId: "c", status: "failed", channels: [], summary: [], messages: [{ level: "error", text: "'Vehicle' stalled." }] },
  };
  useProjectStore.setState({ project: before, dataChecks: [], runs: [run], libraryById });
  const host = await show(<DataChecksPanel />);
  expect(host.textContent).toContain("'Vehicle' stalled.");
  expect(host.textContent).toContain("Last run: City");
  expect(host.textContent).not.toContain("model changed since");
  // the model as the run had it, edited: the row may be fixed, or not
  act(() => useProjectStore.setState({ project: project(1200) }));
  expect(host.textContent).toContain("'Vehicle' stalled.");
  expect(host.textContent).toContain("model changed since: run again to check");
});

it("lists a refused model's values, says it was refused, and a row opens the part's window at its value", async () => {
  const open = vi.spyOn(useUIStore.getState(), "openParamDialog").mockImplementation(() => {});
  useProjectStore.setState({
    project: project(1500),
    dataChecks: [{ level: "warning", text: "An older check." }],
    refused: [
      { elementId: "el-1", part: "Vehicle", paramKey: "mass_kg", text: "Vehicle Mass: must be a number (got nothing)", code: "float_type at …" },
      { text: "Highway · duration: Input should be greater than 0 (got -1)", code: "greater_than at …" },
    ],
  });
  const host = await show(<DataChecksPanel />);
  expect(host.textContent).toContain("The engine refused the model: 2 problems");
  expect(host.textContent).not.toMatch(/0 errors|Not checked/);
  expect(host.textContent).toContain("Vehicle Mass: must be a number (got nothing)");
  // the model as refused is all there is: the older checks are not current
  expect(host.textContent).not.toContain("An older check.");
  const rows = [...host.querySelectorAll("li button")] as HTMLButtonElement[];
  expect(rows).toHaveLength(2);
  act(() => rows[0].click());
  expect(open).toHaveBeenCalledWith("el-1", "mass_kg");
  // about no part: nothing to open
  expect(rows[1].disabled).toBe(true);
});

it("a Data Check about one parameter opens the part's window at it; one about no parameter only shows the part", async () => {
  const open = vi.spyOn(useUIStore.getState(), "openParamDialog").mockImplementation(() => {});
  useProjectStore.setState({
    project: project(-1),
    dataChecks: [
      { level: "error", text: "Vehicle Mass of 'Vehicle' must be above 0 kg.", elementIds: ["el-1"], paramKey: "mass_kg" },
      { level: "warning", text: "'Vehicle' is not connected.", elementIds: ["el-1"] },
    ],
  });
  const host = await show(<DataChecksPanel />);
  const rows = [...host.querySelectorAll("li button")] as HTMLButtonElement[];
  act(() => rows[0].click());
  expect(open).toHaveBeenLastCalledWith("el-1", "mass_kg");
  act(() => rows[1].click());
  expect(open).toHaveBeenCalledTimes(1);
});

it("a run stopped on a part's table opens the part's window at that table (app pass 2, defect 13)", async () => {
  const open = vi.spyOn(useUIStore.getState(), "openParamDialog").mockImplementation(() => {});
  const text = "E-Motor 'Vehicle' Power Loss: Speed just above 4000 1/min is outside its data (0 to 4000 1/min) at t = 24.41 s";
  const run = {
    id: "r",
    caseId: "c",
    caseName: "City",
    startedAt: 0,
    status: "failed",
    result: { caseId: "c", status: "failed", channels: [], summary: [], messages: [{ level: "error", text, elementId: "el-1", paramKey: "power_loss" }] },
  } as unknown as SimRun;
  useProjectStore.setState({ project: project(1500), dataChecks: [], runs: [run] });
  const host = await show(<DataChecksPanel />);
  const row = host.querySelector("li button") as HTMLButtonElement;
  expect(row.textContent).toContain("Speed just above 4000 1/min is outside its data");
  act(() => row.click());
  expect(open).toHaveBeenLastCalledWith("el-1", "power_loss");
});

it("a missing signal opens Data Bus Connections at the empty input, its source box focused (app pass 2, slow task 1)", async () => {
  const p = project(1500);
  p.systems[0].elements.push(
    { id: "el-2", componentDefId: "driver.driver", label: "Driver", position: { x: 0, y: 0 }, parameterOverrides: {} },
  );
  useProjectStore.setState({
    project: p,
    libraryById,
    dataChecks: [
      { level: "error", text: "Driver 'Driver' has no Target Speed signal.", elementIds: ["el-2"], portId: "sig_target_in" },
    ],
  });
  useUIStore.setState({ busSelectedOnly: false, busInput: null });
  const host = await show(
    <>
      <DataChecksPanel />
      <DataBusPanel />
    </>,
  );
  // a search that would hide the input is cleared
  const search = host.querySelector<HTMLInputElement>('input[aria-label="Search signals"]')!;
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(search, "vehicle");
    search.dispatchEvent(new Event("input", { bubbles: true }));
  });
  expect(host.querySelector('[data-bus-input="el-2:sig_target_in"]')).toBeNull();
  const row = [...host.querySelectorAll("li button")].find((b) => b.textContent?.includes("Target Speed signal")) as HTMLButtonElement;
  expect(row.title).toBe("Open Data Bus Connections at this input");
  act(() => row.click());
  const input = host.querySelector<HTMLElement>('[data-bus-input="el-2:sig_target_in"]')!;
  expect(search.value).toBe("");
  expect(input.classList.contains("ss-param-mark")).toBe(true);
  expect(document.activeElement).toBe(input.querySelector("input"));
  expect(useUIStore.getState().busInput).toBeNull();
});

it("a Data Check about a case's own value makes that case active and opens the part's window at the value", async () => {
  const open = vi.spyOn(useUIStore.getState(), "openParamDialog").mockImplementation(() => {});
  useProjectStore.setState({
    project: project(1500),
    activeCaseId: null,
    dataChecks: [
      { level: "error", text: "Vehicle Mass of 'Vehicle' in case 'City' must be above 0 kg.", elementIds: ["el-1"], paramKey: "mass_kg", caseId: "c" },
    ],
  });
  const host = await show(<DataChecksPanel />);
  act(() => (host.querySelector("li button") as HTMLButtonElement).click());
  expect(useProjectStore.getState().activeCaseId).toBe("c");
  expect(open).toHaveBeenLastCalledWith("el-1", "mass_kg");
});

it("the header counts what the list shows, notes too, and a row of the Data Checks does not name them again", async () => {
  useProjectStore.setState({
    project: project(1500),
    dataChecks: [
      { level: "info", text: "the tyres' Slip Stiffness (Wheel 'Wheel FL': 20) is too stiff for the solver's 10 ms step.", elementIds: ["el-1"] },
    ],
  });
  const host = await show(<DataChecksPanel />);
  // the note is listed: the header counts it (it said "0 errors, 0 warnings")
  expect(host.querySelector(".ss-panel-toolbar")!.textContent).toContain("0 errors, 0 warnings, 1 note");
  expect([...host.querySelectorAll("li")].map((li) => li.textContent).join(" ")).not.toContain("Data Checks");
  // the line that says every check passed is not a note to count
  act(() =>
    useProjectStore.setState({
      dataChecks: [{ level: "info", text: "All data checks passed: wiring, power supply and drive path were checked.", elementIds: [] }],
    }),
  );
  expect(host.querySelector(".ss-panel-toolbar")!.textContent).toMatch(/0 errors, 0 warnings$/);
});

it("counts in words: one message, two messages", async () => {
  useProjectStore.setState({ messages: [{ time: "09:30:00", level: "info", text: "Opened." }] });
  const host = await show(<MessagesPanel />);
  expect(host.textContent).toContain("1 message");
  expect(host.textContent).not.toMatch(/message\(s\)|1 messages/);
  act(() =>
    useProjectStore.setState({
      messages: [
        { time: "09:30:00", level: "info", text: "Opened." },
        { time: "09:30:01", level: "info", text: "Saved." },
      ],
    }),
  );
  expect(host.textContent).toContain("2 messages");
});
