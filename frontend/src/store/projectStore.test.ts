import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MockedObject } from "vitest";
import libraryJson from "../data/componentLibrary.json";
import type {
  ComponentDef,
  DataCheck,
  ElementInstance,
  Project,
  SimResult,
  SimRun,
  StoredRunInfo,
  Study,
} from "../types";

// The store talks to the engine only through api.ts; every call is mocked so
// these tests never touch the network.
vi.mock("../api", () => ({
  fetchLibrary: vi.fn(),
  fetchVersion: vi.fn(),
  listCycles: vi.fn(),
  fetchDemoProject: vi.fn(),
  fetchProject: vi.fn(),
  fetchExample: vi.fn(),
  hideExample: vi.fn(),
  restoreExamples: vi.fn(),
  saveProject: vi.fn(),
  validateProject: vi.fn(),
  runSimulation: vi.fn(),
  runSimulationLive: vi.fn(),
  runStudyLive: vi.fn(),
  listRuns: vi.fn(),
  fetchRun: vi.fn(),
  storeRun: vi.fn(),
  deleteRun: vi.fn(),
  deleteRuns: vi.fn(),
  listStudies: vi.fn(),
  storeStudy: vi.fn(),
  deleteStudy: vi.fn(),
  upgradeProject: vi.fn(),
  importBundle: vi.fn(),
  exportBundle: vi.fn(),
  fetchRevision: vi.fn(),
  rebaseProject: vi.fn(),
  undoChange: vi.fn(),
  fetchHistory: vi.fn(),
  listFiles: vi.fn(),
  forgetFile: vi.fn(),
  uploadAttachment: vi.fn(),
  deleteAttachment: vi.fn(),
  listAttachments: vi.fn(),
  isTrusted: vi.fn(),
  trustFingerprint: vi.fn(),
}));

const library = libraryJson as unknown as {
  components: ComponentDef[];
  unitGroups: Record<string, string>;
};
const defName = (id: string) => library.components.find((c) => c.id === id)!.name;

let api: MockedObject<typeof import("../api")>;
let persist: typeof import("../persist");
let useProjectStore: typeof import("./projectStore").useProjectStore;
let confirmReplaceProject: typeof import("./projectStore").confirmReplaceProject;
let previousRunOf: typeof import("./projectStore").previousRunOf;
let stopRechecks: typeof import("./projectStore").stopRechecks | undefined;
let useUIStore: typeof import("./uiStore").useUIStore;
const store = () => useProjectStore.getState();

function el(id: string, componentDefId: string, label: string): ElementInstance {
  return { id, componentDefId, label, position: { x: 0, y: 0 }, parameterOverrides: {} };
}

/** A small hand-built model on the real component library: battery → bus → motor. */
function fixture(overrides: Partial<Project> = {}): Project {
  return {
    id: "fixture",
    name: "Fixture",
    systems: [
      {
        id: "sys-root",
        name: "Fixture",
        parentId: null,
        elements: [
          el("el-bat", "battery.generic", "Battery"),
          el("el-node", "electric.node", "Bus"),
          el("el-motor", "motor.emotor", "Motor"),
          el("el-shaft", "mech.shaft", "Shaft"),
          el("el-const", "signal.constant", "Demand"),
        ],
        connections: [
          {
            id: "c-1",
            sourceElementId: "el-bat",
            sourcePortId: "pos",
            targetElementId: "el-node",
            targetPortId: "t1",
          },
        ],
      },
    ],
    dataBusConnections: [],
    cases: [{ id: "case-1", name: "Case 1", duration: 10, timeStep: 1 }],
    ...overrides,
  };
}

const rootSystem = () => store().project!.systems.find((s) => s.parentId === null)!;
const allElementIds = () => store().project!.systems.flatMap((s) => s.elements.map((e) => e.id));
const findElement = (id: string) =>
  store().project!.systems.flatMap((s) => s.elements).find((e) => e.id === id);
const messages = () => store().messages.map((m) => `${m.level}: ${m.text}`);
/** Start the app and open the fixture, a project saved on disk. (Start-up
 *  itself opens the demo example as an unsaved copy: see "start-up".) */
async function start(): Promise<void> {
  await store().init();
  api.fetchProject.mockResolvedValueOnce(fixture());
  await store().openProject("fixture");
}

/** Let the store's background work (reading stored runs) finish. */
const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

/** The engine's run store as the api mocks see it: project id → run id → run. */
let disk: Map<string, Map<string, SimRun>>;
const folder = (projectId: string) => disk.get(projectId) ?? disk.set(projectId, new Map()).get(projectId)!;

/** What the engine lists for a stored run: the run without its channel data. */
function info({ result, status, ...run }: SimRun): StoredRunInfo {
  return { ...run, status: status as StoredRunInfo["status"], summary: result.summary, bytes: 1000 };
}

/** The engine passes the checks and finishes every run at once. */
function engineFinishesRuns() {
  api.validateProject.mockResolvedValue([]);
  api.runSimulationLive.mockImplementation((_project, caseId) => ({
    setParam: vi.fn(),
    cancel: vi.fn(),
    done: Promise.resolve({ caseId, status: "success", messages: [], channels: [], summary: [] }),
  }));
}

/** The engine's study runner (ENG-05) as the mocks see it: each point is run
 *  through the runSimulationLive mock, one after another, stored in `disk`
 *  as a run of the project and reported as it ends; a stop cancels the
 *  running point and leaves the rest not run. */
let storedAt = 0;
function engineRunsStudies() {
  api.runStudyLive.mockImplementation((req, callbacks = {}) => {
    let stopped = false;
    let current: { cancel: () => void } | null = null;
    const done = (async () => {
      callbacks.onStarted?.(2);
      for (const [index, pt] of req.points.entries()) {
        if (stopped) {
          callbacks.onPoint?.({ index, values: pt.values, status: "not run" });
          continue;
        }
        const project = structuredClone(req.project);
        const simCase = project.cases.find((c) => c.id === req.caseId)!;
        simCase.parameterOverrides = { ...(simCase.parameterOverrides ?? {}) };
        for (const [elId, values] of Object.entries(pt.overrides)) {
          simCase.parameterOverrides[elId] = { ...(simCase.parameterOverrides[elId] ?? {}), ...values };
        }
        const handle = api.runSimulationLive(project, req.caseId, {});
        current = handle;
        if (stopped) handle.cancel();
        const result = await handle.done;
        const at = result.messages.find((m) => /cancel/i.test(m.text))?.text.match(/t = ([^ ]+ s)/);
        const incomplete =
          result.status === "failed" ? "failed" : result.status === "cancelled" ? `stopped at t = ${at?.[1]}` : undefined;
        const runId = `run-${req.sweepId}-${index}`;
        const run: SimRun = {
          id: runId,
          caseId: req.caseId,
          caseName: pt.label ?? simCase.name,
          startedAt: Date.now() + ++storedAt,
          status: result.status,
          result,
          sweepId: req.sweepId,
          sweepParam: req.sweepParam ?? undefined,
          sweepValue: pt.values[0],
          sweepUnit: req.sweepUnit ?? undefined,
          ...(incomplete ? { incomplete } : {}),
          snapshot: { project, case: simCase, appVersion: "0.1.0", liveEdits: [] },
        };
        folder(req.project.id).set(runId, run);
        callbacks.onPoint?.({
          index,
          values: pt.values,
          status: result.status,
          runId,
          ...(incomplete ? { incomplete } : {}),
          summary: result.summary,
        });
      }
      return { workers: 2, wallS: 1, pointWallS: 2, speedup: 2 };
    })();
    return {
      cancel: () => {
        stopped = true;
        current?.cancel();
      },
      done,
    };
  });
}

// the store schedules a real-time re-check of the model after every change:
// stop this test's store before the next one makes a fresh instance, so its
// timer cannot fire later and call the shared api.validateProject mock
afterEach(() => {
  stopRechecks?.();
  stopRechecks = undefined;
});

beforeEach(async () => {
  // fresh module instances per test: the store keeps module-level state
  // (undo coalescing, the active run) that must not leak between tests
  vi.resetModules();
  localStorage.clear();
  api = vi.mocked(await import("../api"));
  persist = await import("../persist");
  ({ useProjectStore, confirmReplaceProject, previousRunOf, stopRechecks } = await import("./projectStore"));
  useUIStore = (await import("./uiStore")).useUIStore;

  api.fetchLibrary.mockResolvedValue({
    components: library.components,
    unitGroups: library.unitGroups,
    offline: false,
  });
  api.fetchVersion.mockResolvedValue("0.1.0");
  api.listCycles.mockResolvedValue([
    {
      id: "wltc-3b",
      name: "WLTC class 3b",
      region: "Europe / UN (WLTP)",
      register: "DR-25",
      phases: [],
      duration_s: 1800,
      distance_km: 23.266,
      vmax_kmh: 131.3,
    },
  ]);
  api.fetchDemoProject.mockResolvedValue({ project: fixture(), offline: false });
  api.saveProject.mockResolvedValue({ saved: "fixture" });
  // by default a change on disk is one the history cannot explain (a git pull)
  api.rebaseProject.mockRejectedValue(Object.assign(new Error("409 changed outside"), { status: 409 }));
  api.fetchHistory.mockResolvedValue([]);

  disk = new Map();
  engineRunsStudies();
  api.listRuns.mockImplementation(async (projectId) =>
    [...folder(projectId).values()].sort((a, b) => b.startedAt - a.startedAt).map(info),
  );
  api.fetchRun.mockImplementation(async (projectId, runId) => {
    const run = folder(projectId).get(runId);
    if (!run) throw new Error(`404 Run '${runId}' not found`);
    return structuredClone(run);
  });
  api.storeRun.mockImplementation(async (projectId, run) => {
    folder(projectId).set(run.id, structuredClone(run));
    return { saved: run.id, stored: folder(projectId).size, bytes: 0, budget: 500 * 2 ** 20, pruned: [] };
  });
  api.deleteRun.mockImplementation(async (projectId, runId) => {
    if (!folder(projectId).delete(runId)) throw new Error(`404 Run '${runId}' not found`);
    return { deleted: runId, stored: folder(projectId).size };
  });
  api.deleteRuns.mockImplementation(async (projectId) => {
    const deleted = folder(projectId).size;
    folder(projectId).clear();
    return { deleted, stored: 0 };
  });
  // studies live with the runs (PLT-34); imports are upgraded by the engine
  api.listStudies.mockResolvedValue([]);
  api.storeStudy.mockImplementation(async (_projectId, study) => ({ saved: study.id }));
  api.deleteStudy.mockImplementation(async (_projectId, studyId) => ({ deleted: studyId }));
  api.upgradeProject.mockImplementation(async (raw) => {
    const { studies, ...project } = raw as Project & { studies?: Study[] };
    return { project, studies: studies ?? [], upgradedFrom: null, readOnly: null };
  });
  api.fetchRevision.mockResolvedValue(null);
  api.isTrusted.mockResolvedValue(false);
  api.trustFingerprint.mockResolvedValue({ trusted: true });
  api.listAttachments.mockResolvedValue([]);
});

describe("start-up", () => {
  it("opens the demo example as an unsaved copy, clean, when there is no recovery draft", async () => {
    await store().init();
    const s = store();
    expect(s.loaded).toBe(true);
    expect(s.offline).toBe(false);
    expect(s.library).toHaveLength(library.components.length);
    // an id of its own: Save makes a new project, and its runs are its own
    expect(s.project?.id).toMatch(/^fixture-[a-z0-9]+$/);
    expect(s.project?.name).toBe("Fixture");
    expect(s.exampleId).toBe("fixture");
    expect(s.revision).toBeNull();
    expect(s.activeSystemId).toBe("sys-root");
    expect(s.activeCaseId).toBe("case-1");
    expect(s.dirty).toBe(false);
    expect(messages()).toContain("info: Project 'Fixture' opened.");
    expect(api.listRuns).toHaveBeenCalledWith(s.project?.id);
    expect(api.listRuns).not.toHaveBeenCalledWith("fixture");
  });

  it("reopens a clean copy of an example as the example's current version, under the copy's id", async () => {
    persist.saveDraft(fixture({ id: "bev-car-abc1234", name: "Example as it was" }), true, null, "bev-car");
    api.fetchExample.mockResolvedValue(fixture({ id: "bev-car", name: "Example as updated" }));
    await store().init();
    expect(api.fetchExample).toHaveBeenCalledWith("bev-car");
    expect(api.fetchProject).not.toHaveBeenCalled();
    expect(store().project).toMatchObject({ id: "bev-car-abc1234", name: "Example as updated" });
    expect(store()).toMatchObject({ exampleId: "bev-car", revision: null, dirty: false });
    expect(api.listRuns).toHaveBeenCalledWith("bev-car-abc1234"); // the runs made on the copy
  });

  it("keeps an unsaved copy of an example as it was, still to be saved as a new project", async () => {
    persist.saveDraft(fixture({ id: "bev-car-abc1234", name: "Edited" }), false, null, "bev-car");
    await store().init();
    expect(api.fetchExample).not.toHaveBeenCalled();
    expect(store().project).toMatchObject({ id: "bev-car-abc1234", name: "Edited" });
    expect(store()).toMatchObject({ exampleId: "bev-car", dirty: true });
    await store().saveRemote();
    expect(api.saveProject).toHaveBeenCalledWith(expect.objectContaining({ id: "bev-car-abc1234" }), null);
  });

  it("restores an unsaved draft and keeps it flagged as unsaved", async () => {
    persist.saveDraft(fixture({ name: "Edited" }));
    await store().init();
    expect(store().project?.name).toBe("Edited");
    expect(store().dirty).toBe(true);
    expect(api.fetchProject).not.toHaveBeenCalled();
    expect(messages().some((m) => m.includes("Restored your unsaved draft"))).toBe(true);
  });

  it("reopens a clean draft's project from disk and does not report unsaved work", async () => {
    persist.saveDraft(fixture({ id: "other", name: "Kept copy" }), true);
    api.fetchProject.mockResolvedValue(fixture({ id: "other", name: "On disk" }));
    await store().init();
    expect(api.fetchProject).toHaveBeenCalledWith("other");
    expect(store().project?.name).toBe("On disk");
    expect(store().dirty).toBe(false);
    expect(messages().some((m) => m.includes("Restored"))).toBe(false);
  });

  it("falls back to the clean copy when that project is gone from disk", async () => {
    persist.saveDraft(fixture({ id: "gone", name: "Kept copy" }), true);
    api.fetchProject.mockRejectedValue(new Error("404 Project 'gone' not found"));
    await store().init();
    expect(store().project?.name).toBe("Kept copy");
    expect(store().dirty).toBe(false);
  });

  it("offline: runs from bundled data, warns, and does not reach for the disk", async () => {
    api.fetchLibrary.mockResolvedValue({
      components: library.components,
      unitGroups: library.unitGroups,
      offline: true,
    });
    persist.saveDraft(fixture({ name: "Kept copy" }), true);
    await store().init();
    expect(store().offline).toBe(true);
    expect(api.fetchProject).not.toHaveBeenCalled();
    expect(store().project?.name).toBe("Kept copy");
    expect(messages().some((m) => m.startsWith("warning: Backend not reachable"))).toBe(true);
  });

  it("starts on the Start page, but on Home when it restores unsaved work (UX-16)", async () => {
    await store().init();
    expect(useUIStore.getState().ribbonTab).toBe("start");
    persist.saveDraft(fixture({ name: "Edited" }));
    await store().init();
    expect(useUIStore.getState().ribbonTab).toBe("home");
  });

  it("skips the Start page once the user chose to, and leaves it for a panel asked for (UX-16)", async () => {
    useUIStore.getState().focusPanel("messages"); // an error logged, a run blocked
    expect(useUIStore.getState().ribbonTab).toBe("home");
    useUIStore.getState().setOpenLastAtStart(true);
    vi.resetModules();
    expect((await import("./uiStore")).useUIStore.getState()).toMatchObject({
      ribbonTab: "home",
      openLastAtStart: true,
    });
  });

  it("offline with no draft: the bundled demo opens as a copy", async () => {
    api.fetchLibrary.mockResolvedValue({
      components: library.components,
      unitGroups: library.unitGroups,
      offline: true,
    });
    api.fetchDemoProject.mockResolvedValue({ project: fixture({ id: "bev-car", name: "Demo" }), offline: true });
    await store().init();
    expect(store().project?.id).toMatch(/^bev-car-/);
    expect(store()).toMatchObject({ exampleId: "bev-car", dirty: false });
  });
});

