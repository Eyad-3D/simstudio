import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import type { DataCheck, SimRun } from "../types";
import { useProjectStore } from "../store/projectStore";
import { useUIStore } from "../store/uiStore";
import { StatusBar } from "./StatusBar";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it("counts the errors in the Problems list, not the error lines in the log, and leads to them", async () => {
  const host = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(host).render(<StatusBar />));
  const count = () => host.textContent?.match(/\d+ error(\(s\)|s)?/)?.[0] ?? null;
  const checked = (dataChecks: DataCheck[]) => act(() => useProjectStore.setState({ dataChecks }));
  const error: DataCheck = { level: "error", text: "Port 'pos' is not connected." };

  act(() => useProjectStore.setState({ messages: [{ time: "09:30:00", level: "error", text: "Data checks: 1 error(s)." }] }));
  expect(count()).toBeNull(); // nothing checked yet
  checked([error, error, { level: "warning", text: "Brake has no Brake Command signal." }]);
  expect(count()).toBe("2 errors");
  checked([error]);
  expect(count()).toBe("1 error");

  const focusPanel = vi.fn();
  useUIStore.setState({ ribbonTab: "results", focusPanel });
  act(() => host.querySelector("button[title='Show the problems']")!.dispatchEvent(new MouseEvent("click", { bubbles: true })));
  expect(focusPanel).toHaveBeenCalledWith("data-checks");
  expect(useUIStore.getState().ribbonTab).toBe("home");

  checked([]); // the model checks clean again
  expect(count()).toBeNull();

  // the latest run's errors are problems too, until the next run
  const failed: SimRun = {
    id: "r",
    caseId: "c",
    caseName: "City",
    startedAt: 0,
    status: "failed",
    result: { caseId: "c", status: "failed", channels: [], summary: [], messages: [{ level: "error", text: "Stopped." }] },
  };
  act(() => useProjectStore.setState({ runs: [failed] }));
  expect(count()).toBe("1 error");
  act(() => useProjectStore.setState({ runs: [{ ...failed, id: "r2", status: "success", result: { ...failed.result, messages: [] } }, failed] }));
  expect(count()).toBeNull();
});

it("says how a run ended: the result line and its button, nothing else (UX-21, choice B)", async () => {
  const host = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(host).render(<StatusBar />));
  const notice = () => host.querySelector("[aria-label='Run finished']");
  const button = (name: string) =>
    [...(notice()?.querySelectorAll("button") ?? [])].find((b) => b.textContent === name) ?? null;
  const click = (el: Element | null) => act(() => el!.dispatchEvent(new MouseEvent("click", { bubbles: true })));
  act(() => useUIStore.setState({ ribbonTab: "home", resultsAfterRun: false }));
  expect(notice()).toBeNull();

  act(() =>
    useProjectStore.setState({
      finishNotice: { seq: 1, level: "info", text: "Sweep finished: 3 of 3 points complete.", show: "results", studyId: "sweep-1" },
    }),
  );
  expect(notice()?.getAttribute("role")).toBe("status");
  expect(notice()?.textContent).toContain("Sweep finished: 3 of 3 points complete.");
  expect(button("Study charts")).not.toBeNull();
  // small: no setting in it (it is on the Results page's ribbon), and its
  // buttons are only Close, Show results and, for a sweep, Study charts
  expect(notice()!.querySelector("input, label")).toBeNull();
  expect([...notice()!.querySelectorAll("button")].map((b) => b.getAttribute("aria-label") ?? b.textContent)).toEqual([
    "Close",
    "Show results",
    "Study charts",
  ]);
  click(button("Show results"));
  expect(useUIStore.getState().ribbonTab).toBe("results");
  expect(notice()).toBeNull();

  // a failure is an alert, and leads to Messages
  const focusPanel = vi.fn();
  act(() => {
    useUIStore.setState({ focusPanel });
    useProjectStore.setState({ finishNotice: { seq: 2, level: "error", text: "'City' failed: see Messages.", show: "messages" } });
  });
  expect(notice()?.getAttribute("role")).toBe("alert");
  expect(button("Show results")).toBeNull();
  expect(notice()!.querySelector("input[type=checkbox]")).toBeNull();
  click(button("Show messages"));
  expect(useUIStore.getState().ribbonTab).toBe("home");
  expect(focusPanel).toHaveBeenCalledWith("messages");

  // a running sweep: points done and the time left
  act(() =>
    useProjectStore.setState({
      running: true,
      sweepProgress: { total: 4, done: 1, startedAt: Date.now() - 10_000, lastAt: Date.now() },
    }),
  );
  expect(host.textContent).toMatch(/sweep: 1 of 4 points done · about 30 s left/);
  act(() => useProjectStore.setState({ running: false, sweepProgress: null }));
});

