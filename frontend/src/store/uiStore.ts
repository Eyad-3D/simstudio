import { create } from "zustand";
import type { DockviewApi } from "dockview-react";
import type { XAxisMode, YAxisCfg } from "../components/panels/chartUtils";
import { FONT_SCALE_KEY, OPEN_LAST_KEY, RESULTS_AFTER_RUN_KEY, RESULTS_VIEW_KEY, TABLE_SHADE_KEY, THEME_KEY } from "../storageKeys";

export type RibbonTab =
  | "start"
  | "project"
  | "home"
  | "simulations"
  | "results"
  | "optimization"
  | "parameters";

// Canvas connection layers. Electrical/mechanical are real React Flow edges;
// "signal" toggles a dashed data-bus overlay (drawn from dataBusConnections).
export type EdgeKindFilter = "electrical" | "mechanical" | "signal";

export type Theme = "light" | "dark";

/** What the Results page shows for one case; an unset field takes the page's
 *  default. Kept per project and case across runs and reloads (RES-19). */
export interface PlotView {
  /** ticked channel keys, in the order ticked (their colours follow it) */
  channels?: string[];
  view?: "chart" | "table" | "xy" | "sweep" | "study" | "energy" | "duty";
  /** the X-Y view's X channel */
  xKey?: string;
  /** the summary value the Sweep view plots */
  sweepMetric?: string;
  /** the chart's x axis and each unit's y axis (RES-18) */
  xAxis?: XAxisMode;
  yAxes?: Record<string, YAxisCfg>;
  /** the chart's zoom, in s or m; unset: the whole run */
  zoom?: { kind: "t" | "distance"; min: number; max: number };
  /** the run the numbers are compared with: unset, the previous run of the
   *  case; null, none (RES-10) */
  baselineRunId?: string | null;
}

/** A project's Results choices: a PlotView per case, and whether the
 *  baseline run (the previous run of the case, unless another is picked) is
 *  drawn faint under the lines (unset: yes). */
export interface ResultsView {
  comparePrevious?: boolean;
  cases?: Record<string, PlotView>;
  /** the saved study the Study view shows (unset: the one of the run shown,
   *  else the newest), and the figures it charts (STU-16) */
  study?: string;
  studyFigures?: string[];
}

// ponytail: the 50 projects changed last keep their choices (about 120 B a
// case); plenty for one person, and it keeps the recovery draft's storage free
const RESULTS_VIEWS_KEPT = 50;

/** A request to show the app's styled confirm/prompt modal (replaces the
 *  native window.confirm/prompt). `resolve` settles the caller's promise. */
export interface DialogRequest {
  /** notice: a message with only OK */
  kind: "confirm" | "prompt" | "notice";
  title: string;
  message?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  /** confirm only: a third button, left of Cancel; resolves with "alt" */
  altLabel?: string;
  danger?: boolean;
  defaultValue?: string; // prompt only
  placeholder?: string; // prompt only
  /** confirm only: code to show, one block each (the script trust prompt) */
  code?: { label: string; code: string }[];
  /** a line under the message, e.g. that the organisation manages this */
  note?: string;
  /** the window to draw it in (a part's window), when not the main window */
  win?: Window;
  resolve: (value: boolean | string | null) => void;
}

/** UI scale steps for the font-size setting. Applied as CSS `zoom` on the
 *  chrome/panels (never the canvas — see index.css / DockLayout). */
export const FONT_SCALE_MIN = 0.85;
export const FONT_SCALE_MAX = 1.4;
export const FONT_SCALE_STEP = 0.1;

function loadTheme(): Theme {
  try {
    const saved = window.localStorage.getItem(THEME_KEY);
    if (saved === "dark" || saved === "light") return saved;
  } catch {
    /* storage unavailable */
  }
  return "light";
}

/** Show the theme, and save it, also at start: the help pages read it there
 *  (scripts/help-assets/theme.js) and follow it. */
function applyTheme(theme: Theme) {
  document.documentElement.classList.toggle("dark", theme === "dark");
  try {
    window.localStorage.setItem(THEME_KEY, theme);
  } catch {
    /* storage unavailable */
  }
}

function clampScale(n: number): number {
  const v = Math.round(n * 100) / 100;
  return Math.min(FONT_SCALE_MAX, Math.max(FONT_SCALE_MIN, v));
}