describe("examples", () => {
  const example = () => fixture({ id: "bev-car", name: "BEV example" });

  it("an example opens as a clean, unsaved copy with an id of its own", async () => {
    await start();
    store().renameElement("el-bat", "Pack");
    api.fetchExample.mockResolvedValue(example());
    await store().openExample("bev-car");
    const s = store();
    expect(api.fetchExample).toHaveBeenCalledWith("bev-car");
    expect(s.project?.id).toMatch(/^bev-car-[a-z0-9]+$/);
    expect(s.project?.name).toBe("BEV example");
    expect(s.project?.systems).toEqual(example().systems);
    expect(s).toMatchObject({ exampleId: "bev-car", revision: null, dirty: false, runs: [], past: [] });
    expect(s.activeSystemId).toBe("sys-root");
    expect(messages()).toContain(
      "info: Example 'BEV example' opened as a copy. Save keeps it as a new project of yours; the example stays as it is.",
    );
  });

  it("Save keeps the copy as a new project and never writes the example", async () => {
    await start();
    api.fetchExample.mockResolvedValue(example());
    await store().openExample("bev-car");
    const copyId = store().project!.id;
    store().renameElement("el-bat", "Pack");
    api.saveProject.mockResolvedValue({ saved: copyId, revision: "rev-1" });

    await store().saveRemote();
    // a new file (If-None-Match: *) under the copy's id
    expect(api.saveProject).toHaveBeenLastCalledWith(expect.objectContaining({ id: copyId }), null);
    expect(store()).toMatchObject({ exampleId: null, revision: "rev-1", dirty: false });
    expect(messages()).toContain(
      "info: Project 'BEV example' saved as a new project; the example it was copied from is unchanged.",
    );

    // from now on it is a project of the user's, saved over like any other
    store().renameElement("el-bat", "Pack 2");
    await store().saveRemote();
    expect(api.saveProject).toHaveBeenLastCalledWith(expect.objectContaining({ id: copyId }), "rev-1");
    expect(messages()).toContain("info: Project 'BEV example' saved.");
    expect(api.saveProject).not.toHaveBeenCalledWith(expect.objectContaining({ id: "bev-car" }), expect.anything());
  });

  it("the copy's runs are its own, apart from a project of the example's id", async () => {
    // an earlier version copied the example into the projects folder, and it was run there
    folder("bev-car").set("run-old", {
      id: "run-old",
      caseId: "case-1",
      caseName: "Case 1",
      startedAt: 1_000,
      status: "success",
      result: { caseId: "case-1", status: "success", messages: [], channels: [], summary: [] },
    });
    await start();
    api.fetchExample.mockResolvedValue(example());
    await store().openExample("bev-car");
    await settled();
    expect(store().runs).toEqual([]);
    expect(api.listRuns).not.toHaveBeenCalledWith("bev-car");

    engineFinishesRuns();
    await store().run();
    await settled();
    const copyId = store().project!.id;
    expect(api.storeRun).toHaveBeenCalledWith(copyId, expect.anything());
    expect([...folder("bev-car").keys()]).toEqual(["run-old"]);
  });

  it("an example that cannot be read leaves the open project as it was", async () => {
    await start();
    store().renameElement("el-bat", "Pack");
    api.fetchExample.mockRejectedValue(new Error("404 Example 'gone' not found"));
    await store().openExample("gone");
    expect(store()).toMatchObject({ exampleId: null, dirty: true });
    expect(store().project?.id).toBe("fixture");
    expect(messages()).toContain("error: Failed to open the example: 404 Example 'gone' not found");
  });

  it("opening, creating or importing another project ends the copy's tie to its example", async () => {
    await start();
    api.fetchExample.mockResolvedValue(example());
    for (const other of [
      () => store().newProject(),
      () => void store().importProject(JSON.stringify(fixture({ id: "imported" }))),
      () => store().openAsCopy(fixture(), "Copy", "Opened a copy."),
      () => store().openProject("fixture"),
    ]) {
      await store().openExample("bev-car");
      expect(store().exampleId).toBe("bev-car");
      api.fetchProject.mockResolvedValueOnce(fixture());
      await other();
      expect(store().exampleId).toBeNull();
    }
  });

  it("every way of opening another project drops the runs' values the diagram showed", async () => {
    await start();
    api.fetchExample.mockResolvedValue(example());
    for (const other of [
      () => store().newProject(),
      () => store().importProject(JSON.stringify(fixture({ id: "imported" }))),
      () => store().openAsCopy(fixture(), "Copy", "Opened a copy."),
      () => store().openNewProject(fixture({ id: "made" }), "Made."),
      () => store().openExample("bev-car"),
      () => store().openProject("fixture"),
    ]) {
      useProjectStore.setState({
        liveValues: { "el-bat:soc": 88.8 },
        liveT: 600,
        livePct: 100,
        studies: [{ id: "s", startedAt: 1, caseId: "case-1", caseName: "C", factors: [], kpis: [], points: [] }],
      });
      api.fetchProject.mockResolvedValueOnce(fixture());
      await other();
      const s = store();
      expect(s.liveValues).toEqual({});
      expect(s.livePct).toBe(0);
      expect(s.studies).toEqual([]);
    }
  });

  it("hides an example from the Open menu and restores the hidden ones", async () => {
    await start();
    api.hideExample.mockResolvedValue({ hidden: "bev-car" });
    expect(await store().hideExample("bev-car", "BEV example")).toBe(true);
    expect(api.hideExample).toHaveBeenCalledWith("bev-car");
    expect(messages()).toContain(
      "info: Example 'BEV example' hidden from the Open menu (Restore hidden examples brings it back).",
    );

    api.restoreExamples.mockResolvedValue({ restored: ["bev-car"] });
    await store().restoreExamples();
    expect(messages()).toContain("info: 1 hidden example is back in the Open menu.");

    api.hideExample.mockRejectedValue(new Error("500 disk full"));
    expect(await store().hideExample("bev-car", "BEV example")).toBe(false);
    api.restoreExamples.mockRejectedValue(new Error("500 disk full"));
    await store().restoreExamples();
    expect(messages()).toContain("error: Could not hide the example: 500 disk full");
    expect(messages()).toContain("error: Could not restore the examples: 500 disk full");
  });
});

describe("dirty tracking and save", () => {
  it("an edit marks the project unsaved and Save clears the flag", async () => {
    await start();
    store().renameElement("el-bat", "Pack");
    expect(store().dirty).toBe(true);

    await store().saveRemote();
    expect(api.saveProject).toHaveBeenCalledTimes(1);
    const saved = api.saveProject.mock.calls[0][0];
    expect(saved.systems[0].elements.find((e) => e.id === "el-bat")?.label).toBe("Pack");
    expect(store().dirty).toBe(false);
    expect(messages()).toContain("info: Project 'Fixture' saved.");
  });

  it("a failed save keeps the project flagged as unsaved", async () => {
    await start();
    store().renameElement("el-bat", "Pack");
    api.saveProject.mockRejectedValue(new Error("500 disk full"));
    await store().saveRemote();
    expect(store().dirty).toBe(true);
    expect(messages().some((m) => m.startsWith("error: Save failed: 500 disk full"))).toBe(true);
  });

  it("an edit made while a save is in flight stays unsaved", async () => {
    await start();
    store().renameElement("el-bat", "Pack");
    let finish!: (value: { saved: string }) => void;
    api.saveProject.mockReturnValue(new Promise((resolve) => (finish = resolve)));
    const saving = store().saveRemote();
    await Promise.resolve();
    store().renameElement("el-bat", "Pack 2"); // e.g. while the 409 dialog is open
    finish({ saved: "fixture" });
    await saving;
    expect(api.saveProject.mock.calls[0][0].systems[0].elements[0].label).toBe("Pack");
    expect(store().dirty).toBe(true);
  });

  it("selection and case switching do not count as edits", async () => {
    await start();
    store().select("el-bat");
    store().setActiveCase("case-1");
    expect(store().dirty).toBe(false);
    expect(store().past).toHaveLength(0);
  });
});

describe("project lifecycle", () => {
  it("Open replaces the project and resets history, selection, runs and checks", async () => {
    await start();
    store().addElement("signal.constant", { x: 10, y: 10 });
    useProjectStore.setState({ dataChecks: [] });
    api.fetchProject.mockResolvedValue(
      fixture({
        id: "other",
        name: "Other",
        systems: [{ id: "sys-other", name: "Other", parentId: null, elements: [], connections: [] }],
      }),
    );

    await store().openProject("other");
    const s = store();
    expect(s.project?.id).toBe("other");
    expect(s.activeSystemId).toBe("sys-other");
    expect(s.selectedElementId).toBeNull();
    expect(s.past).toHaveLength(0);
    expect(s.future).toHaveLength(0);
    expect(s.runs).toHaveLength(0);
    expect(s.dataChecks).toBeNull();
    expect(s.dirty).toBe(false);
  });

  it("a failed Open keeps the current project and its unsaved edits", async () => {
    await start();
    store().renameElement("el-bat", "Pack");
    api.fetchProject.mockRejectedValue(new Error("404 Project 'nope' not found"));
    await store().openProject("nope");
    expect(store().project?.id).toBe("fixture");
    expect(findElement("el-bat")?.label).toBe("Pack");
    expect(store().dirty).toBe(true);
    expect(messages().some((m) => m.startsWith("error: Failed to open project"))).toBe(true);
  });

  it("New starts an empty, clean project with one case", async () => {
    await start();
    store().renameElement("el-bat", "Pack");
    store().newProject();
    const s = store();
    expect(s.project?.name).toBe("New Project");
    expect(s.project?.systems).toHaveLength(1);
    expect(rootSystem().elements).toHaveLength(0);
    expect(s.project?.cases).toHaveLength(1);
    expect(s.activeSystemId).toBe(rootSystem().id);
    expect(s.activeCaseId).toBe(s.project?.cases[0].id);
    expect(s.past).toHaveLength(0);
    expect(s.dirty).toBe(false);
  });

  it("Import loads a project file as unsaved work and fills in missing lists", async () => {
    await start();
    const file = fixture({ id: "imported", name: "Imported" }) as Partial<Project>;
    delete file.dataBusConnections;
    delete file.cases;
    await store().importProject(JSON.stringify(file));
    expect(store().project?.id).toBe("imported");
    expect(store().project?.dataBusConnections).toEqual([]);
    expect(store().project?.cases).toEqual([]);
    expect(store().dirty).toBe(true);
  });

  it("a copy opens as a new, unsaved project with an id of its own", async () => {
    await start();
    const source = fixture({ name: "Old version", cases: [{ id: "case-9", name: "Old case", duration: 5, timeStep: 1 }] });
    store().openAsCopy(source, "Old version (copy)", "Opened a copy.");
    const s = store();
    expect(s.project?.id).not.toBe("fixture");
    expect(s.project?.name).toBe("Old version (copy)");
    expect(s.project?.systems).toEqual(source.systems);
    expect(s.revision).toBeNull(); // Save creates a file and never replaces one
    expect(s.dirty).toBe(true);
    expect(s.activeCaseId).toBe("case-9");
    expect(s.runs).toEqual([]);
    expect(s.past).toEqual([]);
    expect(messages()).toContain("info: Opened a copy.");

    await store().saveRemote();
    expect(api.saveProject).toHaveBeenCalledWith(expect.objectContaining({ id: s.project!.id }), null);
  });

  it("Import rejects files that are not projects and keeps the current one, saying why in plain words", async () => {
    await start();
    // a damaged file: where it is damaged, in lines and columns (app pass 2, message 10)
    const damaged = await store().importProject('{\n  "id": "p",\n  "name": "A\tB"\n}', "car.json");
    expect(damaged).toBe(
      "'car.json' is damaged: it stops being a project file at line 3, column 13. Repair it there in a " +
        "text editor, or open a saved copy.",
    );
    const other = await store().importProject(JSON.stringify({ name: "no id or systems" }), "notes.json");
    expect(other).toBe("'notes.json' is not a LightSim project file: it has no parts or no project id.");
    expect(store().project?.id).toBe("fixture");
    expect(store().dirty).toBe(false);
    expect(messages()).toEqual(expect.arrayContaining([`error: ${damaged}`, `error: ${other}`]));
  });
});

describe("asking before a project is replaced", () => {
  /** Answer the open Save / Don't save / Cancel dialog. */
  function answer(choice: "save" | "discard" | "cancel") {
    const dialog = useUIStore.getState().dialog;
    expect(dialog?.title).toBe("Save changes to 'Fixture'?");
    dialog!.resolve(choice === "save" ? true : choice === "discard" ? "alt" : null);
  }

  it("goes ahead without asking when nothing is unsaved", async () => {
    await start();
    expect(await confirmReplaceProject("Opening 'Other'")).toBe(true);
    expect(useUIStore.getState().dialog).toBeNull();
  });

  it("Don't save goes ahead, Cancel does not, and neither saves", async () => {
    await start();
    store().renameElement("el-bat", "Pack");
    const discard = confirmReplaceProject("Opening 'Other'");
    answer("discard");
    expect(await discard).toBe(true);
    const cancel = confirmReplaceProject("Opening 'Other'");
    answer("cancel");
    expect(await cancel).toBe(false);
    expect(api.saveProject).not.toHaveBeenCalled();
  });

  it("Save goes ahead once the save worked, and not when it failed", async () => {
    await start();
    store().renameElement("el-bat", "Pack");
    api.saveProject.mockRejectedValueOnce(new Error("500 disk full"));
    const failed = confirmReplaceProject("Opening 'Other'");
    answer("save");
    expect(await failed).toBe(false);
    const saved = confirmReplaceProject("Opening 'Other'");
    answer("save");
    expect(await saved).toBe(true);
    expect(api.saveProject).toHaveBeenCalledTimes(2);
  });
});

