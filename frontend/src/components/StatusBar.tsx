import { Bot, CircleAlert, CircleCheck, CloudOff, Loader2, Plus, TriangleAlert, X } from "lucide-react";
import { connectionLost } from "../api";
import { confirmReplaceProject, countOf, followNotice, problemCounts, useProjectStore } from "../store/projectStore";
import { useUIStore } from "../store/uiStore";
import { progressText } from "../sweep";
import { useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { useNow } from "./useNow";
import { fixedNumber } from "../format";
import { clickables, cssZoomOf, noticeStyle, placeNotice } from "./noticePlace";

const NOTICE_ICON = { info: CircleCheck, warning: TriangleAlert, error: CircleAlert } as const;
const NOTICE_COLOR = {
  info: "text-[color:var(--ss-ok)]",
  warning: "text-[color:var(--ss-warn)]",
  error: "text-[color:var(--ss-err)]",
} as const;

/** How the latest run, sweep or study ended (UX-21), over the right end of
 *  the status bar: the page stays where the user is, and the notice's button
 *  goes to what it made. A success closes itself after a few seconds; any
 *  other stays until closed, followed, the next run or another project.
 *  Going to the Results page puts a notice of results away. */
function FinishNotice() {
  const notice = useProjectStore((s) => s.finishNotice);
  const dismiss = useProjectStore((s) => s.dismissFinishNotice);
  const onResults = useUIStore((s) => s.ribbonTab === "results");
  // kept off every control under it (noticePlace.ts): placed once drawn, and
  // again each second, as panels open and close under it
  const ref = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState<{ left: number; top: number } | null>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const place = () => {
      // in the window's px; then in the notice's own, at the interface size
      const r = el.getBoundingClientRect();
      const size = { w: r.width, h: r.height };
      const view = { w: innerWidth, h: innerHeight };
      const home = { x: innerWidth - 12 - r.width, y: innerHeight - 32 - r.height };
      const p = noticeStyle(placeNotice(size, home, clickables(el), view), size, view, cssZoomOf(el));
      setAt((old) => (old && old.left === p.left && old.top === p.top ? old : p));
    };
    place();
    const timer = setInterval(place, 1000);
    addEventListener("resize", place);
    return () => {
      clearInterval(timer);
      removeEventListener("resize", place);
    };
  }, [notice, onResults]);
  if (!notice) return null;
  const Icon = NOTICE_ICON[notice.level];
  const label = notice.show === "results" ? "Show results" : notice.show === "cases" ? "Show in Cases" : "Show messages";
  return (
    <div
      ref={ref}
      role={notice.level === "error" ? "alert" : "status"}
      aria-label="Run finished"
      className="fixed bottom-[32px] right-3 z-50 w-max min-w-[180px] max-w-[min(330px,calc(100vw-24px))] rounded border border-[color:var(--ss-border)] bg-[color:var(--ss-panel)] px-2 py-1 text-meta shadow-md"
      style={at ? { left: at.left, top: at.top, right: "auto", bottom: "auto" } : undefined}
    >
      {/* small: the result line and its button (the owner's choice B); the
          setting to open Results by itself is on the Results page's ribbon */}
      <div className="flex items-start gap-1.5">
        <Icon size={13} className={`mt-px shrink-0 ${NOTICE_COLOR[notice.level]}`} aria-hidden />
        <span className="min-w-0 flex-1 break-words">{notice.text}</span>
        <button
          className="shrink-0 rounded p-0.5 text-[color:var(--ss-text-dim)] hover:bg-[color:var(--ss-hover)]"
          title="Close"
          aria-label="Close"
          onClick={dismiss}
        >
          <X size={12} />
        </button>
      </div>
      {(!(onResults && notice.show === "results") || notice.studyId) && (
        <div className="mt-1 flex flex-wrap items-center gap-1.5 pl-[19px]">
          {!(onResults && notice.show === "results") && (
            <button className="ss-toolbtn border border-[color:var(--ss-border)] px-1.5 text-meta" onClick={() => followNotice("show")}>
              {label}
            </button>
          )}
          {notice.studyId && (
            <button
              className="ss-toolbtn border border-[color:var(--ss-border)] px-1.5 text-meta"
              title="Each result against the swept value, from the saved study (Results → Study)"
              onClick={() => followNotice("study")}
            >
              Study charts
            </button>
          )}
        </div>
      )}
    </div>
  );
}