function loadFontScale(): number {
  try {
    const saved = Number(window.localStorage.getItem(FONT_SCALE_KEY));
    if (Number.isFinite(saved) && saved > 0) return clampScale(saved);
  } catch {
    /* storage unavailable */
  }
  return 1;
}

function applyFontScale(scale: number) {
  document.documentElement.style.setProperty("--ss-ui-scale", String(scale));
}

function loadResultsViews(): Record<string, ResultsView> {
  try {
    const saved: unknown = JSON.parse(window.localStorage.getItem(RESULTS_VIEW_KEY) ?? "{}");
    if (saved && typeof saved === "object" && !Array.isArray(saved)) return saved as Record<string, ResultsView>;
  } catch {
    /* storage unavailable or unreadable: the page's defaults */
  }
  return {};
}

/** `views` with one project's entry changed by `fn` and moved last (the
 *  newest), the oldest beyond RESULTS_VIEWS_KEPT dropped, and saved. */
function changeResultsView(
  views: Record<string, ResultsView>,
  projectId: string,
  fn: (view: ResultsView) => ResultsView,
): Record<string, ResultsView> {
  const { [projectId]: view = {}, ...others } = views;
  const next = Object.fromEntries([...Object.entries(others).slice(-(RESULTS_VIEWS_KEPT - 1)), [projectId, fn(view)]]);
  try {
    window.localStorage.setItem(RESULTS_VIEW_KEY, JSON.stringify(next));
  } catch {
    /* storage unavailable: the choices last for this session */
  }
  return next;
}

function loadOpenLast(): boolean {
  try {
    return window.localStorage.getItem(OPEN_LAST_KEY) === "1";
  } catch {
    return false;
  }
}

function loadResultsAfterRun(): boolean {
  try {
    return window.localStorage.getItem(RESULTS_AFTER_RUN_KEY) === "1";
  } catch {
    return false;
  }
}

/** Whether table cells are shaded by value: for a single curve (its plot
 *  already shows it: off at first) and for tables of two or more axes (on). */
export type TableShade = { curve: boolean; map: boolean };

function loadTableShade(): TableShade {
  try {
    const saved = JSON.parse(window.localStorage.getItem(TABLE_SHADE_KEY) ?? "{}") as Partial<TableShade>;
    return { curve: saved.curve === true, map: saved.map !== false };
  } catch {
    return { curve: false, map: true };
  }
}

interface UIState {
  ribbonTab: RibbonTab;
  setRibbonTab: (tab: RibbonTab) => void;
  /** Skip the Start page: open on Home with the last project (UX-16). */
  openLastAtStart: boolean;
  setOpenLastAtStart: (on: boolean) => void;
  /** Open the Results page when a run or sweep ends; off, the page stays
   *  where the user is and a notice offers the results (UX-21). Ticked on
   *  the Results page's ribbon; stored as before (RESULTS_AFTER_RUN_KEY). */
  resultsAfterRun: boolean;
  setResultsAfterRun: (on: boolean) => void;
  /** Table cells shaded by value, per kind of table, kept per user. */
  tableShade: TableShade;
  setTableShade: (kind: keyof TableShade, on: boolean) => void;

  dockApi: DockviewApi | null;
  /** `reopen` puts a closed panel back in its place (DockLayout knows where) */
  setDockApi: (api: DockviewApi, reopen?: (id: string) => boolean) => void;
  dockReopen: ((id: string) => boolean) | null;
  /** Bring a dockview panel to the front of its group (opening the bottom
   *  tray or leaving a maximised diagram when needed), first putting it back
   *  in its place if the user closed it. */
  focusPanel: (id: string) => void;

  /** Layer Configurations: per-kind edge visibility on the canvas. */
  visibleKinds: Record<EdgeKindFilter, boolean>;
  toggleKind: (kind: EdgeKindFilter) => void;