describe("undo / redo", () => {
  it("steps back and forward through edits", async () => {
    await start();
    const before = allElementIds().length;
    store().addElement("signal.constant", { x: 10, y: 10 });
    expect(allElementIds()).toHaveLength(before + 1);

    store().undo();
    expect(allElementIds()).toHaveLength(before);
    expect(store().future).toHaveLength(1);
    expect(store().dirty).toBe(true);

    store().redo();
    expect(allElementIds()).toHaveLength(before + 1);
    expect(store().future).toHaveLength(0);
  });

  it("a table's outside-the-data setting is an edit that one undo takes back", async () => {
    await start();
    store().setTableOutside("el-bat", "ocv_table", ["linear"]);
    expect(findElement("el-bat")?.tableOutside).toEqual({ ocv_table: ["linear"] });
    expect(store().dirty).toBe(true);
    store().undo();
    expect(findElement("el-bat")?.tableOutside).toBeUndefined();
  });

  it("showing a parameter in another unit writes no value, and one undo takes the choice back", async () => {
    await start();
    store().setParameter("el-motor", "max_speed_rpm", 12000);
    const before = structuredClone(findElement("el-motor")!.parameterOverrides);
    store().setDisplayUnit("el-motor", "max_speed_rpm", "value", "rad/s");
    store().setDisplayUnit("el-motor", "drag_torque", 0, "rad/s");
    expect(findElement("el-motor")?.displayUnits).toEqual({
      max_speed_rpm: { value: "rad/s" },
      drag_torque: { axes: ["rad/s"] },
    });
    expect(findElement("el-motor")!.parameterOverrides).toEqual(before);
    store().undo();
    expect(findElement("el-motor")?.displayUnits).toEqual({ max_speed_rpm: { value: "rad/s" } });
    // back to the library's unit leaves nothing behind: as a file from before
    store().setDisplayUnit("el-motor", "max_speed_rpm", "value", null);
    expect(findElement("el-motor")?.displayUnits).toBeUndefined();
    expect(findElement("el-motor")!.parameterOverrides).toEqual(before);
  });

  it("'the number is in another unit' changes the value and the unit in one undo step", async () => {
    await start();
    store().setParameter("el-motor", "max_speed_rpm", 1000);
    store().setDisplayUnit("el-motor", "max_speed_rpm", "value", "rad/s", 9549.29658551);
    expect(findElement("el-motor")?.parameterOverrides.max_speed_rpm).toBe(9549.29658551);
    expect(findElement("el-motor")?.displayUnits).toEqual({ max_speed_rpm: { value: "rad/s" } });
    store().undo();
    expect(findElement("el-motor")?.parameterOverrides.max_speed_rpm).toBe(1000);
    expect(findElement("el-motor")?.displayUnits).toBeUndefined();
    store().redo();
    expect(findElement("el-motor")?.parameterOverrides.max_speed_rpm).toBe(9549.29658551);
    expect(findElement("el-motor")?.displayUnits).toEqual({ max_speed_rpm: { value: "rad/s" } });
    // a table's second axis, with the first left as the library's
    store().setDisplayUnit("el-motor", "full_load_torque", 1, "rad/s");
    expect(findElement("el-motor")?.displayUnits?.full_load_torque).toEqual({ axes: [null, "rad/s"] });
  });

  it("the chosen units are saved with the project, opened with it and copied with the part", async () => {
    await start();
    store().setDisplayUnit("el-motor", "full_load_torque", "value", "lbf·ft");
    await store().saveRemote();
    const saved = api.saveProject.mock.calls[0][0];
    expect(saved.systems[0].elements.find((e) => e.id === "el-motor")?.displayUnits).toEqual({
      full_load_torque: { value: "lbf·ft" },
    });
    // opened: as saved; a file without any opens as before
    const withUnits = fixture();
    withUnits.systems[0].elements[2].displayUnits = { max_speed_rpm: { value: "rad/s" } };
    api.fetchProject.mockResolvedValueOnce(withUnits);
    await store().openProject("fixture");
    expect(findElement("el-motor")?.displayUnits).toEqual({ max_speed_rpm: { value: "rad/s" } });
    expect(findElement("el-bat")?.displayUnits).toBeUndefined();
    const ids = store().duplicateElements(["el-motor"]);
    expect(findElement(ids[0])?.displayUnits).toEqual({ max_speed_rpm: { value: "rad/s" } });
  });

  it("a pasted or duplicated part gets a name of its own, numbered as a new part is", async () => {
    await start();
    const name = (id: string) => findElement(id)!.label;
    const [a] = store().duplicateElements(["el-motor"]);
    expect(name("el-motor")).toBe("Motor");
    expect(name(a)).toBe("Motor 2");
    // a copy of the copy: the stem's next free number
    const [b] = store().duplicateElements([a]);
    expect(name(b)).toBe("Motor 3");
    store().copyElements(["el-motor", a]);
    const pasted = store().pasteClipboard();
    expect(pasted.map(name)).toEqual(["Motor 4", "Motor 5"]);
    // every name in the project is used once
    const labels = store().project!.systems.flatMap((s) => s.elements.map((e) => e.label));
    expect(new Set(labels).size).toBe(labels.length);
    // a new part from the library skips a name already in use
    // (five E-Motors, so the next is numbered 6)
    store().renameElement(a, "E-Motor 6");
    store().addElement("motor.emotor", { x: 0, y: 0 });
    expect(name(store().selectedElementId!)).toBe("E-Motor 7");
  });

  it("a pasted or duplicated part goes to free room; parts pasted together move as one group", async () => {
    await start();
    // a row of parts, all 92 × 54, 200 apart; the constant under the battery
    const at: Record<string, [number, number]> = {
      "el-bat": [0, 0],
      "el-node": [200, 0],
      "el-motor": [400, 0],
      "el-shaft": [600, 0],
      "el-const": [0, 200],
    };
    for (const [id, [x, y]] of Object.entries(at)) {
      store().moveElement(id, { x, y });
      store().resizeElement(id, { width: 92, height: 54 });
    }
    const parts = () => store().project!.systems[0].elements;
    const box = (id: string) => {
      const e = parts().find((p) => p.id === id)!;
      return { x: e.position.x, y: e.position.y, w: e.size!.width, h: e.size!.height };
    };
    const clear = (id: string, others: string[]) =>
      others.every((o) => {
        const a = box(id);
        const b = box(o);
        return a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
      });

    // duplicate: it used to land 28 units down-right, on the original
    const [copy] = store().duplicateElements(["el-motor"]);
    expect(clear(copy, parts().map((p) => p.id).filter((p) => p !== copy))).toBe(true);

    // two parts pasted with the pointer on the motor: their arrangement kept,
    // the group moved as one to free room
    store().copyElements(["el-bat", "el-node"]);
    const [bat2, node2] = store().pasteClipboard({ x: 400, y: 0 });
    expect(box(node2).x - box(bat2).x).toBe(200);
    expect(box(node2).y).toBe(box(bat2).y);
    for (const id of [bat2, node2]) expect(clear(id, parts().map((p) => p.id).filter((p) => p !== bat2 && p !== node2))).toBe(true);

    // and clear of what the diagram asks to avoid (its floating name and toolbar)
    const avoid = { x: -400, y: -400, w: 2000, h: 700 };
    const [far] = store().duplicateElements(["el-const"], [avoid]);
    const f = box(far);
    expect(f.y >= avoid.y + avoid.h || f.y + f.h <= avoid.y || f.x >= avoid.x + avoid.w || f.x + f.w <= avoid.x).toBe(true);
  });

  it("a preset's values are one edit that one undo takes back", async () => {
    await start();
    const past = store().past.length;
    store().setParameters("el-bat", { output_power_limit_kW: 80, voltage_class_V: 600 });
    expect(findElement("el-bat")?.parameterOverrides).toEqual({
      output_power_limit_kW: 80,
      voltage_class_V: 600,
    });
    expect(store().past).toHaveLength(past + 1);
    store().undo();
    expect(findElement("el-bat")?.parameterOverrides).toEqual({});
  });

  it("an imported parameter sheet is one edit across parts that one undo takes back (STD-36)", async () => {
    await start();
    const past = store().past.length;
    store().applyParameterChanges([
      { elementId: "el-bat", key: "voltage_class_V", value: 600 },
      { elementId: "el-node", key: "anything", value: 1 },
    ]);
    expect(findElement("el-bat")?.parameterOverrides).toEqual({ voltage_class_V: 600 });
    expect(findElement("el-node")?.parameterOverrides).toEqual({ anything: 1 });
    expect(store().past).toHaveLength(past + 1);
    store().undo();
    expect(findElement("el-bat")?.parameterOverrides).toEqual({});
    expect(findElement("el-node")?.parameterOverrides).toEqual({});
  });

  it("a new edit after undo discards the redo branch", async () => {
    await start();
    store().renameElement("el-bat", "A");
    store().undo();
    store().renameElement("el-node", "B");
    expect(store().future).toHaveLength(0);
    store().redo();
    expect(findElement("el-bat")?.label).toBe("Battery");
  });

  it("undo and redo with no history do nothing", async () => {
    await start();
    const project = store().project;
    store().undo();
    store().redo();
    expect(store().project).toBe(project);
    expect(store().dirty).toBe(false);
  });

  it("rapid edits to one field share an undo step; a pause starts a new one", async () => {
    await start();
    let t = 1_000_000;
    vi.spyOn(Date, "now").mockImplementation(() => t);
    store().setParameter("el-shaft", "efficiency_pct", 9);
    t += 100;
    store().setParameter("el-shaft", "efficiency_pct", 95);
    expect(store().past).toHaveLength(1);
    t += 5_000;
    store().setParameter("el-shaft", "efficiency_pct", 96);
    expect(store().past).toHaveLength(2);

    store().undo();
    expect(findElement("el-shaft")?.parameterOverrides.efficiency_pct).toBe(95);
    store().undo();
    expect(findElement("el-shaft")?.parameterOverrides).toEqual({});
  });

  it("a drag is one undo step (beginHistory + moves)", async () => {
    await start();
    store().beginHistory();
    for (const x of [5, 10, 15]) store().moveElement("el-bat", { x, y: 0 });
    expect(store().past).toHaveLength(1);
    expect(findElement("el-bat")?.position).toEqual({ x: 15, y: 0 });
    store().undo();
    expect(findElement("el-bat")?.position).toEqual({ x: 0, y: 0 });
  });

  it("keeps at most 50 undo steps", async () => {
    await start();
    for (let i = 0; i < 60; i++) store().addCase();
    expect(store().past).toHaveLength(50);
    for (let i = 0; i < 60; i++) store().undo();
    // the oldest 10 steps were dropped, so undo stops 10 cases short
    expect(store().project?.cases).toHaveLength(11);
  });

  it("keeps at most 50 drag steps too", async () => {
    await start();
    for (let x = 1; x <= 60; x++) {
      store().beginHistory();
      store().moveElement("el-bat", { x, y: 0 });
    }
    expect(store().past).toHaveLength(50);
    for (let i = 0; i < 60; i++) store().undo();
    // the oldest 10 drags were dropped
    expect(findElement("el-bat")?.position).toEqual({ x: 10, y: 0 });
  });
});

describe("elements and wiring", () => {
  it("adds an element with a numbered label and selects it", async () => {
    await start();
    store().addElement("battery.generic", { x: 40, y: 60 });
    const added = rootSystem().elements.at(-1)!;
    expect(added.componentDefId).toBe("battery.generic");
    expect(added.label).toBe(`${defName("battery.generic")} 2`);
    expect(added.position).toEqual({ x: 40, y: 60 });
    expect(store().selectedElementId).toBe(added.id);
    expect(store().dirty).toBe(true);
  });

  it("ignores unknown component types", async () => {
    await start();
    store().addElement("no.such.component", { x: 0, y: 0 });
    expect(allElementIds()).toHaveLength(5);
    expect(store().dirty).toBe(false);
  });

  it("a System container gets its own sub-system, and deleting it removes the whole subtree", async () => {
    await start();
    store().addElement("container.system", { x: 0, y: 0 });
    const container = rootSystem().elements.at(-1)!;
    expect(container.isSubSystem).toBe(true);
    const sub = store().project!.systems.find((s) => s.id === container.subSystemId);
    expect(sub?.parentId).toBe("sys-root");

    store().setActiveSystem(sub!.id);
    store().addElement("signal.constant", { x: 0, y: 0 });
    const inner = store().selectedElementId!;
    store().setActiveSystem("sys-root");

    store().removeElements([container.id]);
    expect(store().project!.systems).toHaveLength(1);
    expect(allElementIds()).not.toContain(container.id);
    expect(allElementIds()).not.toContain(inner);
  });

  it("deleting an element drops the wires and data-bus links on it and clears the selection", async () => {
    await start();
    store().addConnection("el-const", "sig_out", "el-motor", "sig_demand_in");
    expect(store().project!.dataBusConnections).toHaveLength(1);

    store().select("el-bat");
    store().removeElements(["el-bat", "el-const"]);
    expect(allElementIds()).not.toContain("el-bat");
    expect(rootSystem().connections).toHaveLength(0);
    expect(store().project!.dataBusConnections).toHaveLength(0);
    expect(store().selectedElementId).toBeNull();

    store().undo();
    expect(allElementIds()).toContain("el-bat");
    expect(rootSystem().connections.map((c) => c.id)).toEqual(["c-1"]);
  });

  it("deleting parts together with other wires is one undo step (UX-39)", async () => {
    await start();
    store().addConnection("el-node", "t2", "el-motor", "pos");
    const wire = rootSystem().connections[1].id;
    const steps = store().past.length;

    store().removeElements(["el-bat"], [wire]);
    expect(allElementIds()).not.toContain("el-bat");
    expect(rootSystem().connections).toHaveLength(0);
    expect(store().past).toHaveLength(steps + 1);

    store().undo();
    expect(allElementIds()).toContain("el-bat");
    expect(rootSystem().connections).toHaveLength(2);
  });

  it("wires two compatible ports", async () => {
    await start();
    store().addConnection("el-node", "t2", "el-motor", "pos");
    const wires = rootSystem().connections;
    expect(wires).toHaveLength(2);
    expect(wires[1]).toMatchObject({
      sourceElementId: "el-node",
      sourcePortId: "t2",
      targetElementId: "el-motor",
      targetPortId: "pos",
    });
    expect(store().dirty).toBe(true);
  });

  it("refuses to wire ports of different kinds and says why", async () => {
    await start();
    store().addConnection("el-motor", "shaft", "el-node", "t2");
    store().addConnection("el-const", "sig_out", "el-node", "t2");
    expect(rootSystem().connections).toHaveLength(1);
    expect(store().project!.dataBusConnections).toHaveLength(0);
    expect(store().dirty).toBe(false);
    expect(messages().filter((m) => m.startsWith("error:"))).toHaveLength(2);
  });

  it("ignores a duplicate wire drawn in either direction", async () => {
    await start();
    store().addConnection("el-bat", "pos", "el-node", "t1");
    store().addConnection("el-node", "t1", "el-bat", "pos");
    expect(rootSystem().connections).toHaveLength(1);
    expect(store().past).toHaveLength(0);
  });

  it("moves a wire end in one undo step, and keeps the wire when the move is refused", async () => {
    await start();
    const [wire] = rootSystem().connections; // el-bat.pos -> el-node.t1
    store().addConnection("el-bat", "pos", "el-node", "t2", wire.id);
    expect(rootSystem().connections).toEqual([
      expect.objectContaining({ sourceElementId: "el-bat", targetElementId: "el-node", targetPortId: "t2" }),
    ]);
    store().undo();
    expect(rootSystem().connections).toEqual([wire]);

    store().addConnection("el-node", "t2", "el-motor", "pos");
    const [, other] = rootSystem().connections;
    store().addConnection("el-bat", "pos", "el-node", "t1", other.id); // the same as `wire`
    expect(rootSystem().connections).toEqual([wire, other]);
  });

  it("stores signal wiring as a data-bus link", async () => {
    await start();
    store().addConnection("el-const", "sig_out", "el-motor", "sig_demand_in");
    expect(rootSystem().connections).toHaveLength(1);
    expect(store().project!.dataBusConnections).toEqual([
      expect.objectContaining({
        element1Id: "el-const",
        port1Id: "sig_out",
        element2Id: "el-motor",
        port2Id: "sig_demand_in",
      }),
    ]);
  });

  it("links a signal to a port added on a Monitor (UX-40)", async () => {
    await start();
    store().addElement("signal.monitor", { x: 0, y: 0 });
    const monitor = store().selectedElementId!;
    store().setDynamicPorts(monitor, [
      { id: "in_1", name: "in_1", direction: "input", kind: "signal", unitGroup: "No Unit" },
    ]);
    store().addDataBus("el-const", "sig_out", monitor, "in_1");
    expect(store().project!.dataBusConnections).toEqual([
      expect.objectContaining({ element1Id: "el-const", port1Id: "sig_out", element2Id: monitor, port2Id: "in_1" }),
    ]);
  });

  it("refuses a signal link between two inputs or two outputs and says why (UX-15)", async () => {
    await start();
    store().addElement("mech.brake", { x: 0, y: 0 });
    const brake = findElement(store().selectedElementId!)!;
    store().addDataBus("el-motor", "sig_demand_in", brake.id, "sig_demand_in");
    store().addDataBus("el-const", "sig_out", "el-bat", "sig_soc");
    expect(store().project!.dataBusConnections).toEqual([]);
    const why = "a signal runs from an output to an input, so no data would flow. Not connected.";
    expect(messages()).toContain(
      `error: 'Motor · Traction Command' and '${brake.label} · Brake Command' are both inputs: ${why}`,
    );
    expect(messages()).toContain(`error: 'Demand · Output' and 'Battery · SOC' are both outputs: ${why}`);
  });

  it("swaps an input's source in one undo step; picking its source again changes nothing (UX-15)", async () => {
    await start();
    store().addDataBus("el-const", "sig_out", "el-motor", "sig_demand_in");
    const [link] = store().project!.dataBusConnections;
    const steps = store().past.length;
    store().addDataBus("el-bat", "sig_soc", "el-motor", "sig_demand_in", link.id);
    expect(store().project!.dataBusConnections).toEqual([
      expect.objectContaining({ element1Id: "el-bat", port1Id: "sig_soc", element2Id: "el-motor" }),
    ]);
    expect(store().past).toHaveLength(steps + 1);
    expect(messages()).toContain("info: Data bus: Battery · SOC → Motor · Traction Command connected.");
    store().undo();
    expect(store().project!.dataBusConnections).toEqual([link]);
    store().addDataBus("el-motor", "sig_demand_in", "el-const", "sig_out", link.id);
    expect(store().project!.dataBusConnections).toEqual([link]);
    expect(store().past).toHaveLength(steps);
  });

  it("removes wires and data-bus links by id, undoably", async () => {
    await start();
    store().addConnection("el-const", "sig_out", "el-motor", "sig_demand_in");
    const dbc = store().project!.dataBusConnections[0].id;
    store().removeElements([], ["c-1", dbc]);
    expect(rootSystem().connections).toHaveLength(0);
    expect(store().project!.dataBusConnections).toHaveLength(0);
    store().undo();
    expect(rootSystem().connections).toHaveLength(1);
    expect(store().project!.dataBusConnections).toHaveLength(1);
  });
});

