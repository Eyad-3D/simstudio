// First steps for new users (UX-26): a short, skippable tour of the screen
// and a slim step bar that ticks itself off as the user builds, sets values,
// picks a test, runs and reads the results. The tour uses driver.js (MIT;
// shepherd.js and intro.js are AGPL and refused by the licence gate). The
// lesson behind it is the tutorial "Your first electric car" (LRN-07).
//
// Progress is kept per user in localStorage (TOUR_KEY). Automated browsers
// (navigator.webdriver: the e2e and screenshot tests) get neither the tour
// nor the bar unless the stored state asks for them ({ auto: true }).
import { driver } from "driver.js";
import "driver.js/dist/driver.css";
import { create } from "zustand";
import { problemCounts, useProjectStore } from "./store/projectStore";
import { useUIStore } from "./store/uiStore";
import { TOUR_KEY } from "./storageKeys";
import type { Project } from "./types";

export const STEPS = [
  { id: "build", label: "Build", hint: "Problems lists no errors", panel: "data-checks" },
  { id: "values", label: "Set values", hint: "Change a value in Properties", panel: "properties" },
  { id: "tests", label: "Choose tests", hint: "A case drives a cycle, a test or a lap", panel: "cases" },
  { id: "run", label: "Run", hint: "Press Run: the run ends as success", panel: null },
  { id: "results", label: "Read results", hint: "Open the Results tab", panel: null },
] as const;
export type StepId = (typeof STEPS)[number]["id"];

/** The panels and pages that explain themselves once, the first time. */
export const HINTS: Record<string, string> = {
  "data-bus":
    "Data Bus Connections: each row is a signal input. Click its box and pick the output that feeds it, such as the Driver's Target Speed from a Driving Task.",
  cases:
    "Cases: each case is one simulation job (a cycle, a test or a lap). Values set here apply to that case only; a sweep runs it over a range of one value.",
  results:
    "Results: the headline numbers sum up the run; rest the pointer on a row of All summary values to see what it means. Tick channels on the left to plot them.",
};

export interface TourState {
  /** the tour was finished or skipped */
  toured?: boolean;
  /** the step bar was hidden */
  hidden?: boolean;
  /** steps ticked, by project id, kept once done in that project: the bar
   *  shows the open project's (a new empty project starts with none; an
   *  older state's ticks for every project at once are not read) */
  doneIn?: Record<string, Partial<Record<StepId, true>>>;
  /** hints already shown */
  hints?: Record<string, true>;
  /** show the tour and bar even in an automated browser (tests) */
  auto?: boolean;
}

function load(): TourState {
  try {
    const saved: unknown = JSON.parse(window.localStorage.getItem(TOUR_KEY) ?? "{}");
    if (saved && typeof saved === "object" && !Array.isArray(saved)) return saved as TourState;
  } catch {
    /* storage unavailable or unreadable */
  }
  return {};
}

/** `hint` is the hint on show and `hintKey` the panel or page it explains;
 *  `shown`: the step bar was asked for (Help → Show First steps, the tour),
 *  so it stays even once every step is done. Neither is kept. */
export const useTourStore = create<TourState & { hint: string | null; hintKey: string | null; shown: boolean }>(() => ({
  ...load(),
  hint: null,
  hintKey: null,
  shown: false,
}));

function save(change: Partial<TourState>) {
  useTourStore.setState(change);
  const { hint: _hint, hintKey: _hintKey, shown: _shown, ...state } = useTourStore.getState();
  try {
    window.localStorage.setItem(TOUR_KEY, JSON.stringify(state));
  } catch {
    /* storage unavailable: progress lasts for this session */
  }
}

/** Whether this browser gets the first-steps help by itself. */
export const automated = () => typeof navigator !== "undefined" && navigator.webdriver === true && !useTourStore.getState().auto;

export function hideStepBar() {
  useTourStore.setState({ shown: false });
  save({ hidden: true });
}