  /** Library part armed for click-to-place: the next click on the empty
   *  diagram adds it there (Components panel: click a part, then the canvas). */
  placingComponentId: string | null;
  setPlacingComponent: (defId: string | null) => void;
  /** Registered by the topology canvas: add a library part in the middle of the
   *  visible diagram and select it; returns the new element's label. */
  insertComponent: ((defId: string) => string | null) | null;
  setInsertComponent: (fn: ((defId: string) => string | null) | null) => void;
  /** Registered by the topology canvas: select these parts and pan and zoom
   *  the diagram to them, opening the sub-system they are in. */
  revealElements: ((ids: string[]) => void) | null;
  setRevealElements: (fn: ((ids: string[]) => void) | null) => void;
  /** Data Bus Connections: list only the selected part's signals. */
  busSelectedOnly: boolean;
  setBusSelectedOnly: (on: boolean) => void;
  /** An input ("elementId:portId") Data Bus Connections is to show, its
   *  source box focused (a Problems row about an input with no source); a
   *  new object each time. The panel clears it once shown. */
  busInput: { key: string } | null;
  showBusInput: (elementId: string, portId: string) => void;
  busInputShown: () => void;

  /** Live-value overlay chips on canvas nodes (fed from the live run stream). */
  showLiveValues: boolean;
  toggleLiveValues: () => void;

  /** Open a part's parameters (double-click, its menu, a narrow panel's
   *  table button, at that table): in a window of their own
   *  (components/ParamWindows.tsx registers `paramWindowOpener`), else, when
   *  the browser blocks the pop-up, in the modal dialog in this window,
   *  whose part and table are `paramDialogId` and `paramDialogKey`. */
  openParamDialog: (elementId: string, paramKey?: string) => void;
  paramWindowOpener: ((elementId: string, paramKey?: string) => boolean) | null;
  setParamWindowOpener: (fn: ((elementId: string, paramKey?: string) => boolean) | null) => void;
  paramDialogId: string | null;
  paramDialogKey: string | null;
  closeParamDialog: () => void;

  /** The Connect an AI assistant window (AI-29) is open. */
  aiConnectOpen: boolean;
  setAiConnectOpen: (open: boolean) => void;

  /** Styled confirm/prompt modal (see dialog.ts helpers). */
  dialog: DialogRequest | null;
  openDialog: (req: DialogRequest) => void;
  closeDialog: () => void;

  theme: Theme;
  toggleTheme: () => void;

  /** UI/font scale (CSS zoom on chrome + panels). 1 = default. */
  fontScale: number;
  setFontScale: (scale: number) => void;
  nudgeFontScale: (delta: number) => void;

  /** Results' measurement cursors A and B per run, as times (s) on the
   *  run's samples; a run without an entry has them off. Kept for the
   *  session, not saved (RES-06). */
  cursors: Record<string, [number, number]>;
  setCursors: (runId: string, ab: [number, number] | null) => void;

  /** The Results page's choices by project id, saved in localStorage (RES-19). */
  resultsViews: Record<string, ResultsView>;
  setPlotView: (projectId: string, caseId: string, patch: Partial<PlotView>) => void;
  setComparePrevious: (projectId: string, on: boolean) => void;
  /** The study the Study view shows and the figures it charts (STU-16). */
  setStudyView: (projectId: string, patch: Pick<ResultsView, "study" | "studyFigures">) => void;
}

const initialTheme = loadTheme();
applyTheme(initialTheme);
const initialFontScale = loadFontScale();
applyFontScale(initialFontScale);
const initialOpenLast = loadOpenLast();
const initialResultsAfterRun = loadResultsAfterRun();