describe("data checks gate", () => {
  const error: DataCheck = { level: "error", text: "Port 'pos' is not connected." };

  it("Data Checks stores the engine's findings", async () => {
    await start();
    api.validateProject.mockResolvedValue([error]);
    const checks = await store().runDataChecks();
    expect(checks).toEqual([error]);
    expect(store().dataChecks).toEqual([error]);
    expect(store().checking).toBe(false);
    // a summary, not a problem: the problems are in the Problems list
    expect(messages()).toContain("info: Data Checks: 1 error, 0 warnings.");
  });

  it("an imported lap's message gives the file's fingerprint in 8 characters, not 64", async () => {
    await start();
    const p = store().project!;
    const driver = el("el-drv", "driver.driver", "Driver");
    useProjectStore.setState({ project: { ...p, systems: [{ ...p.systems[0], elements: [...p.systems[0].elements, driver] }] } });
    const lap = { duration_s: 60, distance_m: 1000, repeated: 1, profile: "0:0; 60:10" };
    store().addImportedLap(lap as never, "Lap", "d76709fa" + "0".repeat(56));
    const said = messages().find((m) => m.includes("Imported lap added"));
    expect(said).toContain("; file fingerprint d76709fa. ");
    expect(said).not.toMatch(/[0-9a-f]{9}/);
  });

  it("a flying lap starts the car at the lap's first speed; a lap from rest is added as before", async () => {
    // app pass 2, defect 8: the car started at 0 km/h with the target at 109
    await start();
    const p = store().project!;
    const parts = [el("el-drv", "driver.driver", "Driver"), el("el-veh", "vehicle.body", "Vehicle")];
    useProjectStore.setState({ project: { ...p, systems: [{ ...p.systems[0], elements: [...p.systems[0].elements, ...parts] }] } });
    const added = () => store().project!.cases.at(-1)!.parameterOverrides!;
    store().addImportedLap({ duration_s: 60, distance_m: 1000, repeated: 1, profile: "0:109.083; 0.2:99.624; 60:80" } as never, "Flying", "0".repeat(64));
    expect(added()["el-veh"]).toEqual({ initial_speed_kmh: 109.083 });
    expect(messages().at(-1)).toContain("The car starts at the lap's first speed, 109.1 km/h.");
    store().addImportedLap({ duration_s: 60, distance_m: 1000, repeated: 1, profile: "0:0; 60:80" } as never, "Standing", "0".repeat(64));
    expect(Object.keys(added())).toHaveLength(1); // the Driving Task's profile only
    expect(messages().at(-1)).not.toContain("starts at");
  });

  it("with two Vehicles an imported lap sets neither one's Initial Speed, and says why", async () => {
    // a model runs with one Vehicle, the one its Driver drives; a run refuses a second
    await start();
    const p = store().project!;
    const parts = [el("el-drv", "driver.driver", "Driver"), el("el-v1", "vehicle.body", "Vehicle"), el("el-v2", "vehicle.body", "Vehicle 2")];
    useProjectStore.setState({ project: { ...p, systems: [{ ...p.systems[0], elements: [...p.systems[0].elements, ...parts] }] } });
    store().addImportedLap({ duration_s: 60, distance_m: 1000, repeated: 1, profile: "0:109.083; 60:80" } as never, "Flying", "0".repeat(64));
    expect(Object.keys(store().project!.cases.at(-1)!.parameterOverrides!)).toHaveLength(1);
    expect(messages().at(-1)).not.toContain("The car starts at");
    expect(messages().at(-1)).toContain("The project has 2 Vehicles and a run takes one, so no Initial Speed was set");
  });

  it("an empty project shows no problem, and its run is refused in one plain sentence", async () => {
    // app pass 2, crowding 17: a brand-new project showed a red "1 error"
    await start();
    store().newProject();
    const { problemCounts } = await import("./projectStore");
    api.validateProject.mockResolvedValue([{ level: "error", text: "The diagram is empty: add parts first." }]);
    expect(await store().runDataChecks()).toEqual([]);
    expect(store().dataChecks).toEqual([]);
    expect(problemCounts(store())).toEqual({ errors: 0, warnings: 0 });
    await store().run();
    expect(api.runSimulationLive).not.toHaveBeenCalled();
    expect(messages()).toContain(
      "error: Nothing to run yet: the diagram is empty. Add parts from Components, or start from an example.",
    );
  });

  it("an error-level check blocks the run before it reaches the engine", async () => {
    await start();
    api.validateProject.mockResolvedValue([error]);
    await store().run();
    expect(api.runSimulationLive).not.toHaveBeenCalled();
    expect(store().running).toBe(false);
    expect(messages()).toContain("error: Run blocked — fix 1 data-check error first.");
  });

  it("a model the engine refuses to read does not run: its values are listed in Problems, one line in Messages", async () => {
    vi.useFakeTimers();
    await start();
    const { problemCounts } = await import("./projectStore");
    const rows = [
      { elementId: "el-bat", part: "Battery", paramKey: "capacity_kWh", text: "Usable Capacity: must be a number (got nothing)", code: "float_type at …" },
    ];
    // the engine's 422, as api.ts makes it: the text, and the rows
    const refusal = Object.assign(new Error("Battery · Usable Capacity: must be a number (got nothing)"), { status: 422, refusals: rows });
    api.validateProject.mockRejectedValue(refusal);
    const forward = vi.spyOn(useUIStore.getState(), "focusPanel");
    await store().run();
    expect(api.runSimulationLive).not.toHaveBeenCalled();
    expect(store().running).toBe(false);
    expect(store().refused).toEqual(rows);
    expect(store().checksError).toBeNull();
    expect(forward).toHaveBeenLastCalledWith("data-checks");
    const said = messages().filter((m) => m.startsWith("error") || m.startsWith("warning"));
    expect(said).toEqual(["error: The engine refused the model: 1 problem, listed in Problems."]);
    expect(problemCounts(store())).toEqual({ errors: 1, warnings: 0 });
    // read again after the fix: the rows go by themselves
    api.validateProject.mockResolvedValue([]);
    store().renameElement("el-bat", "Pack");
    await vi.advanceTimersByTimeAsync(600);
    expect(store().refused).toBeNull();
  });

  it("an error about another case's own values does not block this case", async () => {
    await start();
    engineFinishesRuns();
    const other: DataCheck = { level: "error", text: "Case 'Lap': A lap case needs a Race Track.", caseId: "case-lap" };
    api.validateProject.mockResolvedValue([other]);
    await store().run();
    expect(api.runSimulationLive).toHaveBeenCalledTimes(1);
    expect(messages()).not.toContain("error: Run blocked — fix 1 data-check error first.");
    // the same error about the case being run blocks it
    api.validateProject.mockResolvedValue([{ ...other, caseId: store().activeCaseId }]);
    await store().run();
    expect(api.runSimulationLive).toHaveBeenCalledTimes(1);
    expect(messages()).toContain("error: Run blocked — fix 1 data-check error first.");
  });
});

describe("data checks follow the model", () => {
  const error: DataCheck = { level: "error", text: "Port 'pos' is not connected." };
  afterEach(() => {
    vi.useRealTimers();
  });

  it("the model is re-checked quietly 600 ms after the last edit", async () => {
    vi.useFakeTimers();
    await start();
    api.validateProject.mockResolvedValue([error]);
    await store().runDataChecks();
    api.validateProject.mockResolvedValue([]);
    store().renameElement("el-bat", "Pack");
    await vi.advanceTimersByTimeAsync(500);
    store().addElement("signal.constant", { x: 10, y: 10 });
    await vi.advanceTimersByTimeAsync(500);
    expect(api.validateProject).toHaveBeenCalledTimes(1); // Data Checks only, so far
    await vi.advanceTimersByTimeAsync(100);
    expect(api.validateProject).toHaveBeenCalledTimes(2);
    expect(api.validateProject).toHaveBeenLastCalledWith(store().project);
    expect(store().dataChecks).toEqual([]);
    expect(messages().filter((m) => m.includes("Data Checks"))).toHaveLength(1); // no log line of its own
  });

  it("says why the Data Checks could not run, keeps the last ones, and clears that when they run again", async () => {
    vi.useFakeTimers();
    await start();
    api.validateProject.mockResolvedValue([error]);
    await store().runDataChecks();
    expect(store().checksError).toBeNull();
    api.validateProject.mockRejectedValue(new TypeError("Failed to fetch"));
    store().renameElement("el-bat", "Pack");
    await vi.advanceTimersByTimeAsync(600);
    expect(store().checksError).toBe("the engine could not be reached");
    expect(store().dataChecks).toEqual([error]); // the last ones that ran
    // pressed by hand: the engine's own words, in Messages too
    api.validateProject.mockRejectedValue(new Error("name: Field required"));
    const forward = vi.spyOn(useUIStore.getState(), "focusPanel");
    await store().runDataChecks();
    expect(store().checksError).toBe("name: Field required");
    expect(messages()).toContain("error: The Data Checks could not run: name: Field required");
    expect(forward).toHaveBeenLastCalledWith("data-checks"); // the notice that says why is in Problems
    api.validateProject.mockResolvedValue([]);
    store().renameElement("el-bat", "Pack 2");
    await vi.advanceTimersByTimeAsync(600);
    expect(store().checksError).toBeNull();
    expect(store().dataChecks).toEqual([]);
  });

  it("re-checks an edit made while the first Data Checks were waiting for the engine", async () => {
    vi.useFakeTimers();
    await start();
    let reply!: (checks: DataCheck[]) => void;
    api.validateProject.mockReturnValueOnce(new Promise((resolve) => (reply = resolve)));
    const checking = store().runDataChecks();
    store().renameElement("el-bat", "Pack");
    reply([error]);
    await checking;
    api.validateProject.mockResolvedValue([]);
    await vi.advanceTimersByTimeAsync(600);
    expect(api.validateProject).toHaveBeenCalledTimes(2);
    expect(api.validateProject).toHaveBeenLastCalledWith(store().project);
    expect(store().dataChecks).toEqual([]);
  });

  it("checks an opened model and every edit quietly, and waits for a run to end", async () => {
    vi.useFakeTimers();
    api.validateProject.mockResolvedValue([error]);
    await start();
    expect(api.validateProject).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(600);
    // nobody pressed Data Checks
    expect(api.validateProject).toHaveBeenCalledTimes(1);
    expect(api.validateProject).toHaveBeenLastCalledWith(store().project);
    expect(store().dataChecks).toEqual([error]);
    api.validateProject.mockResolvedValue([]);
    store().renameElement("el-bat", "Pack");
    await vi.advanceTimersByTimeAsync(600);
    expect(api.validateProject).toHaveBeenCalledTimes(2);
    expect(api.validateProject).toHaveBeenLastCalledWith(store().project);
    expect(store().dataChecks).toEqual([]);
    expect(messages().filter((m) => m.includes("Data Checks"))).toEqual([]); // quietly

    // a run the test ends: its gate checks the model
    let finish!: () => void;
    api.runSimulationLive.mockImplementation((_project, caseId) => ({
      setParam: vi.fn(),
      cancel: vi.fn(),
      done: new Promise((resolve) => {
        finish = () => resolve({ caseId, status: "success", messages: [], channels: [], summary: [] });
      }),
    }));
    const run = store().run();
    await vi.advanceTimersByTimeAsync(0);
    expect(store().running).toBe(true);
    store().renameElement("el-bat", "Pack 2");
    await vi.advanceTimersByTimeAsync(2000);
    expect(api.validateProject).toHaveBeenCalledTimes(3); // and the gate only
    finish();
    await run;
    await vi.advanceTimersByTimeAsync(600);
    expect(api.validateProject).toHaveBeenCalledTimes(4);
  });
});

describe("the Problems list", () => {
  const check = (level: DataCheck["level"], text: string, elementIds?: string[]): DataCheck => ({
    level,
    text,
    elementId: elementIds?.[0],
    elementIds,
  });
  const run = (status: SimRun["status"], messages: SimResult["messages"]): SimRun => ({
    id: "run-1",
    caseId: "case-1",
    caseName: "City",
    startedAt: 1000,
    status,
    result: { caseId: "case-1", status: "success", messages, channels: [], summary: [] },
  });

  it("lists the checks and the latest finished run's warnings and errors, errors first", async () => {
    const { problemsOf, problemCounts } = await import("./projectStore");
    const project = fixture();
    const checks = [
      check("warning", "Only the first Ambient sets the air density.", ["el-bat", "el-gone"]),
      check("info", "'Battery' has an unconnected negative (−) terminal.", ["el-bat"]),
      { level: "error", text: "Old engine: one part.", elementId: "el-motor" } as DataCheck,
    ];
    const finished = run("warning", [
      { level: "info", text: "Run finished." },
      { level: "warning", text: "Battery 'Battery' reached minimum SOC at t = 97 s." },
      { level: "error", text: "'Motor.torque' left its map." },
      { level: "warning", text: "Cycle not followed." },
    ]);
    const problems = problemsOf(checks, finished, project);
    expect(problems.map((p) => [p.level, p.text, p.elementIds, p.source === "check" ? "check" : "run"])).toEqual([
      ["error", "Old engine: one part.", ["el-motor"], "check"],
      ["error", "'Motor.torque' left its map.", ["el-motor"], "run"],
      ["warning", "Only the first Ambient sets the air density.", ["el-bat"], "check"], // a part no longer there is left out
      ["warning", "Battery 'Battery' reached minimum SOC at t = 97 s.", ["el-bat"], "run"],
      ["warning", "Cycle not followed.", [], "run"],
      ["info", "'Battery' has an unconnected negative (−) terminal.", ["el-bat"], "check"],
    ]);
    expect(problems[1].source).toEqual({ caseName: "City", startedAt: 1000, changedSince: 0 });
    // the counters count the same rows
    expect(problemCounts({ dataChecks: checks, runs: [finished] })).toEqual({ errors: 2, warnings: 3 });
    // a run still going has not finished: the one before it counts
    expect(problemsOf(checks, run("running", [{ level: "error", text: "x" }]), project)).toHaveLength(3);
    expect(problemCounts({ dataChecks: checks, runs: [run("running", [{ level: "error", text: "x" }]), finished] })).toEqual({
      errors: 2,
      warnings: 3,
    });
    expect(problemCounts({ dataChecks: null, runs: [] })).toEqual({ errors: 0, warnings: 0 });
  });

  it("lists a model warning the run repeats once", async () => {
    const { problemsOf, problemCounts } = await import("./projectStore");
    const twice = "Only the first Ambient ('Ambient 1') sets the air density.";
    const checks = [check("warning", twice)];
    const finished = run("warning", [{ level: "warning", text: twice }]);
    expect(problemsOf(checks, finished, fixture()).map((p) => p.source)).toEqual(["check"]);
    expect(problemCounts({ dataChecks: checks, runs: [finished] })).toEqual({ errors: 0, warnings: 1 });
    // once the model is fixed, the run's copy is what is left
    expect(problemCounts({ dataChecks: [], runs: [finished] })).toEqual({ errors: 0, warnings: 1 });
  });

  it("lists a lap case's warning the run repeats once", async () => {
    const { problemsOf, problemCounts } = await import("./projectStore");
    const text = "Gearbox 'Gearbox' stays in gear 1 for the whole lap: a lap case does not shift gears.";
    const checks = [check("warning", `Case 'City': ${text}`), check("warning", `Case 'Other': ${text}`)];
    const finished = run("warning", [{ level: "warning", text }]);
    expect(problemsOf(checks, finished, fixture()).map((p) => p.source)).toEqual(["check", "check"]);
    expect(problemCounts({ dataChecks: checks, runs: [finished] })).toEqual({ errors: 0, warnings: 2 });
  });
});