/** Help → Show First steps: the bar again, even with every step done. */
export function showStepBar() {
  useTourStore.setState({ shown: true });
  save({ hidden: false });
}

/** Help → Show hints again: each page's hint once more, the next time it opens. */
export function showHintsAgain() {
  save({ hints: {} });
}

// ponytail: the 50 projects ticked last keep their steps; plenty for one person
const PROJECTS_KEPT = 50;

/** Tick step `id` in the open project. */
export function tick(id: StepId) {
  const project = useProjectStore.getState().project?.id;
  if (!project) return;
  const { doneIn = {} } = useTourStore.getState();
  if (doneIn[project]?.[id]) return;
  const { [project]: done, ...others } = doneIn;
  const kept = Object.entries(others).slice(-(PROJECTS_KEPT - 1));
  save({ doneIn: { ...Object.fromEntries(kept), [project]: { ...done, [id]: true } } });
}

const NONE: Partial<Record<StepId, true>> = {};

/** The open project's ticked steps. */
export function useStepsDone(): Partial<Record<StepId, true>> {
  const project = useProjectStore((s) => s.project?.id);
  return useTourStore((s) => (project && s.doneIn?.[project]) || NONE);
}

// a panel the layout opens by itself is not one the user opened
let acted = false;
for (const type of ["pointerdown", "keydown"]) {
  window.addEventListener(type, () => (acted = true), { capture: true, once: true });
}

// where the hint on show is about: a press or a key in there is using it
let hintArea: (() => Element | null) | null = null;

/** Show a panel's or page's hint the first time the user opens it; it is not
 *  shown again (Help → Show hints again resets that). `area` is where it is
 *  used: a press or key in there puts the hint away. */
export function hintFor(key: string, area?: () => Element | null) {
  const { hints = {} } = useTourStore.getState();
  if (!acted || automated() || hints[key] || !HINTS[key]) return;
  save({ hints: { ...hints, [key]: true } });
  hintArea = area ?? null;
  useTourStore.setState({ hint: HINTS[key], hintKey: key });
}

export const dismissHint = () => {
  hintArea = null;
  useTourStore.setState({ hint: null, hintKey: null });
};

/** Put the hint for `key` away if it is the one on show (its page was left). */
export const leaveHint = (key: string | undefined) => {
  if (key && useTourStore.getState().hintKey === key) dismissHint();
};

// using the page the hint is about puts the hint away: it has done its job
for (const type of ["pointerdown", "keydown"]) {
  window.addEventListener(
    type,
    (e) => {
      const area = hintArea?.();
      if (area && e.target instanceof Node && area.contains(e.target)) dismissHint();
    },
    { capture: true },
  );
}

/** Whether a value of a part that is in both models changed: adding,
 *  deleting or moving a part is not setting a value. */
export function valueChanged(prev: Project, next: Project): boolean {
  const before = new Map(prev.systems.flatMap((s) => s.elements.map((e) => [e.id, e.parameterOverrides] as const)));
  return next.systems.some((s) =>
    s.elements.some((e) => {
      const old = before.get(e.id);
      return old !== undefined && old !== e.parameterOverrides && JSON.stringify(old) !== JSON.stringify(e.parameterOverrides);
    }),
  );
}

/** Does case `caseId` drive something to judge: a cycle or profile, a test or a lap? */
function hasTest(project: Project | null, caseId: string | null): boolean {
  const c = project?.cases.find((x) => x.id === caseId);
  if (!project || !c) return false;
  if (c.kind && c.kind !== "cycle") return true;
  return project.systems.some((s) => s.elements.some((e) => e.componentDefId === "signal.driving_task"));
}

/** The diagram's parts and wires, not their values or places. */
const shapeOf = (p: Project) =>
  JSON.stringify([p.systems.map((s) => [s.elements.map((e) => e.id), s.connections.map((c) => c.id)]), p.dataBusConnections.map((d) => d.id)]);