/** An AI agent's latest change to the open project (step 6), over the left
 *  end of the status bar: who, why, and one click to undo it or the agent's
 *  whole session in the file. It stays until closed or undone. */
function AgentChangeNotice() {
  const change = useProjectStore((s) => s.agentChange);
  const projectId = useProjectStore((s) => s.project?.id);
  const undo = useProjectStore((s) => s.undoAgentChange);
  const dismiss = useProjectStore((s) => s.dismissAgentChange);
  if (!change || change.projectId !== projectId) return null;
  const { entry, sessionCount } = change;
  const what = entry.reason || entry.changes.slice(0, 2).join("; ") || "changed the model";
  return (
    <div
      role="status"
      aria-label="AI change"
      className="fixed bottom-[32px] left-3 z-50 w-[330px] max-w-[calc(100vw-24px)] rounded border border-[color:var(--ss-border)] bg-[color:var(--ss-panel)] p-2 text-body shadow-lg"
    >
      <div className="flex items-start gap-1.5">
        <Bot size={15} className="mt-px shrink-0 text-[color:var(--ss-accent)]" aria-hidden />
        <span className="min-w-0 flex-1 break-words">
          <b>{entry.client || "An AI agent"}</b>: {what}
        </span>
        <button
          className="shrink-0 rounded p-0.5 text-[color:var(--ss-text-dim)] hover:bg-[color:var(--ss-hover)]"
          title="Close"
          aria-label="Close"
          onClick={dismiss}
        >
          <X size={13} />
        </button>
      </div>
      {entry.changes.length > 0 && entry.reason && (
        <div className="mt-0.5 pl-[21px] text-meta text-[color:var(--ss-text-dim)]">
          {entry.changes.slice(0, 3).join("; ")}
          {entry.changes.length > 3 ? ` (+${entry.changes.length - 3})` : ""}
        </div>
      )}
      <div className="mt-1.5 flex flex-wrap items-center gap-1.5 pl-[21px]">
        <button
          className="ss-toolbtn border border-[color:var(--ss-border)]"
          title="Undo this change in the project file"
          onClick={() => void undo("change")}
        >
          Undo
        </button>
        {entry.session && (
          <button
            className="ss-toolbtn border border-[color:var(--ss-border)]"
            title="Undo every change of this agent session in the project file"
            onClick={() => void undo("session")}
          >
            Undo session{sessionCount > 1 ? ` (${sessionCount} changes)` : ""}
          </button>
        )}
      </div>
    </div>
  );
}