describe("run history", () => {
  /** Run the active case `n` times; the ids of the runs, oldest first. */
  async function runTimes(n: number): Promise<string[]> {
    const ids: string[] = [];
    for (let i = 0; i < n; i++) {
      await store().run();
      ids.push(store().activeRunId!);
    }
    return ids;
  }

  it("a failed run's reasons are in Messages, once each (app pass #2)", async () => {
    await start();
    api.validateProject.mockResolvedValue([]);
    const refused = "Not run: The new engine refused it. [NEW-FAILED: ELEC-NO-GROUND]";
    const streamedText = "Solver stopped at t = 3 s";
    api.runSimulationLive.mockImplementation((_project, caseId, callbacks = {}) => {
      callbacks.onMessage?.({ level: "error", text: streamedText });
      return {
        setParam: vi.fn(),
        cancel: vi.fn(),
        done: Promise.resolve({
          caseId,
          status: "failed",
          messages: [
            { level: "error", text: streamedText },
            { level: "error", text: refused },
          ],
          channels: [],
          summary: [],
        }),
      };
    });
    await store().run();
    const log = messages();
    expect(log.filter((m) => m === `error: ${streamedText}`)).toHaveLength(1);
    expect(log).toContain(`error: ${refused}`);
    expect(log).toContain("error: 'Case 1' failed.");
    expect(log.join("\n")).not.toMatch(/see messages above/);
  });

  it("a finished run is stored newest first and becomes the active run", async () => {
    await start();
    engineFinishesRuns();
    const [first, second] = await runTimes(2);
    const s = store();
    expect(api.runSimulationLive).toHaveBeenCalledTimes(2);
    expect(s.runs.map((r) => r.id)).toEqual([second, first]);
    expect(s.activeRunId).toBe(second);
    expect(s.runs[0]).toMatchObject({ caseId: "case-1", caseName: "Case 1", status: "success" });
    expect(s.running).toBe(false);
  });

  it("keeps only the 20 newest runs", async () => {
    await start();
    engineFinishesRuns();
    const ids = await runTimes(22);
    expect(store().runs.map((r) => r.id)).toEqual(ids.slice(2).reverse());
  });

  it("the acceleration test adds its case once, then reruns it", async () => {
    await start();
    engineFinishesRuns();
    await store().runAccelerationTest();
    const accel = store().project!.cases.filter((c) => c.kind === "acceleration");
    expect(accel).toEqual([
      {
        id: expect.any(String),
        name: "Acceleration 75 m",
        duration: 25,
        timeStep: 0.01,
        kind: "acceleration",
        endDistance: 75,
        startLine: 0.3,
      },
    ]);
    expect(store().activeCaseId).toBe(accel[0].id);
    expect(api.runSimulationLive.mock.lastCall![1]).toBe(accel[0].id);

    store().setActiveCase("case-1");
    await store().runAccelerationTest();
    expect(store().project!.cases).toHaveLength(2);
    expect(store().activeCaseId).toBe(accel[0].id);
    expect(api.runSimulationLive).toHaveBeenCalledTimes(2);
    expect(api.runSimulationLive.mock.lastCall![1]).toBe(accel[0].id);
  });

  it("a new run keeps the runs the user overlaid (RES-19)", async () => {
    await start();
    engineFinishesRuns();
    const [first] = await runTimes(2);
    store().toggleOverlayRun(first);
    await store().run();
    expect(store().overlayRunIds).toEqual([first]);
  });

  it("a run that drops out of the 20 kept is no longer overlaid, so the colours stay in step", async () => {
    await start();
    engineFinishesRuns();
    const [oldest, middle] = await runTimes(3);
    store().toggleOverlayRun(oldest);
    store().toggleOverlayRun(middle);
    await runTimes(20 - 2); // the store keeps 20 runs
    const ids = store().runs.map((r) => r.id);
    expect(ids).toHaveLength(20);
    expect(ids).not.toContain(oldest);
    expect(store().overlayRunIds).toEqual([middle]);
  });

  it("the previous run of a case is its newest finished run before, sweep points included (RES-10, RES-19)", () => {
    const run = (id: string, startedAt: number, extra: Partial<SimRun> = {}) =>
      ({ id, caseId: "c", startedAt, status: "success", ...extra }) as SimRun;
    const runs = [
      run("now", 9, { status: "running" }),
      run("other-case", 8, { caseId: "x" }),
      run("stopped", 7, { status: "cancelled", incomplete: "stopped at t = 3 s" }),
      run("failed", 6, { status: "failed" }),
      run("lost", 5, { status: "failed", incomplete: "connection lost" }),
      run("point", 4, { sweepId: "sw", sweepValue: 2 }),
      run("warning", 3, { status: "warning" }),
      run("oldest", 1),
    ];
    const previous = (before?: number) => previousRunOf("c", runs, before)?.id;
    expect(previous()).toBe("point"); // the newest finished one (not the running one)
    expect(previous(4)).toBe("warning"); // a warning is finished
    expect(previous(3)).toBe("oldest");
    expect(previous(1)).toBeUndefined();
    expect(previousRunOf("x", runs, 8)).toBeUndefined();
  });

  it("removing the active run falls back to the newest one left; Clear empties the history", async () => {
    await start();
    engineFinishesRuns();
    const [oldest, middle, newest] = await runTimes(3);
    store().setActiveRun(middle);
    store().removeRun(oldest);
    expect(store().activeRunId).toBe(middle); // another run's removal leaves it be
    store().removeRun(middle);
    expect(store().runs.map((r) => r.id)).toEqual([newest]);
    expect(store().activeRunId).toBe(newest);
    store().clearRuns();
    expect(store().runs).toEqual([]);
    expect(store().activeRunId).toBeNull();
  });
});

describe("stored runs", () => {
  /** A finished run of the fixture's case that started at `startedAt`. */
  function run(id: string, startedAt: number, extra: Partial<SimRun> = {}): SimRun {
    const result = { caseId: "case-1", status: "success" as const, messages: [], channels: [], summary: [] };
    return { id, caseId: "case-1", caseName: "Case 1", startedAt, status: "success", result, ...extra };
  }
  /** Put runs on the engine's disk for a project. */
  function stored(projectId: string, runs: SimRun[]) {
    for (const r of runs) folder(projectId).set(r.id, r);
  }
  /** `n` stored runs of the fixture, run-0 the oldest. */
  const history = (n: number) => Array.from({ length: n }, (_, i) => run(`run-${i}`, 1_000 + i));
  const shownIds = () => store().runs.map((r) => r.id);

  it("opening a project lists its stored runs and reads the newest 20", async () => {
    stored("fixture", history(22));
    await start();
    await settled();
    expect(api.listRuns).toHaveBeenCalledWith("fixture");
    expect(store().storedRunCount).toBe(22);
    expect(shownIds()).toEqual(history(22).slice(2).reverse().map((r) => r.id));
    expect(api.fetchRun).toHaveBeenCalledTimes(20);
    expect(api.fetchRun).not.toHaveBeenCalledWith("fixture", "run-0");
    expect(store().activeRunId).toBe("run-21");
    expect(store().runsLoading).toBe(false);
  });

  it("an older stored run is listed for the table, read when ticked and let go when unticked", async () => {
    stored("fixture", history(22));
    await start();
    await settled();
    // every stored run is listed, with its figures, the oldest two unread
    expect(store().runIndex.map((e) => e.id)).toEqual(history(22).reverse().map((r) => r.id));
    expect(api.fetchRun).not.toHaveBeenCalledWith("fixture", "run-0");
    expect(await store().loadStoredRun("run-0")).toBe(true);
    expect(api.fetchRun).toHaveBeenCalledWith("fixture", "run-0");
    store().toggleOverlayRun("run-0");
    expect(shownIds().at(-1)).toBe("run-0");
    // read once: a second tick finds it in memory
    expect(await store().loadStoredRun("run-0")).toBe(true);
    expect(api.fetchRun).toHaveBeenCalledTimes(21);
    // unticked, it leaves memory; the newest 20 stay
    store().toggleOverlayRun("run-0");
    expect(shownIds()).toEqual(history(22).slice(2).reverse().map((r) => r.id));
    // shown, it stays while it is shown
    await store().loadStoredRun("run-1");
    store().setActiveRun("run-1");
    expect(shownIds()).toContain("run-1");
    store().setActiveRun("run-21");
    expect(shownIds()).not.toContain("run-1");
    // a run that cannot be read is not drawn, and says why
    expect(await store().loadStoredRun("run-gone")).toBe(false);
    expect(messages().at(-1)).toMatch(/^warning: The stored run could not be read: 404/);
  });

  it("a new run joins the list of stored runs; a deleted one leaves it", async () => {
    stored("fixture", history(2));
    await start();
    await settled();
    engineFinishesRuns();
    await store().run();
    const fresh = store().activeRunId!;
    expect(store().runIndex.map((e) => e.id)).toEqual([fresh, "run-1", "run-0"]);
    await store().removeRun("run-0");
    expect(store().runIndex.map((e) => e.id)).toEqual([fresh, "run-1"]);
  });

  it("a stored run that cannot be read is left out and reported", async () => {
    stored("fixture", history(3));
    api.fetchRun.mockImplementation(async (_projectId, runId) => {
      if (runId === "run-1") throw new Error("500 corrupt file");
      return run(runId, 1_000 + Number(runId.slice(4)));
    });
    await start();
    await settled();
    expect(shownIds()).toEqual(["run-2", "run-0"]);
    expect(messages()).toContain("warning: 1 stored run could not be read and is not listed.");
  });

  it("a project whose runs cannot be listed opens without them, with a warning", async () => {
    api.listRuns.mockRejectedValue(new Error("500 disk unreadable"));
    await start();
    await settled();
    expect(store().runs).toEqual([]);
    expect(store().runsLoading).toBe(false);
    expect(messages()).toContain("warning: Stored runs could not be listed: 500 disk unreadable");
  });

  it("a finished run is stored with its project", async () => {
    await start();
    engineFinishesRuns();
    await store().run();
    const id = store().activeRunId!;
    expect(api.storeRun).toHaveBeenCalledTimes(1);
    expect(api.storeRun.mock.calls[0][0]).toBe("fixture");
    expect(api.storeRun.mock.calls[0][1]).toMatchObject({ id, caseId: "case-1", status: "success" });
    expect(api.storeRun.mock.calls[0][1].incomplete).toBeUndefined();
    expect(store().storedRunCount).toBe(1);
    expect(folder("fixture").has(id)).toBe(true);
  });

  it("runs the disk budget deleted drop out of the history, with a warning", async () => {
    stored("fixture", history(2));
    await start();
    await settled();
    engineFinishesRuns();
    api.storeRun.mockResolvedValueOnce({ saved: "x", stored: 2, bytes: 0, budget: 500 * 2 ** 20, pruned: ["run-0"] });
    await store().run();
    expect(shownIds()).toEqual([store().activeRunId, "run-1"]);
    expect(store().storedRunCount).toBe(2);
    expect(messages()).toContain(
      "warning: Stored runs of this project reached the 500 MB disk budget: deleted the oldest run.",
    );
  });

  it("a run that cannot be stored stays listed for this session, with a warning", async () => {
    await start();
    engineFinishesRuns();
    api.storeRun.mockRejectedValueOnce(new Error("507 disk full"));
    await store().run();
    expect(store().runs).toHaveLength(1);
    expect(store().storedRunCount).toBe(0);
    expect(messages()).toContain(
      "warning: Run 'Case 1' could not be stored on disk (507 disk full); it is kept for this session only.",
    );
  });

  it("deleting a run deletes it on disk and lists the next older stored run in its place", async () => {
    stored("fixture", history(21));
    await start();
    await settled();
    expect(shownIds()).not.toContain("run-0");
    await store().removeRun("run-20");
    expect(api.deleteRun).toHaveBeenCalledWith("fixture", "run-20");
    expect(folder("fixture").has("run-20")).toBe(false);
    expect(shownIds()).toHaveLength(20);
    expect(shownIds()).not.toContain("run-20");
    expect(shownIds().at(-1)).toBe("run-0");
    expect(store().activeRunId).toBe("run-19");
    expect(store().storedRunCount).toBe(20);
  });

  it("deleting a run that was never stored is not an error; other failures are", async () => {
    await start();
    engineFinishesRuns();
    api.storeRun.mockRejectedValueOnce(new Error("507 disk full"));
    await store().run();
    await store().removeRun(store().activeRunId!);
    expect(store().runs).toEqual([]);
    expect(messages().filter((m) => m.startsWith("error:"))).toEqual([]);

    stored("fixture", history(1));
    api.deleteRun.mockRejectedValueOnce(new Error("500 file locked"));
    await store().removeRun("run-0");
    expect(messages()).toContain("error: Could not delete the stored run: 500 file locked");
    expect(shownIds()).toEqual(["run-0"]); // still on disk, so listed again
  });

  it("Clear deletes every stored run; when that fails they are listed again", async () => {
    stored("fixture", history(3));
    await start();
    await settled();
    await store().clearRuns();
    expect(api.deleteRuns).toHaveBeenCalledWith("fixture");
    expect(folder("fixture").size).toBe(0);
    expect(store().runs).toEqual([]);
    expect(store().storedRunCount).toBe(0);
    expect(messages()).toContain("info: Deleted 3 stored runs of 'Fixture'.");

    stored("fixture", history(2));
    api.deleteRuns.mockRejectedValueOnce(new Error("500 file locked"));
    await store().clearRuns();
    expect(messages()).toContain("error: Could not delete the stored runs: 500 file locked");
    expect(shownIds()).toEqual(["run-1", "run-0"]);
  });

  it("after a reload the run shown is the newest complete run that is not a sweep point", async () => {
    const sweep = { sweepId: "sweep-1", sweepParam: "Mass", sweepUnit: "kg" };
    stored("fixture", [
      run("single-old", 1_000),
      run("single", 2_000),
      run("single-failed", 3_000, { status: "failed", incomplete: "failed" }),
      run("single-stopped", 4_000, { incomplete: "stopped at t = 12 s" }),
      run("point-1", 5_000, { ...sweep, sweepValue: 1 }),
      run("point-2", 6_000, { ...sweep, sweepValue: 2, incomplete: "stopped at t = 3 s" }),
    ]);
    await start();
    await settled();
    expect(shownIds()[0]).toBe("point-2");
    expect(store().activeRunId).toBe("single");
  });

  it("with no such run, the newest run is shown", async () => {
    const sweep = { sweepId: "sweep-1", sweepParam: "Mass", sweepUnit: "kg" };
    stored("fixture", [
      run("point-1", 5_000, { ...sweep, sweepValue: 1 }),
      run("point-2", 6_000, { ...sweep, sweepValue: 2, incomplete: "stopped at t = 3 s" }),
    ]);
    await start();
    await settled();
    expect(store().activeRunId).toBe("point-2");
  });

  it("stored runs that arrive after another project was opened are dropped", async () => {
    stored("fixture", history(2));
    await store().init();
    let answer!: (index: StoredRunInfo[]) => void;
    api.listRuns.mockReturnValueOnce(new Promise((resolve) => (answer = resolve)));
    api.fetchProject.mockResolvedValueOnce(fixture());
    await store().openProject("fixture");
    api.fetchProject.mockResolvedValue(fixture({ id: "other", name: "Other" }));
    await store().openProject("other");
    answer(history(2).map(info));
    await settled();
    expect(store().project?.id).toBe("other");
    expect(store().runs).toEqual([]);
    expect(api.fetchRun).not.toHaveBeenCalledWith("fixture", expect.anything());
  });
});