export const useUIStore = create<UIState>((set, get) => ({
  // every launch starts on the Start page unless the user chose to skip it
  ribbonTab: initialOpenLast ? "home" : "start",
  setRibbonTab: (tab) => set({ ribbonTab: tab }),
  openLastAtStart: initialOpenLast,
  setOpenLastAtStart: (on) => {
    try {
      window.localStorage.setItem(OPEN_LAST_KEY, on ? "1" : "0");
    } catch {
      /* storage unavailable: this session only */
    }
    set({ openLastAtStart: on });
  },
  resultsAfterRun: initialResultsAfterRun,
  setResultsAfterRun: (on) => {
    try {
      window.localStorage.setItem(RESULTS_AFTER_RUN_KEY, on ? "1" : "0");
    } catch {
      /* storage unavailable: this session only */
    }
    set({ resultsAfterRun: on });
  },
  tableShade: loadTableShade(),
  setTableShade: (kind, on) => {
    const next = { ...get().tableShade, [kind]: on };
    try {
      window.localStorage.setItem(TABLE_SHADE_KEY, JSON.stringify(next));
    } catch {
      /* storage unavailable: this session only */
    }
    set({ tableShade: next });
  },

  dockApi: null,
  dockReopen: null,
  setDockApi: (api, reopen) => set({ dockApi: api, dockReopen: reopen ?? null }),
  focusPanel: (id) => {
    // the Start page hides the workspace: a panel asked for (an error, a
    // blocked run, an empty state's button) brings the workspace back
    if (get().ribbonTab === "start") set({ ribbonTab: "home" });
    const dock = get().dockApi;
    if (!dock) return;
    // a panel the user closed (its tab's X) comes back where it lives: every
    // button that shows it would otherwise do nothing, even after a restart
    // (the layout is saved without it)
    if (!dock.getPanel(id)) get().dockReopen?.(id);
    const panel = dock.getPanel(id);
    if (!panel) return;
    const group = panel.group.api;
    // a maximised diagram would hide the other grid panels
    if (group.location.type === "grid" && dock.hasMaximizedGroup() && !group.isMaximized()) {
      dock.exitMaximizedGroup();
    }
    panel.api.setActive();
    // panels in the bottom tray: open the tray if it is collapsed to its tabs
    if (group.location.type === "edge" && group.isCollapsed()) group.expand();
  },

  visibleKinds: { electrical: true, mechanical: true, signal: false },
  toggleKind: (kind) =>
    set((s) => ({
      visibleKinds: { ...s.visibleKinds, [kind]: !s.visibleKinds[kind] },
    })),

  placingComponentId: null,
  setPlacingComponent: (defId) => set({ placingComponentId: defId }),
  insertComponent: null,
  setInsertComponent: (fn) => set({ insertComponent: fn }),
  revealElements: null,
  setRevealElements: (fn) => set({ revealElements: fn }),
  busSelectedOnly: false,
  setBusSelectedOnly: (on) => set({ busSelectedOnly: on }),
  busInput: null,
  showBusInput: (elementId, portId) => {
    get().focusPanel("data-bus");
    set({ busInput: { key: `${elementId}:${portId}` } });
  },
  busInputShown: () => set({ busInput: null }),

  showLiveValues: true,
  toggleLiveValues: () => set((s) => ({ showLiveValues: !s.showLiveValues })),

  paramDialogId: null,
  paramDialogKey: null,
  openParamDialog: (elementId, paramKey) => {
    if (get().paramWindowOpener?.(elementId, paramKey)) return;
    set({ paramDialogId: elementId, paramDialogKey: paramKey ?? null });
  },
  paramWindowOpener: null,
  setParamWindowOpener: (fn) => set({ paramWindowOpener: fn }),
  closeParamDialog: () => set({ paramDialogId: null, paramDialogKey: null }),

  aiConnectOpen: false,
  setAiConnectOpen: (open) => set({ aiConnectOpen: open }),

  dialog: null,
  openDialog: (req) => set({ dialog: req }),
  closeDialog: () => set({ dialog: null }),

  theme: initialTheme,
  toggleTheme: () => {
    const next: Theme = get().theme === "dark" ? "light" : "dark";
    applyTheme(next);
    set({ theme: next });
  },

  fontScale: initialFontScale,
  setFontScale: (scale) => {
    const next = clampScale(scale);
    applyFontScale(next);
    try {
      window.localStorage.setItem(FONT_SCALE_KEY, String(next));
    } catch {
      /* storage unavailable */
    }
    set({ fontScale: next });
  },
  nudgeFontScale: (delta) => get().setFontScale(get().fontScale + delta),

  cursors: {},
  setCursors: (runId, ab) =>
    set((s) => {
      const cursors = { ...s.cursors };
      if (ab) cursors[runId] = ab;
      else delete cursors[runId];
      return { cursors };
    }),

  resultsViews: loadResultsViews(),
  setPlotView: (projectId, caseId, patch) =>
    set((s) => ({
      resultsViews: changeResultsView(s.resultsViews, projectId, (v) => ({
        ...v,
        cases: { ...v.cases, [caseId]: { ...v.cases?.[caseId], ...patch } },
      })),
    })),
  setComparePrevious: (projectId, on) =>
    set((s) => ({
      resultsViews: changeResultsView(s.resultsViews, projectId, (v) => ({ ...v, comparePrevious: on })),
    })),
  setStudyView: (projectId, patch) =>
    set((s) => ({
      resultsViews: changeResultsView(s.resultsViews, projectId, (v) => ({ ...v, ...patch })),
    })),
}));