/** Follow the stores and tick the steps as the user does them: only what
 *  the user did in the open project since it was opened. An example comes
 *  built, with a test chosen and runs stored; none of that is the user's
 *  (app pass 2: Build, Choose tests and Run were ticked on an example
 *  nobody had touched). */
export function watchSteps(): () => void {
  let since = { id: undefined as string | undefined, at: 0, built: false, chose: false };
  const opened = (id: string | undefined) => (since = { id, at: Date.now(), built: false, chose: false });
  opened(useProjectStore.getState().project?.id);
  const check = () => {
    const s = useProjectStore.getState();
    if (s.project?.id !== since.id) opened(s.project?.id);
    const elements = s.project?.systems.reduce((n, x) => n + x.elements.length, 0) ?? 0;
    if (since.built && elements > 0 && s.dataChecks !== null && problemCounts({ dataChecks: s.dataChecks, runs: [] }).errors === 0)
      tick("build");
    if (since.chose && hasTest(s.project, s.activeCaseId)) tick("tests");
    // a run the user started here, not one stored with the project or example
    const last = s.runs.find((r) => r.status !== "running");
    const ran = last?.status === "success" && last.startedAt >= since.at;
    if (ran) tick("run");
    if (ran && useUIStore.getState().ribbonTab === "results") tick("results");
  };
  const unProject = useProjectStore.subscribe((s, prev) => {
    // a Save As gives the same project a new id: its steps go with it
    if (s.project && prev.project && s.project.id !== prev.project.id && s.project.systems === prev.project.systems) {
      const { doneIn = {} } = useTourStore.getState();
      const before = doneIn[prev.project.id];
      if (before && !doneIn[s.project.id]) save({ doneIn: { ...doneIn, [s.project.id]: before } });
      if (since.id === prev.project.id) since.id = s.project.id;
    }
    // what the user changed in the same project (not a project opened)
    if (s.project && prev.project && s.project.id === prev.project.id) {
      if (s.project !== prev.project && valueChanged(prev.project, s.project)) tick("values");
      if (s.project.systems !== prev.project.systems && shapeOf(s.project) !== shapeOf(prev.project)) since.built = true;
      if (
        s.project.cases !== prev.project.cases ||
        s.activeCaseId !== prev.activeCaseId ||
        (!hasTest(prev.project, prev.activeCaseId) && hasTest(s.project, s.activeCaseId))
      )
        since.chose = true;
    }
    check();
  });
  const unUI = useUIStore.subscribe((s, prev) => {
    if (s.ribbonTab !== prev.ribbonTab && s.ribbonTab === "results") hintFor("results", () => document.querySelector("[data-results-page]"));
    // the Results page's hint goes with the page: it is about what is not on screen any more
    else if (s.ribbonTab !== prev.ribbonTab && useTourStore.getState().hintKey === "results") dismissHint();
    check();
  });
  check();
  return () => {
    unProject();
    unUI();
  };
}

/** Open the panel, page or command that does a step. */
export function doStep(id: StepId) {
  const ui = useUIStore.getState();
  const step = STEPS.find((s) => s.id === id)!;
  if (id === "run") {
    void useProjectStore.getState().run();
    return;
  }
  if (id === "results") {
    ui.setRibbonTab("results");
    return;
  }
  ui.setRibbonTab("home");
  if (step.panel) ui.focusPanel(step.panel);
}