describe("run snapshots", () => {
  /** A live run the test finishes by hand, like the engine at the end of a run. */
  function liveRun() {
    let finish!: () => void;
    const handle = { setParam: vi.fn(), cancel: vi.fn(), done: undefined as unknown as Promise<SimResult> };
    api.validateProject.mockResolvedValue([]);
    api.runSimulationLive.mockImplementation((_project, caseId) => {
      handle.done = new Promise((resolve) => {
        finish = () => resolve({ caseId, status: "success", messages: [], channels: [], summary: [] });
      });
      return handle;
    });
    return { handle, finish: () => finish() };
  }

  it("a run carries the model, case settings, app version and fingerprint it was made with", async () => {
    await start();
    engineFinishesRuns();
    const model = store().project!;
    await store().run();
    const snap = store().runs[0].snapshot!;
    expect(snap.project).toEqual(model);
    expect(snap.case).toEqual(model.cases[0]);
    expect(snap.appVersion).toBe("0.1.0");
    expect(snap.modelHash).toMatch(/^[0-9a-f]{64}$/);
    expect(snap.liveEdits).toEqual([]);
    expect(api.storeRun.mock.calls[0][1].snapshot).toEqual(snap); // stored on disk with it
  });

  it("live edits made while it runs are logged; the model stays as the run started", async () => {
    await start();
    const { handle, finish } = liveRun();
    const running = store().run();
    await vi.waitFor(() => expect(api.runSimulationLive).toHaveBeenCalled());
    useProjectStore.setState({ liveT: 12 });
    store().setParameter("el-shaft", "efficiency_pct", 9);
    store().setParameter("el-shaft", "efficiency_pct", 90); // typing: same moment, one edit
    store().setParameter("el-bat", "soc_init", { 0: 1 } as never); // a table is not sent live
    useProjectStore.setState({ liveT: 30 });
    store().setParameter("el-shaft", "efficiency_pct", 91);
    expect(store().runs[0].snapshot!.liveEdits).toHaveLength(2); // shown while it runs
    finish();
    await running;

    expect(handle.setParam).toHaveBeenCalledTimes(3);
    const snap = store().runs[0].snapshot!;
    expect(snap.liveEdits).toEqual([
      { t: 12, elementId: "el-shaft", key: "efficiency_pct", value: 90 },
      { t: 30, elementId: "el-shaft", key: "efficiency_pct", value: 91 },
    ]);
    expect(findElement("el-shaft")?.parameterOverrides.efficiency_pct).toBe(91);
    expect(snap.project.systems[0].elements.find((e) => e.id === "el-shaft")?.parameterOverrides).toEqual({});
  });

  it("the snapshot keeps what ran the run, and the engine's own list of its live edits", async () => {
    await start();
    let finish!: () => void;
    const handle = { setParam: vi.fn(), cancel: vi.fn(), done: undefined as unknown as Promise<SimResult> };
    api.validateProject.mockResolvedValue([]);
    const taken = { t: 12.37, elementId: "el-shaft", key: "efficiency_pct", value: 90 };
    api.runSimulationLive.mockImplementation((_project, caseId) => {
      handle.done = new Promise((resolve) => {
        finish = () =>
          resolve({
            caseId, status: "success", messages: [], channels: [], summary: [],
            engine: "new", engineVersion: "0.1.0", solverOptions: { rtol: 1e-6, atol: 1e-8 },
            liveEdits: [taken],
          });
      });
      return handle;
    });
    const running = store().run();
    await vi.waitFor(() => expect(api.runSimulationLive).toHaveBeenCalled());
    useProjectStore.setState({ liveT: 12 });
    store().setParameter("el-shaft", "efficiency_pct", 90);
    store().setParameter("el-shaft", "ratio", 3); // (one the engine did not make)
    finish();
    await running;
    const snap = store().runs[0].snapshot!;
    expect(snap.liveEdits).toEqual([taken]); // the engine's times, not the app's guess
    expect(snap.engine).toBe("new");
    expect(snap.engineVersion).toBe("0.1.0");
    expect(snap.solverOptions).toEqual({ rtol: 1e-6, atol: 1e-8 });
    expect(api.storeRun.mock.calls[0][1].snapshot).toEqual(snap);
  });

  it("a live edit outside its limits is kept in the model but not sent to the run", async () => {
    await start();
    const { handle, finish } = liveRun();
    const running = store().run();
    await vi.waitFor(() => expect(api.runSimulationLive).toHaveBeenCalled());
    store().setParameter("el-shaft", "efficiency_pct", 150);
    expect(findElement("el-shaft")?.parameterOverrides.efficiency_pct).toBe(150);
    store().setParameter("el-shaft", "efficiency_pct", 95);
    finish();
    await running;
    expect(handle.setParam.mock.calls).toEqual([["el-shaft", "efficiency_pct", 95]]);
    expect(store().runs[0].snapshot!.liveEdits.map((e) => e.value)).toEqual([95]);
  });

  it("each sweep point's snapshot holds its swept value", async () => {
    await start();
    engineFinishesRuns();
    await store().runSweep({ caseId: "case-1", elementId: "el-shaft", paramKey: "efficiency_pct", values: [80, 90] });
    const swept = store()
      .runs.map((r) => r.snapshot!.case.parameterOverrides?.["el-shaft"]?.efficiency_pct)
      .sort();
    expect(swept).toEqual([80, 90]);
    expect(store().project!.cases[0].parameterOverrides).toBeUndefined(); // the project is untouched
  });

  it("a snapshot keeps the model as it ran, and studies are not in it", async () => {
    await start();
    engineFinishesRuns();
    await store().runSweep({ caseId: "case-1", elementId: "el-shaft", paramKey: "efficiency_pct", values: [80] });
    expect(store().studies).toHaveLength(1);
    await store().run();
    const model = store().project!;
    expect(store().runs[0].snapshot!.project).toEqual(model);
    expect("studies" in store().runs[0].snapshot!.project).toBe(false);
    expect(api.runSimulationLive.mock.lastCall![0]).toEqual(model); // what the engine ran
  });

  it("a run's model opens as an unsaved copy, on the run's case", async () => {
    await start();
    engineFinishesRuns();
    store().addCase();
    await store().run();
    const run = store().runs[0];
    store().renameElement("el-bat", "Edited after the run");
    store().openRunModel(run.id);
    const s = store();
    expect(s.project?.id).not.toBe("fixture");
    expect(s.project?.name).toMatch(/^Fixture \(run of .+\)$/);
    expect(s.project?.systems).toEqual(run.snapshot!.project.systems);
    expect(findElement("el-bat")?.label).toBe("Battery");
    expect(s.activeCaseId).toBe(run.caseId);
    expect(s.dirty).toBe(true);
    expect(s.revision).toBeNull();
    expect(messages().some((m) => m.startsWith("info: Opened the model of run 'Case 2'"))).toBe(true);
  });

  it("a run's model opened says how many live edits the run made, not those it left for the next run", async () => {
    await start();
    engineFinishesRuns();
    await store().run();
    const run = store().runs[0];
    const made = { t: 3, elementId: "el-shaft", key: "efficiency_pct", value: 90 };
    const later = { ...made, key: "ratio", value: 3, note: "… on the next run [NEW-LIVE-NEXT-RUN]." };
    useProjectStore.setState({
      runs: [{ ...run, snapshot: { ...run.snapshot!, liveEdits: [made, later] } }],
    });
    store().openRunModel(run.id);
    expect(messages().some((m) => m.includes("the 1 live edit made during the run is listed"))).toBe(true);
  });

  it("a run stored before runs kept a snapshot cannot be opened as a model", async () => {
    folder("fixture").set("old", {
      id: "old",
      caseId: "case-1",
      caseName: "Case 1",
      startedAt: 1_000,
      status: "success",
      result: { caseId: "case-1", status: "success", messages: [], channels: [], summary: [] },
    });
    await start();
    await settled();
    store().openRunModel("old");
    expect(store().project?.id).toBe("fixture");
  });

  it("a re-run is named by what changed since the previous run of its case, and stored with it (RES-10)", async () => {
    await start();
    engineFinishesRuns();
    await store().run();
    expect(store().runs[0].name).toBeUndefined(); // nothing to compare with: its clock time
    store().setParameter("el-shaft", "efficiency_pct", 90);
    await store().run();
    expect(store().runs[0].name).toBe("Mechanical Efficiency 90 %");
    expect(api.storeRun.mock.lastCall![1].name).toBe("Mechanical Efficiency 90 %");
    await store().run();
    expect(store().runs[0].name).toBeUndefined(); // the same model again
  });

  it("sweep points keep their swept value; a stopped run is not the one a re-run is named against (RES-10)", async () => {
    await start();
    engineFinishesRuns();
    await store().run();
    await store().runSweep({ caseId: "case-1", elementId: "el-shaft", paramKey: "efficiency_pct", values: [80, 90] });
    expect(store().runs.filter((r) => r.sweepId).map((r) => r.name)).toEqual([undefined, undefined]);
    // after the sweep, a run compares with its last point (90 %)
    await store().run();
    expect(store().runs[0].name).toBe("Mechanical Efficiency 100 %");

    // a run the engine cut short
    api.runSimulationLive.mockImplementation((_project, caseId) => ({
      setParam: vi.fn(),
      cancel: vi.fn(),
      done: Promise.resolve({
        caseId,
        status: "cancelled" as const,
        messages: [{ level: "info" as const, text: "Simulation cancelled by user at t = 7 s." }],
        channels: [],
        summary: [],
      }),
    }));
    store().setParameter("el-shaft", "efficiency_pct", 50);
    await store().run();
    expect(store().runs[0].incomplete).toBe("stopped at t = 7 s");
    engineFinishesRuns();
    store().setParameter("el-shaft", "efficiency_pct", 100);
    await store().run();
    expect(store().runs[0].name).toBeUndefined(); // as the complete run before the stopped one
  });

  it("a run's name and note are edited and stored again; empty removes them; not while running (RES-10)", async () => {
    await start();
    engineFinishesRuns();
    await store().run();
    const id = store().runs[0].id;
    store().editRun(id, { name: "  Heavier  ", note: "n" });
    expect(store().runs[0]).toMatchObject({ name: "Heavier", note: "n" });
    expect(api.storeRun.mock.lastCall![1]).toMatchObject({ id, name: "Heavier", note: "n" });
    const stores = api.storeRun.mock.calls.length;
    store().editRun(id, { name: "Heavier" }); // no change: not stored again
    expect(api.storeRun.mock.calls.length).toBe(stores);
    store().editRun(id, { name: "" });
    expect(store().runs[0].name).toBeUndefined();
    expect(store().runs[0].note).toBe("n");
    expect("name" in api.storeRun.mock.lastCall![1]).toBe(false);

    const { finish } = liveRun();
    const running = store().run();
    await vi.waitFor(() => expect(api.runSimulationLive).toHaveBeenCalledTimes(2));
    store().editRun(id, { note: "while running" });
    expect(store().runs.find((r) => r.id === id)!.note).toBe("n");
    finish();
    await running;
  });
});

describe("Results plot choices (RES-19)", () => {
  it("are kept per project and case in localStorage, and read back at start-up", async () => {
    const ui = useUIStore.getState();
    ui.setPlotView("p1", "case-1", { channels: ["el-bat:sig_soc"], view: "table" });
    ui.setPlotView("p1", "case-1", { xKey: "el-bat:sig_soc", baselineRunId: null });
    ui.setComparePrevious("p1", false);
    vi.resetModules();
    const again = (await import("./uiStore")).useUIStore.getState();
    expect(again.resultsViews).toEqual({
      p1: {
        comparePrevious: false,
        cases: { "case-1": { channels: ["el-bat:sig_soc"], view: "table", xKey: "el-bat:sig_soc", baselineRunId: null } },
      },
    });
  });

  it("keep the 50 projects changed last", () => {
    const ui = useUIStore.getState();
    for (let i = 0; i <= 50; i++) ui.setPlotView(`p${i}`, "c", { view: "table" });
    ui.setComparePrevious("p1", false);
    const ids = Object.keys(useUIStore.getState().resultsViews);
    expect(ids).toHaveLength(50);
    expect(ids[0]).toBe("p2");
    expect(ids.at(-1)).toBe("p1");
    expect(JSON.parse(localStorage.getItem("lightsim-results-view-v1")!).p0).toBeUndefined();
  });
});

describe("studies", () => {
  const sweep = (values: number[]) =>
    store().runSweep({ caseId: "case-1", elementId: "el-shaft", paramKey: "efficiency_pct", values });
  const range = (n: number, from: number) => Array.from({ length: n }, (_, i) => from + i);

  /** The engine answers each run with an energy figure of twice the swept efficiency. */
  function engineAnswers() {
    api.validateProject.mockResolvedValue([]);
    api.runSimulationLive.mockImplementation((project, caseId) => {
      const eff = Number(project.cases[0].parameterOverrides?.["el-shaft"]?.efficiency_pct ?? 0);
      const summary = [
        { label: "Energy", value: eff * 2, unit: "kWh" },
        { label: "Final SOC", value: 50, unit: "%", notValid: eff > 90 ? "cycle not followed" : null },
      ];
      return {
        setParam: vi.fn(),
        cancel: vi.fn(),
        done: Promise.resolve({ caseId, status: "success" as const, messages: [], channels: [], summary }),
      };
    });
  }

  it("a finished sweep is kept with the runs as a study with its results table", async () => {
    await start();
    engineAnswers();
    const before = store().project;
    await sweep([80, 95]);
    const [study] = store().studies;
    const runIds = store()
      .runs.slice()
      .reverse()
      .map((r) => r.id);
    expect(study).toMatchObject({
      caseId: "case-1",
      caseName: "Case 1",
      factors: [
        {
          elementId: "el-shaft",
          paramKey: "efficiency_pct",
          elementLabel: "Shaft",
          paramLabel: "Mechanical Efficiency",
          unit: "%",
          values: [80, 95],
        },
      ],
      kpis: [
        { label: "Energy", unit: "kWh" },
        { label: "Final SOC", unit: "%" },
      ],
      points: [
        { values: [80], runId: runIds[0], status: "success", kpis: { Energy: 160, "Final SOC": 50 } },
        {
          values: [95],
          runId: runIds[1],
          status: "success",
          kpis: { Energy: 190, "Final SOC": 50 },
          notValid: { "Final SOC": "cycle not followed" },
        },
      ],
    });
    expect(study.id).toBe(store().runs[0].sweepId);
    // PLT-34: stored with the runs; the model is untouched, so nothing to save
    expect(api.storeStudy).toHaveBeenCalledWith("fixture", study);
    expect(store().project).toBe(before);
    expect(store().dirty).toBe(false);
    expect(store().past).toHaveLength(0);
  });

  it("an endurance study counts DNF points alike everywhere and names each run (app pass #9, #10)", async () => {
    await start();
    api.validateProject.mockResolvedValue([]);
    // a 5 kWh pack runs down: at 60 kW the car stops (failed), at 30 kW it
    // crawls to the end on what is left (warning); an 8 kWh pack lasts
    api.runSimulationLive.mockImplementation((project, caseId) => {
      const bat = project.cases[0].parameterOverrides?.["el-bat"] ?? {};
      const small = Number(bat.capacity_kWh) < 6;
      const status = small ? (Number(bat.output_power_limit_kW) > 40 ? "failed" : "warning") : "success";
      const summary = [{ label: "Endurance finished on its energy", value: small ? 0 : 1, unit: "-" }];
      return {
        setParam: vi.fn(),
        cancel: vi.fn(),
        done: Promise.resolve({ caseId, status, messages: [], channels: [], summary }),
      };
    });
    await store().runEnduranceStudy({ caseId: "case-1", batteryId: "el-bat", packs: [5, 8], caps: [30, 60] });
    const sent = api.runStudyLive.mock.calls[0][0];
    expect(sent.points.map((p: { name?: string }) => p.name)).toEqual([
      "5 kWh, 30 kW",
      "5 kWh, 60 kW",
      "8 kWh, 30 kW",
      "8 kWh, 60 kW",
    ]);
    const dnf = messages().filter((m) => m.includes("did not finish (DNF)"));
    expect(dnf).toEqual([
      "warning: Endurance energy study: 5 kWh, 30 kW did not finish (DNF): the pack reached its minimum charge.",
      "warning: Endurance energy study: 5 kWh, 60 kW did not finish (DNF): the pack reached its minimum charge.",
    ]);
    expect(messages().join("\n")).not.toMatch(/Study point|failed\./);
    expect(store().finishNotice?.text).toBe(
      "Endurance energy study finished: 2 of 4 points complete, 2 did not finish (DNF).",
    );
  });

  it("a second 16-point sweep leaves the first study's table intact", async () => {
    await start();
    engineAnswers();
    await sweep(range(16, 60));
    const first = structuredClone(store().studies[0]);
    await sweep(range(16, 80));
    const studies = store().studies;
    expect(studies).toHaveLength(2);
    expect(studies[0]).toEqual(first);
    expect(studies[1].points.map((p) => p.kpis.Energy)).toEqual(range(16, 80).map((v) => v * 2));
    // most of the first sweep's runs have left the 20-run history; its table has not
    expect(store().runs.filter((r) => r.sweepId === first.id)).toHaveLength(4);
    expect(first.points.map((p) => p.kpis.Energy)).toEqual(range(16, 60).map((v) => v * 2));
  });

  it("a stopped sweep lists the stopped point and the points not run", async () => {
    await start();
    api.validateProject.mockResolvedValue([]);
    api.runSimulationLive.mockImplementation((_project, caseId) => {
      let stop!: () => void;
      const done = new Promise<SimResult>((resolve) => {
        stop = () =>
          resolve({
            caseId,
            status: "cancelled",
            messages: [{ level: "info", text: "Simulation cancelled by user at t = 3 s." }],
            channels: [],
            summary: [{ label: "Energy", value: 1, unit: "kWh" }],
          });
      });
      return { setParam: vi.fn(), cancel: vi.fn(() => stop()), done };
    });
    const running = sweep([80, 90, 95]);
    await vi.waitFor(() => expect(api.runSimulationLive).toHaveBeenCalled());
    store().stopRun();
    await running;
    expect(store().studies[0].points).toEqual([
      expect.objectContaining({ values: [80], status: "cancelled", incomplete: "stopped at t = 3 s" }),
      { values: [90], status: "not run", kpis: {} },
      { values: [95], status: "not run", kpis: {} },
    ]);
  });

  it("the engine's status, not the Stop button, marks a run stopped", async () => {
    await start();
    api.validateProject.mockResolvedValue([]);
    const answer = (status: SimResult["status"], text: string) =>
      api.runSimulationLive.mockImplementation((_project, caseId) => ({
        setParam: vi.fn(),
        cancel: vi.fn(),
        done: Promise.resolve({ caseId, status, messages: [{ level: "info" as const, text }], channels: [], summary: [] }),
      }));
    // the engine says it cut the run short: stopped, whoever asked for it
    // (before, only a stop pressed in this window counted)
    answer("cancelled", "Simulation cancelled by user at t = 7 s.");
    await store().run();
    expect(store().runs[0]).toMatchObject({ status: "cancelled", incomplete: "stopped at t = 7 s" });
    // a complete run is not marked, whatever its messages say
    answer("success", "Heater cancelled its request at t = 9 s.");
    await store().run();
    expect(store().runs[0].status).toBe("success");
    expect(store().runs[0].incomplete).toBeUndefined();
  });

  it("a summary value that is not a finite number is left out of the table", async () => {
    await start();
    api.validateProject.mockResolvedValue([]);
    api.runSimulationLive.mockImplementation((_project, caseId) => ({
      setParam: vi.fn(),
      cancel: vi.fn(),
      done: Promise.resolve({
        caseId,
        status: "success" as const,
        messages: [],
        channels: [],
        summary: [
          { label: "Energy", value: 1, unit: "kWh" },
          { label: "Broken", value: null as unknown as number, unit: "-" },
        ],
      }),
    }));
    await sweep([80]);
    expect(store().studies[0].points[0].kpis).toEqual({ Energy: 1 });
  });

  it("undo and redo leave studies alone; a study can be deleted", async () => {
    await start();
    engineAnswers();
    store().renameElement("el-bat", "Pack");
    await sweep([80, 90]);
    const studies = store().studies;
    store().undo();
    expect(findElement("el-bat")?.label).toBe("Battery");
    expect(store().studies).toBe(studies);
    store().redo();
    expect(store().studies).toBe(studies);

    store().removeStudy(studies[0].id);
    expect(store().studies).toEqual([]);
    expect(api.deleteStudy).toHaveBeenCalledWith("fixture", studies[0].id);
    expect(store().runs).toHaveLength(2); // its runs stay in the history
  });

  it("a project's studies come back from the run store when it is opened again", async () => {
    await start();
    engineAnswers();
    await sweep([80, 90]);
    const saved = store().project!;
    const studies = structuredClone(store().studies);
    api.fetchProject.mockResolvedValue(structuredClone(saved));
    api.listStudies.mockResolvedValue(studies);
    await store().openProject(saved.id);
    await vi.waitFor(() => expect(store().studies).toEqual(studies));
  });

  it("studies in an old file or draft move to the run store (PLT-34)", async () => {
    await start();
    const old = { ...fixture({ id: "old" }), studies: [{ id: "s-old", startedAt: 1, caseId: "case-1", caseName: "C", factors: [], kpis: [], points: [] }] };
    api.upgradeProject.mockImplementation(async (raw) => {
      const { studies, ...project } = raw as typeof old;
      return { project, studies, upgradedFrom: 1, readOnly: null };
    });
    await store().importProject(JSON.stringify(old));
    expect("studies" in store().project!).toBe(false);
    expect(store().studies.map((s) => s.id)).toEqual(["s-old"]);
    expect(api.storeStudy).toHaveBeenCalledWith("old", old.studies[0]);
  });
});