export function StatusBar() {
  const project = useProjectStore((s) => s.project);
  const offline = useProjectStore((s) => s.offline);
  const lost = useSyncExternalStore(connectionLost.subscribe, connectionLost.get);
  const running = useProjectStore((s) => s.running);
  const livePct = useProjectStore((s) => s.livePct);
  const liveT = useProjectStore((s) => s.liveT);
  const sweep = useProjectStore((s) => s.sweepProgress);
  const dirty = useProjectStore((s) => s.dirty);
  const newProject = useProjectStore((s) => s.newProject);
  // the errors in the Problems list (the latest Data Checks, re-checked as the
  // model changes, and the latest run), not every error ever logged: Messages
  // keeps those
  const errors = useProjectStore((s) => problemCounts(s).errors);
  const warnings = useProjectStore((s) => problemCounts(s).warnings);
  const checksError = useProjectStore((s) => s.checksError);
  const elementCount =
    project?.systems.reduce((n, s) => n + s.elements.length, 0) ?? 0;
  // a sweep's time left counts down between its points (STU-17)
  const now = useNow(1000, Boolean(running && sweep));

  return (
    <div
      // nothing is said while the engine answers; tests and the packaged
      // app's smoke test read this to know it does
      data-engine={offline || lost ? "lost" : "connected"}
      className="ss-zoom flex h-[26px] shrink-0 items-center border-t border-[color:var(--ss-border)] bg-[color:var(--ss-chrome)] text-meta"
    >
      {/* the one open project (LightSim opens one at a time): its name, not a
          tab; New replaces it, after asking to save its changes */}
      <div className="flex h-full items-center gap-2 px-2">
        {project && (
          <span className="flex items-center gap-1 font-medium" title={dirty ? "Open project, with unsaved changes" : "Open project"}>
            {project.name}
            {dirty && (
              <span className="text-[color:var(--ss-accent)]" aria-label="unsaved changes">
                •
              </span>
            )}
          </span>
        )}
        <button
          className="flex items-center gap-0.5 rounded px-1 text-[color:var(--ss-text-dim)] hover:bg-[color:var(--ss-hover)] hover:text-[color:var(--ss-text)]"
          title="New project: replaces the open one (asks to save its changes first)"
          onClick={() =>
            void confirmReplaceProject("Creating a new project").then((ok) => {
              if (!ok) return;
              newProject();
              // from the Start page, show the new diagram
              const ui = useUIStore.getState();
              if (ui.ribbonTab === "start") ui.setRibbonTab("home");
            })
          }
        >
          <Plus size={12} aria-hidden /> New project
        </button>
      </div>
      <div className="ml-auto flex items-center gap-3 px-3 text-[color:var(--ss-text-dim)]">
        {running && (
          <span className="flex items-center gap-1 text-[color:var(--ss-accent)]">
            <Loader2 size={12} className="animate-spin" />
            {sweep ? (
              <span title="The points run side by side; the time left follows the pace of those that ended">
                sweep: {progressText(sweep, Math.max(now, sweep.lastAt ?? 0))}
              </span>
            ) : (
              <>
                solving… t = {fixedNumber(liveT, 0)} s ({fixedNumber(livePct, 0)} %)
              </>
            )}
            <span className="ml-1 inline-block h-[6px] w-[90px] overflow-hidden rounded bg-[color:var(--ss-active)]">
              <span
                className="block h-full bg-[color:var(--ss-accent)] transition-[width]"
                style={{ width: `${livePct}%` }}
              />
            </span>
          </span>
        )}
        {(errors > 0 || warnings > 0 || checksError) && (
          <button
            className="flex items-center gap-2 hover:underline"
            title={checksError ? `The Data Checks could not run: ${checksError}` : "Show the problems"}
            onClick={() => {
              const ui = useUIStore.getState();
              if (ui.ribbonTab === "results") ui.setRibbonTab("home");
              ui.focusPanel("data-checks");
            }}
          >
            {checksError && <span className="text-[color:var(--ss-warn)]">Data Checks could not run</span>}
            {errors > 0 && <span className="text-[color:var(--ss-err)]">{countOf(errors, "error")}</span>}
            {warnings > 0 && <span className="text-[color:var(--ss-warn)]">{countOf(warnings, "warning")}</span>}
          </button>
        )}
        <span>{countOf(elementCount, "part")}</span>
        {/* all well says nothing (app pass 2: "backend connected" on every
            screen); a lost engine is said in a sentence */}
        {(offline || lost) && (
          <span role="status" className="flex items-center gap-1 text-[color:var(--ss-warn)]">
            <CloudOff size={12} />
            {offline
              ? "LightSim's engine could not be started: runs, checks and saves are off. Restart LightSim."
              : "Lost the connection to LightSim's engine: runs, checks and saves wait for it. Restart LightSim if this stays."}
          </span>
        )}
      </div>
      <FinishNotice />
      <AgentChangeNotice />
    </div>
  );
}