/** The tour: five stops, each a popover on a part of the screen. */
export function startTour() {
  // the tour's last stop is the step bar: shown, even with every step done
  useTourStore.setState({ shown: true });
  save({ hidden: false, toured: true });
  const ui = useUIStore.getState();
  if (ui.ribbonTab !== "home") ui.setRibbonTab("home");
  const store = useProjectStore.getState();
  const motor = store.project?.systems[0]?.elements.find((e) => e.componentDefId === "motor.emotor");
  const node = (label: string) =>
    [...document.querySelectorAll(".react-flow__node")].find((n) => n.textContent?.includes(label)) as Element;
  // The tour never blocks the window. driver.js makes every element but the
  // highlighted one unclickable while it runs (body.driver-active) and turns a
  // click on its dimmed overlay into "close the tour", so a user's first click
  // on a button only closed the tour and every button seemed dead. Here the
  // overlay lets clicks through (index.css) and any press outside the popover
  // closes the tour and still reaches what was pressed.
  const outside = (e: PointerEvent) => {
    if (e.target instanceof Element && e.target.closest(".driver-popover")) return;
    tour.destroy();
  };
  const tour = driver({
    onDestroyed: () => {
      document.removeEventListener("pointerdown", outside, true);
      // (the bar was shown for the tour's last stop; done, it follows its steps again)
      useTourStore.setState({ shown: false });
    },
    // (driver.js marks the body at the start; keep it unmarked at every stop)
    onHighlighted: () => document.body.classList.remove("driver-active"),
    showProgress: true,
    progressText: "{{current}} of {{total}}",
    nextBtnText: "Next",
    prevBtnText: "Back",
    doneBtnText: "Done",
    popoverClass: "ss-tour",
    steps: [
      {
        element: "[aria-label='Model workspace panels']",
        popover: {
          title: "Your model",
          description:
            "The diagram in the middle shows the car's parts and the wires between them. The library on the left adds parts; Properties on the right shows the selected part's values.",
        },
      },
      ...(motor
        ? [{
            element: () => node(motor.label),
            onHighlightStarted: () => useProjectStore.getState().select(motor.id),
            popover: {
              title: "A part and its values",
              description: `This is the <b>${motor.label}</b>. Its values are on the right, in Properties. Rest the pointer on one to see what it means; F1 opens the part's help page.`,
            },
          }]
        : []),
      {
        element: "[data-tour='run']",
        popover: {
          title: "Run",
          description: "Pick a case in the list (a drive cycle, a test or a lap) and press Run, or Ctrl+Enter. A run takes seconds.",
          side: "bottom" as const,
        },
      },
      {
        element: "[data-tour='tab-results']",
        popover: {
          title: "Read the results",
          description: "The Results tab shows the run: consumption, distance and charge on top, a chart of any channel under them.",
          side: "bottom" as const,
        },
      },
      {
        element: "[data-tour='steps']",
        popover: {
          title: "Your first steps",
          description:
            "This bar ticks itself off as you build, set values, pick a test, run and read the results, and goes away once all five are done (Help → <i>Show First steps</i> brings it back). Change a value such as the Vehicle Mass and run again: Results compares the two runs. Help → <i>Your first electric car</i> is the 15-minute lesson.",
          side: "bottom" as const,
        },
      },
    ],
  });
  tour.drive();
  document.body.classList.remove("driver-active");
  document.addEventListener("pointerdown", outside, true);
}

/** Start the tour by itself once, the first time a model is open on Home. */
export function autoTour(): () => void {
  const maybe = () => {
    const t = useTourStore.getState();
    if (t.toured || t.hidden || automated()) return false;
    if (useUIStore.getState().ribbonTab !== "home" || !useProjectStore.getState().project) return false;
    // a frame later, once the dock has laid the diagram out
    requestAnimationFrame(() => startTour());
    return true;
  };
  if (maybe()) return () => {};
  const unsub = useUIStore.subscribe(() => maybe() && unsub());
  return unsub;
}

declare global {
  interface Window {
    /** For the desktop app's Help menu: show the tour. */
    lightsimTour?: () => void;
    /** Help → Show First Steps, Show Hints Again. */
    lightsimShowSteps?: () => void;
    lightsimShowHints?: () => void;
  }
}
window.lightsimTour = startTour;
window.lightsimShowSteps = showStepBar;
window.lightsimShowHints = showHintsAgain;