describe("drive cycles (CON-16)", () => {
  const withTask = (...extra: ElementInstance[]) =>
    fixture({
      systems: [
        {
          id: "sys-root",
          name: "F",
          parentId: null,
          elements: [el("t1", "signal.driving_task", "Task"), ...extra],
          connections: [],
        },
      ],
      cases: [
        { id: "c1", name: "City", duration: 600, timeStep: 1 },
        { id: "c2", name: "Own profile", duration: 300, timeStep: 1, parameterOverrides: { t1: { profile: "0:0; 300:0" } } },
        { id: "c3", name: "Launch", duration: 20, timeStep: 1, kind: "performance" },
        { id: "c4", name: "75 m", duration: 25, timeStep: 0.01, kind: "acceleration", endDistance: 75 },
        { id: "c5", name: "Autocross", duration: 600, timeStep: 1, kind: "lap" },
      ],
    });
  async function open(project = withTask()) {
    await store().init();
    api.fetchProject.mockResolvedValueOnce(project);
    await store().openProject("fixture");
  }
  const durations = () => store().project!.cases.map((c) => c.duration);

  it("a cycle on the part sets the length of the cycle cases that drive it, in one undo step", async () => {
    await open();
    expect(store().cycles.map((c) => c.id)).toEqual(["wltc-3b"]);
    store().setDrivingCycle("t1", "wltc-3b");
    expect(findElement("t1")!.parameterOverrides.cycle).toBe("wltc-3b");
    // the case with its own profile and the performance, acceleration and
    // lap cases keep theirs
    expect(durations()).toEqual([1800, 300, 20, 25, 600]);
    expect(messages().at(-1)).toBe("info: 'City' now runs 1,800 s, the length of WLTC class 3b.");
    store().undo();
    expect(findElement("t1")!.parameterOverrides.cycle).toBeUndefined();
    expect(durations()).toEqual([600, 300, 20, 25, 600]);
  });

  it("a case's own cycle changes only that case", async () => {
    await open();
    store().setDrivingCycle("t1", "wltc-3b", "c2");
    expect(store().project!.cases[1].parameterOverrides!.t1).toEqual({ profile: "0:0; 300:0", cycle: "wltc-3b" });
    expect(findElement("t1")!.parameterOverrides.cycle).toBeUndefined();
    expect(durations()).toEqual([600, 1800, 20, 25, 600]);
  });

  it("back to the typed profile keeps the case lengths", async () => {
    await open();
    store().setDrivingCycle("t1", "wltc-3b");
    store().setDrivingCycle("t1", "");
    expect(findElement("t1")!.parameterOverrides.cycle).toBe("");
    expect(durations()).toEqual([1800, 300, 20, 25, 600]);
  });

  it("with two Driving Tasks the case lengths stay, since a case may drive the other", async () => {
    await open(withTask(el("t2", "signal.driving_task", "Other task")));
    store().setDrivingCycle("t1", "wltc-3b");
    expect(findElement("t1")!.parameterOverrides.cycle).toBe("wltc-3b");
    expect(durations()).toEqual([600, 300, 20, 25, 600]);
  });
});