it("shows an AI agent's change with who and why, and undoes it or its session in one click (step 6)", async () => {
  const host = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(host).render(<StatusBar />));
  const notice = () => host.querySelector("[aria-label='AI change']");
  const button = (name: RegExp) =>
    [...(notice()?.querySelectorAll("button") ?? [])].find((b) => name.test(b.textContent ?? "")) ?? null;
  const click = (el: Element | null) => act(() => el!.dispatchEvent(new MouseEvent("click", { bubbles: true })));
  const undoAgentChange = vi.fn(async () => {});
  const entry = {
    id: "h1",
    t: 1,
    by: "agent" as const,
    tool: "model_edit",
    client: "claude-code",
    session: "s1",
    reason: "heavier battery pack",
    changes: ['"Vehicle": Mass 2,100 kg'],
    to: "r2",
  };
  act(() =>
    useProjectStore.setState({
      project: { id: "car", name: "Car", systems: [], dataBusConnections: [], cases: [] },
      agentChange: { projectId: "car", entry, sessionCount: 3 },
      undoAgentChange,
    }),
  );
  expect(notice()?.textContent).toContain("claude-code: heavier battery pack");
  expect(notice()?.textContent).toContain('"Vehicle": Mass 2,100 kg');
  click(button(/^Undo$/));
  expect(undoAgentChange).toHaveBeenLastCalledWith("change");
  click(button(/^Undo session \(3 changes\)$/));
  expect(undoAgentChange).toHaveBeenLastCalledWith("session");
  // another project's change is not shown
  act(() => useProjectStore.setState({ project: { id: "other", name: "Other", systems: [], dataBusConnections: [], cases: [] } }));
  expect(notice()).toBeNull();
});

it("says nothing of the engine while it answers, and a sentence when it is lost (app pass 2)", async () => {
  const { fetchVersion } = await import("../api");
  useProjectStore.setState({ project: null, offline: false, dataChecks: [], runs: [], checksError: null });
  const host = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(host).render(<StatusBar />));
  const bar = host.querySelector("[data-engine]")!;
  expect(bar.getAttribute("data-engine")).toBe("connected");
  expect(host.textContent).not.toMatch(/backend|engine|connect/i);
  // a request that cannot reach the engine at all
  vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("Failed to fetch")));
  await act(async () => void (await fetchVersion()));
  expect(bar.getAttribute("data-engine")).toBe("lost");
  expect(host.textContent).toContain("Lost the connection to LightSim's engine");
  // the next one that reaches it clears it
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response('{"version":"1"}')));
  await act(async () => void (await fetchVersion()));
  expect(bar.getAttribute("data-engine")).toBe("connected");
  expect(host.textContent).not.toContain("engine");
  vi.unstubAllGlobals();
  // an engine that never started: said too
  act(() => useProjectStore.setState({ offline: true }));
  expect(host.textContent).toContain("LightSim's engine could not be started");
  act(() => useProjectStore.setState({ offline: false }));
});

it("counts warnings too, says when the Data Checks could not run, and names New for what it does", async () => {
  useProjectStore.setState({
    project: { id: "p", name: "Car", systems: [], dataBusConnections: [], cases: [] },
    dirty: true,
    runs: [],
    dataChecks: [{ level: "warning", text: "Brake has no Brake Command signal." }],
    checksError: null,
  });
  const host = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(host).render(<StatusBar />));
  expect(host.textContent).toContain("1 warning");
  expect(host.textContent).not.toContain("error");
  act(() => useProjectStore.setState({ dataChecks: [{ level: "warning", text: "a" }, { level: "warning", text: "b" }] }));
  expect(host.textContent).toContain("2 warnings");

  act(() => useProjectStore.setState({ dataChecks: null, checksError: "the engine could not be reached" }));
  const problems = host.querySelector<HTMLButtonElement>("button[title^='The Data Checks could not run']")!;
  expect(problems.textContent).toBe("Data Checks could not run");
  expect(problems.title).toBe("The Data Checks could not run: the engine could not be reached");

  // the open project is a name, not a tab; New says it replaces it
  const newButton = [...host.querySelectorAll("button")].find((b) => b.textContent?.trim() === "New project")!;
  expect(newButton.title).toBe("New project: replaces the open one (asks to save its changes first)");
  expect(host.textContent).toContain("Car•");
  expect(host.textContent).toMatch(/0 parts/);
});