describe("project files (PLT-07, PLT-33, STD-02)", () => {
  /** Answer the open confirm dialog. */
  async function answer(title: RegExp, yes: boolean) {
    await vi.waitFor(() => expect(useUIStore.getState().dialog?.title).toMatch(title));
    useUIStore.getState().dialog!.resolve(yes);
    useUIStore.getState().closeDialog(); // as DialogHost does
  }

  it("a newer LightSim's file opens read-only and Save refuses", async () => {
    await store().init();
    api.fetchProject.mockResolvedValueOnce({ ...fixture(), revision: "r1", readOnly: "Saved by LightSim 0.9.0." });
    await store().openProject("fixture");
    expect(store().readOnly).toBe("Saved by LightSim 0.9.0.");
    expect("readOnly" in store().project!).toBe(false);
    store().renameElement("el-bat", "Pack");
    await store().saveRemote();
    expect(api.saveProject).not.toHaveBeenCalled();
    expect(messages()).toContain("error: Not saved: Saved by LightSim 0.9.0.");
  });

  it("a file outside the projects folder says where it is and is saved there", async () => {
    await store().init();
    api.fetchProject.mockResolvedValueOnce({ ...fixture(), revision: "r1", filePath: "/repo/car.lightsim", upgradedFrom: 1 });
    await store().openProject("fixture");
    expect(store().filePath).toBe("/repo/car.lightsim");
    // in a user's words; the format's number only at the end, for support
    expect(messages().some((m) => m.includes("was saved by an older version of LightSim and has been upgraded") && m.endsWith("(File format 1.)"))).toBe(true);
    expect(messages().some((m) => m.includes("older file format (1)"))).toBe(false);
    api.saveProject.mockResolvedValueOnce({ saved: "fixture", revision: "r2" });
    store().renameElement("el-bat", "Pack");
    await store().saveRemote();
    expect(api.saveProject.mock.lastCall![0]).not.toHaveProperty("filePath");
    expect(messages()).toContain("info: Project 'Fixture' saved to /repo/car.lightsim.");
  });

  it("keeps an old file's studies for the session when they cannot be stored with its runs", async () => {
    await store().init();
    const study = { id: "sweep-1", startedAt: 1, caseId: "c", factors: [], kpis: [], points: [] } as unknown as Study;
    api.fetchProject.mockResolvedValueOnce({ ...fixture(), revision: "r1", upgradedFrom: 1, unstoredStudies: [study] });
    await store().openProject("fixture");
    expect(store().studies.map((s) => s.id)).toEqual(["sweep-1"]);
    expect(store().project).not.toHaveProperty("unstoredStudies");
    expect(messages().some((m) => m.startsWith("warning: 1 parameter study of 'Fixture' could not be stored"))).toBe(true);
  });

  it("Save As saves under the id the shell gives and points at the new file", async () => {
    await start();
    const saveFileAs = vi.fn().mockResolvedValue({ id: "fixture-a1b2c3", path: "/repo/copy.lightsim", name: "copy" });
    window.lightsimDesktop = { openFile: vi.fn(), saveFileAs, openDroppedFile: vi.fn(), showFile: vi.fn() };
    try {
      api.saveProject.mockResolvedValueOnce({ saved: "fixture-a1b2c3", revision: "r9" });
      expect(await store().saveAs()).toBe(true);
      expect(saveFileAs).toHaveBeenCalledWith("fixture", "Fixture");
      expect(api.saveProject).toHaveBeenCalledWith(expect.objectContaining({ id: "fixture-a1b2c3" }));
      expect(store()).toMatchObject({ filePath: "/repo/copy.lightsim", revision: "r9", dirty: false });
      expect(store().project!.id).toBe("fixture-a1b2c3");
      saveFileAs.mockResolvedValueOnce(null); // cancelled
      expect(await store().saveAs()).toBe(false);
      // a file from a newer LightSim is read-only: no Save As either
      saveFileAs.mockClear();
      useProjectStore.setState({ readOnly: "This project was saved by LightSim 9.0.0." });
      expect(await store().saveAs()).toBe(false);
      expect(saveFileAs).not.toHaveBeenCalled();
      expect(messages()).toContain("error: Not saved: This project was saved by LightSim 9.0.0.");
    } finally {
      delete window.lightsimDesktop;
    }
  });

  it("a change on disk offers a reload, once per version", async () => {
    await store().init();
    api.fetchProject.mockResolvedValueOnce({ ...fixture(), revision: "r1" });
    await store().openProject("fixture");
    api.fetchRevision.mockResolvedValue("r1");
    await store().checkDisk();
    expect(useUIStore.getState().dialog).toBeNull();
    api.fetchRevision.mockResolvedValue("r2"); // a git pull
    api.fetchProject.mockResolvedValueOnce({ ...fixture({ name: "Pulled" }), revision: "r2" });
    const check = store().checkDisk();
    await answer(/changed on disk/, true);
    await check;
    expect(store().project!.name).toBe("Pulled");
    expect(store().revision).toBe("r2");
    api.fetchRevision.mockResolvedValue("r3");
    const again = store().checkDisk();
    await answer(/changed on disk/, false);
    await again;
    await store().checkDisk(); // not asked twice about r3
    expect(useUIStore.getState().dialog).toBeNull();
  });

  it("attached code from outside is run only once the user trusts it, and asked about once", async () => {
    await store().init();
    // an attached FMU (Script blocks have their own review, PLT-35)
    const attachments = [{ path: "resources/motor.fmu", sha256: "a".repeat(64), bytes: 2048 }];
    api.fetchProject.mockResolvedValueOnce({ ...fixture({ attachments }), revision: "r1" });
    await store().openProject("fixture");
    engineFinishesRuns();
    const run = store().run();
    await answer(/Run this project's code/, false);
    await run;
    expect(api.runSimulationLive).not.toHaveBeenCalled();
    const again = store().run();
    await answer(/Run this project's code/, true);
    await again;
    expect(api.runSimulationLive).toHaveBeenCalledTimes(1);
    expect(api.trustFingerprint).toHaveBeenCalledWith(expect.stringMatching(/^[0-9a-f]{64}$/));
    // the user's own edits to a trusted project run without asking
    store().renameElement("el-bat", "Pack");
    await store().run();
    expect(api.runSimulationLive).toHaveBeenCalledTimes(2);
    expect(useUIStore.getState().dialog).toBeNull();
  });

  it("an attached file replaced on disk asks again, even in a trusted project", async () => {
    await store().init();
    const attachments = [{ path: "resources/motor.fmu", sha256: "a".repeat(64), bytes: 2048 }];
    const onDisk = (sha256: string) => [{ path: "resources/motor.fmu", name: "motor.fmu", sha256, bytes: 2048, kind: "fmu" }];
    api.listAttachments.mockResolvedValue(onDisk("a".repeat(64)));
    api.fetchProject.mockResolvedValueOnce({ ...fixture({ attachments }), revision: "r1" });
    await store().openProject("fixture");
    engineFinishesRuns();
    const first = store().run();
    await answer(/Run this project's code/, true);
    await first;
    expect(api.runSimulationLive).toHaveBeenCalledTimes(1);
    const trusted = api.trustFingerprint.mock.calls[0][0];
    // a git pull replaces motor.fmu; the project file still records the old one
    api.listAttachments.mockResolvedValue(onDisk("b".repeat(64)));
    const second = store().run();
    await vi.waitFor(() => expect(useUIStore.getState().dialog?.message).toMatch(/motor\.fmu \(changed since it was attached\)/));
    await answer(/Run this project's code/, false);
    await second;
    expect(api.runSimulationLive).toHaveBeenCalledTimes(1);
    const third = store().run();
    await answer(/Run this project's code/, true);
    await third;
    expect(api.runSimulationLive).toHaveBeenCalledTimes(2);
    expect(api.trustFingerprint.mock.calls.at(-1)![0]).not.toBe(trusted);
  });

  it("asks, rather than runs, when no fingerprint can be made", async () => {
    await store().init();
    const attachments = [{ path: "resources/motor.fmu", sha256: "a".repeat(64), bytes: 2048 }];
    api.fetchProject.mockResolvedValueOnce({ ...fixture({ attachments }), revision: "r1" });
    await store().openProject("fixture");
    engineFinishesRuns();
    const digest = vi.spyOn(crypto.subtle, "digest").mockRejectedValue(new Error("no Web Crypto"));
    try {
      const run = store().run();
      await answer(/Run this project's code/, false);
      await run;
      expect(api.runSimulationLive).not.toHaveBeenCalled();
      expect(api.trustFingerprint).not.toHaveBeenCalled();
    } finally {
      digest.mockRestore();
    }
  });

  it("a project without code, or an example, runs without asking", async () => {
    await start();
    engineFinishesRuns();
    await store().run();
    expect(api.isTrusted).not.toHaveBeenCalled();
    expect(api.runSimulationLive).toHaveBeenCalledTimes(1);
  });

  it("an attached file is listed in the project; removing it deletes the file", async () => {
    await start();
    api.uploadAttachment.mockResolvedValue({ path: "resources/motor.fmu", name: "motor.fmu", sha256: "a".repeat(64), bytes: 2048, kind: "fmu" });
    api.deleteAttachment.mockResolvedValue({ deleted: "motor.fmu" });
    const path = await store().attachFile(new File(["x"], "motor.fmu"));
    expect(path).toBe("resources/motor.fmu");
    expect(store().project!.attachments).toEqual([{ path: "resources/motor.fmu", sha256: "a".repeat(64), bytes: 2048 }]);
    expect(store().dirty).toBe(true);
    await store().detachFile("resources/motor.fmu");
    expect(store().project!.attachments).toEqual([]);
    expect(api.deleteAttachment).toHaveBeenCalledWith("fixture", "motor.fmu");
  });
});

describe("the end of a run or sweep (UX-21, STU-16, STU-17)", () => {
  const tab = () => useUIStore.getState().ribbonTab;
  const sweep = (values: number[]) =>
    store().runSweep({ caseId: "case-1", elementId: "el-shaft", paramKey: "efficiency_pct", values });
  /** The engine ends every run with `status` (and the message a stop gives). */
  function engineEnds(status: SimResult["status"]) {
    api.validateProject.mockResolvedValue([]);
    api.runSimulationLive.mockImplementation((_project, caseId) => ({
      setParam: vi.fn(),
      cancel: vi.fn(),
      done: Promise.resolve({
        caseId,
        status,
        messages: status === "cancelled" ? [{ level: "info" as const, text: "Simulation cancelled by user at t = 7 s." }] : [],
        channels: [],
        summary: [{ label: "Energy", value: 1, unit: "kWh" }],
      }),
    }));
  }

  it("a run leaves the page as it is and says how it ended; its button opens Results", async () => {
    const { followNotice } = await import("./projectStore");
    await start();
    engineFinishesRuns();
    useUIStore.getState().setRibbonTab("home");
    await store().run();
    expect(tab()).toBe("home");
    expect(store().finishNotice).toMatchObject({ level: "info", text: "'Case 1' finished: success.", show: "results" });
    followNotice("show");
    expect(tab()).toBe("results");
    expect(store().finishNotice).toBeNull();
  });

  it("opens Results by itself when the user asked for that, and keeps a run started there on it", async () => {
    await start();
    engineFinishesRuns();
    useUIStore.getState().setRibbonTab("simulations");
    useUIStore.getState().setResultsAfterRun(true);
    expect(localStorage.getItem("lightsim-results-after-run")).toBe("1");
    await store().run();
    expect(tab()).toBe("results");
    expect(store().finishNotice?.text).toBe("'Case 1' finished: success."); // said, with the setting to turn off
    useUIStore.getState().setResultsAfterRun(false);
    await store().run(); // started on Results: stays there, the run in view
    expect(tab()).toBe("results");
    expect(store().finishNotice).toBeNull();
  });

  it("a stopped, a warning and a failed run say so; a failure does not leave the Results page", async () => {
    await start();
    useUIStore.getState().setRibbonTab("simulations");
    engineEnds("cancelled");
    await store().run();
    expect(store().finishNotice).toMatchObject({ level: "warning", text: "'Case 1' stopped at t = 7 s.", show: "results" });
    // the log says the same, in words, with what is in Results
    expect(messages().at(-1)).toMatch(/^info: 'Case 1' stopped at t = 7 s: \d+ channels? in Results\.$/);
    engineEnds("warning");
    await store().run();
    expect(store().finishNotice).toMatchObject({ level: "warning", text: "'Case 1' finished with warnings." });
    expect(messages().at(-1)).toMatch(/^warning: 'Case 1' finished with warnings: \d+ channels? in Results\.$/);
    engineEnds("failed");
    useUIStore.getState().setRibbonTab("results");
    await store().run();
    expect(store().finishNotice).toMatchObject({ level: "error", text: "'Case 1' failed: see Messages.", show: "messages" });
    expect(tab()).toBe("results");
    // its button goes to Messages, on the model's page
    const { followNotice } = await import("./projectStore");
    followNotice("show");
    expect(tab()).toBe("home");
  });

  it("a run, finished or failed, opens no panel: the bottom tray stays as the user left it (choice B)", async () => {
    await start();
    useUIStore.getState().setRibbonTab("home");
    const forward = vi.spyOn(useUIStore.getState(), "focusPanel");
    useUIStore.setState({ focusPanel: forward as never });
    engineFinishesRuns();
    await store().run();
    engineEnds("failed");
    await store().run();
    expect(store().finishNotice).toMatchObject({ level: "error", show: "messages" });
    expect(forward).not.toHaveBeenCalled();
    // the failure's notice still leads to Messages, when the user asks
    const { followNotice } = await import("./projectStore");
    followNotice("show");
    expect(forward).toHaveBeenCalledWith("messages");
  });

  it("the next run, going to Results and another project put a notice away", async () => {
    await start();
    engineFinishesRuns();
    useUIStore.getState().setRibbonTab("home");
    await store().run();
    const first = store().finishNotice!;
    const { finish } = (() => {
      let done!: () => void;
      api.runSimulationLive.mockImplementation((_project, caseId) => ({
        setParam: vi.fn(),
        cancel: vi.fn(),
        done: new Promise<SimResult>((resolve) => {
          done = () => resolve({ caseId, status: "success", messages: [], channels: [], summary: [] });
        }),
      }));
      return { finish: () => done() };
    })();
    const running = store().run();
    expect(store().finishNotice).toBeNull(); // as the next run starts
    await vi.waitFor(() => expect(api.runSimulationLive).toHaveBeenCalledTimes(2));
    finish();
    await running;
    expect(store().finishNotice!.seq).toBeGreaterThan(first.seq); // a new notice, said again
    useUIStore.getState().setRibbonTab("results");
    expect(store().finishNotice).toBeNull();

    useUIStore.getState().setRibbonTab("home");
    engineFinishesRuns();
    await store().run();
    expect(store().finishNotice).not.toBeNull();
    api.fetchProject.mockResolvedValueOnce(fixture({ id: "other", name: "Other" }));
    await store().openProject("other");
    expect(store().finishNotice).toBeNull();
  });

  it("a success notice closes itself after 8 s; a failure stays, until another project, also of the same id", async () => {
    vi.useFakeTimers();
    const { SUCCESS_NOTICE_MS } = await import("./projectStore");
    await start();
    useUIStore.getState().setRibbonTab("home");
    engineFinishesRuns();
    await store().run();
    expect(store().finishNotice?.level).toBe("info");
    vi.advanceTimersByTime(SUCCESS_NOTICE_MS - 100);
    expect(store().finishNotice).not.toBeNull();
    vi.advanceTimersByTime(200);
    expect(store().finishNotice).toBeNull();

    engineEnds("failed");
    await store().run();
    vi.advanceTimersByTime(10 * SUCCESS_NOTICE_MS);
    expect(store().finishNotice?.level).toBe("error");
    // the same project imported again (its file's id): the notice was the run's before
    await store().importProject(JSON.stringify(store().project));
    expect(store().finishNotice).toBeNull();
    vi.useRealTimers();
  });

  it("a sweep shows its progress, stays on the page and offers its results and its study's charts", async () => {
    const { followNotice } = await import("./projectStore");
    await start();
    engineFinishesRuns();
    useUIStore.getState().setRibbonTab("home");
    const seen: [number, number][] = [];
    const unsub = useProjectStore.subscribe((s) => {
      const p = s.sweepProgress;
      if (p && seen.at(-1)?.[0] !== p.done) seen.push([p.done, p.total]);
    });
    await sweep([80, 90, 95]);
    unsub();
    expect(seen).toEqual([
      [0, 3],
      [1, 3],
      [2, 3],
      [3, 3],
    ]);
    expect(store().sweepProgress).toBeNull();
    expect(tab()).toBe("home");
    const studyId = store().studies[0].id;
    expect(store().finishNotice).toMatchObject({
      level: "info",
      text: "Sweep finished: 3 of 3 points complete.",
      show: "results",
      studyId,
    });
    // the family is overlaid, ready on the Results page
    expect(store().overlayRunIds).toHaveLength(2);
    // the newest study is the one the Study view shows
    expect(useUIStore.getState().resultsViews.fixture.study).toBe(studyId);

    followNotice("study");
    expect(tab()).toBe("results");
    const caseId = store().runs.find((r) => r.id === store().activeRunId)!.caseId;
    expect(useUIStore.getState().resultsViews.fixture.cases?.[caseId]?.view).toBe("study");
    // a new run of the case is shown as a chart
    await store().run();
    expect(useUIStore.getState().resultsViews.fixture.cases?.[caseId]?.view).toBe("chart");
  });

  it("a stopped sweep says how many points are complete", async () => {
    await start();
    api.validateProject.mockResolvedValue([]);
    api.runSimulationLive.mockImplementation((_project, caseId) => {
      let stop!: () => void;
      const done = new Promise<SimResult>((resolve) => {
        stop = () =>
          resolve({
            caseId,
            status: "cancelled",
            messages: [{ level: "info", text: "Simulation cancelled by user at t = 3 s." }],
            channels: [],
            summary: [],
          });
      });
      return { setParam: vi.fn(), cancel: vi.fn(() => stop()), done };
    });
    const running = sweep([80, 90, 95]);
    await vi.waitFor(() => expect(api.runSimulationLive).toHaveBeenCalled());
    store().stopRun();
    await running;
    expect(store().finishNotice).toMatchObject({ level: "warning", text: "Sweep stopped: 0 of 3 points complete." });
  });

  it("a sweep that cannot start says so and leads to Messages", async () => {
    await start();
    engineFinishesRuns();
    api.runStudyLive.mockImplementationOnce(() => ({
      cancel: vi.fn(),
      done: Promise.reject(new Error("Study connection failed — is the backend running?")),
    }));
    await sweep([80, 90]);
    expect(store().finishNotice).toMatchObject({ level: "error", text: "Sweep failed: see Messages.", show: "messages" });
    expect(store().sweepProgress).toBeNull();
    expect(store().running).toBe(false);
  });
});

describe("an AI agent's edits in the open window (step 6)", () => {
  const agentEntry = {
    id: "h1",
    t: 1,
    by: "agent" as const,
    tool: "model_edit",
    client: "claude-code",
    session: "s1",
    reason: "heavier pack",
    changes: ['"Pack": Mass 300 kg'],
    to: "r2",
  };
  const conflict409 = () => Object.assign(new Error("409 changed"), { status: 409 });

  async function openSaved(): Promise<void> {
    await store().init();
    api.fetchProject.mockResolvedValueOnce({ ...fixture(), revision: "r1" });
    await store().openProject("fixture");
  }

  /** The window's copy with the agent's change laid over it, as the engine returns it. */
  function merged(label: string): Project {
    const p = structuredClone(store().project!);
    p.systems[0].elements.find((e) => e.id === "el-bat")!.label = label;
    p.name = "Renamed by the agent";
    return p;
  }

  it("an agent's save shows at once, over the window's unsaved change, with no dialog", async () => {
    await openSaved();
    store().renameElement("el-bat", "Mine");
    const before = store().project!;
    api.fetchRevision.mockResolvedValue("r2");
    api.rebaseProject.mockResolvedValueOnce({ project: merged("Mine"), revision: "r2", entries: [agentEntry], conflicts: [] });
    await store().checkDisk();
    expect(api.rebaseProject).toHaveBeenCalledWith(before, "r1");
    expect(useUIStore.getState().dialog).toBeNull();
    expect(store()).toMatchObject({ revision: "r2", dirty: true });
    expect(store().project!.name).toBe("Renamed by the agent");
    expect(store().project!.systems[0].elements.find((e) => e.id === "el-bat")!.label).toBe("Mine");
    expect(store().past[store().past.length - 1]).toBe(before); // one undo step in the window
    expect(store().agentChange).toMatchObject({ projectId: "fixture", entry: { id: "h1" }, sessionCount: 1 });
    expect(messages()).toContain("info: AI change by claude-code: heavier pack");
  });

  it("a save refused because an agent saved first lays that save over the copy and saves again", async () => {
    await openSaved();
    store().renameElement("el-bat", "Mine");
    api.saveProject.mockRejectedValueOnce(conflict409()).mockResolvedValueOnce({ saved: "fixture", revision: "r3" });
    api.rebaseProject.mockResolvedValueOnce({ project: merged("Mine"), revision: "r2", entries: [agentEntry], conflicts: [] });
    await store().saveRemote();
    expect(useUIStore.getState().dialog).toBeNull();
    expect(api.saveProject).toHaveBeenCalledTimes(2);
    const [second, base] = api.saveProject.mock.calls[1];
    expect(base).toBe("r2");
    expect(second.name).toBe("Renamed by the agent"); // the agent's change is kept
    expect(second.systems[0].elements.find((e) => e.id === "el-bat")!.label).toBe("Mine"); // and so is mine
    expect(store()).toMatchObject({ revision: "r3", dirty: false });
  });

  it("a value both changed is shown as the file has it and not saved over unasked", async () => {
    await openSaved();
    store().renameElement("el-bat", "Mine");
    api.saveProject.mockRejectedValueOnce(conflict409());
    api.rebaseProject.mockResolvedValueOnce({
      project: merged("Agent's"),
      revision: "r2",
      entries: [agentEntry],
      conflicts: ["systems/sys-root/elements/el-bat/label"],
    });
    await store().saveRemote();
    expect(api.saveProject).toHaveBeenCalledTimes(1);
    expect(store()).toMatchObject({ revision: "r2", dirty: true });
    expect(messages().some((m) => m.startsWith("warning: 1 value you had changed was changed"))).toBe(true);
    store().undo(); // brings the window's own value back
    expect(store().project!.systems[0].elements.find((e) => e.id === "el-bat")!.label).toBe("Mine");
  });

  it("a project an agent changed while it was not open offers the same undo when opened", async () => {
    await store().init();
    api.fetchHistory.mockResolvedValueOnce([
      { ...agentEntry, id: "h3", to: "r1" },
      { ...agentEntry, id: "h2", to: "r0" },
      { ...agentEntry, id: "h0", session: "older", to: "r-1" },
    ]);
    api.fetchProject.mockResolvedValueOnce({ ...fixture(), revision: "r1" });
    await store().openProject("fixture");
    await vi.waitFor(() => expect(store().agentChange).not.toBeNull());
    expect(store().agentChange).toMatchObject({ entry: { id: "h3" }, sessionCount: 2 });
    // one the window saved over, or undone, is not offered
    api.fetchHistory.mockResolvedValueOnce([{ ...agentEntry, id: "h4", to: "r1", undone: true }]);
    api.fetchProject.mockResolvedValueOnce({ ...fixture(), revision: "r1" });
    useProjectStore.setState({ agentChange: null });
    await store().openProject("fixture");
    await settled();
    expect(store().agentChange).toBeNull();
  });

  it("a project an agent made (an edit of an example) offers no undo the engine would refuse", async () => {
    await store().init();
    api.fetchHistory.mockResolvedValueOnce([{ ...agentEntry, id: "h9", to: "r1", from: null, undoable: false, undone: false }]);
    api.fetchProject.mockResolvedValueOnce({ ...fixture(), revision: "r1" });
    await store().openProject("fixture");
    await settled();
    expect(store().agentChange).toBeNull();
    // a later change of the same session is offered, counting only what can be undone
    api.fetchHistory.mockResolvedValueOnce([
      { ...agentEntry, id: "h10", to: "r1", undoable: true },
      { ...agentEntry, id: "h9", to: "r0", from: null, undoable: false },
    ]);
    api.fetchProject.mockResolvedValueOnce({ ...fixture(), revision: "r1" });
    await store().openProject("fixture");
    await vi.waitFor(() => expect(store().agentChange).not.toBeNull());
    expect(store().agentChange).toMatchObject({ entry: { id: "h10" }, sessionCount: 1 });
  });

  it("one click undoes the agent's change, or its whole session, in the file", async () => {
    await openSaved();
    api.fetchRevision.mockResolvedValue("r2");
    api.rebaseProject.mockResolvedValueOnce({ project: merged("Pack"), revision: "r2", entries: [agentEntry], conflicts: [] });
    await store().checkDisk();
    api.undoChange.mockResolvedValue({ revision: "r3", undid: ["h1"], conflicts: [] });
    api.fetchRevision.mockResolvedValue("r3");
    api.rebaseProject.mockResolvedValueOnce({
      project: fixture(),
      revision: "r3",
      entries: [{ ...agentEntry, id: "h2", by: "app", tool: "undo", reason: "Undo: heavier pack", to: "r3" }],
      conflicts: [],
    });
    await store().undoAgentChange("session");
    expect(api.undoChange).toHaveBeenCalledWith("fixture", { session: "s1" });
    expect(store().agentChange).toBeNull();
    expect(store()).toMatchObject({ revision: "r3", dirty: false });
    expect(store().project!.name).toBe("Fixture");
    expect(messages()).toContain("info: Undone in the file: 1 change by claude-code.");
  });
});

describe("the first save of a project never named", () => {
  /** Answer "Name this project" with `name` (null: Cancel), as DialogHost does. */
  async function answer(name: string | null) {
    await vi.waitFor(() => expect(useUIStore.getState().dialog?.title).toBe("Name this project"));
    const dialog = useUIStore.getState().dialog!;
    expect(dialog).toMatchObject({ kind: "prompt", defaultValue: "New Project", confirmLabel: "Save" });
    useUIStore.getState().closeDialog();
    dialog.resolve(name);
  }
  const saved = () => api.saveProject.mock.calls.at(-1)![0];

  beforeEach(() => {
    useUIStore.getState().closeDialog();
    api.saveProject.mockReset().mockResolvedValue({ revision: "r1" } as Awaited<ReturnType<typeof api.saveProject>>);
    store().newProject();
  });

  it("asks the name, saves under it and does not ask again", async () => {
    const saving = store().saveRemote();
    await answer("  My car ");
    await saving;
    expect(saved()).toMatchObject({ name: "My car", systems: [{ name: "My car" }] });
    expect(store()).toMatchObject({ dirty: false, revision: "r1" });
    await store().saveRemote();
    expect(useUIStore.getState().dialog).toBeNull();
    expect(api.saveProject).toHaveBeenCalledTimes(2);
  });

  it("writes nothing when the question is cancelled", async () => {
    const saving = store().saveRemote();
    await answer(null);
    await saving;
    expect(api.saveProject).not.toHaveBeenCalled();
    expect(store()).toMatchObject({ revision: null, project: { name: "New Project" } });
  });

  it("does not ask about a project the user has named", async () => {
    store().renameSystem(store().project!.systems[0].id, "Named already");
    await store().saveRemote();
    expect(useUIStore.getState().dialog).toBeNull();
    expect(saved().name).toBe("Named already");
  });
});

