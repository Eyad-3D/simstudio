import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { CircleHelp } from "lucide-react";
import { componentHelpPage, openHelpWindow } from "../help";
import { componentIcon } from "../icons";
import { OwnerWindow } from "../ownerWindow";
import {
  closeAllParamWindows,
  closeParamWindow,
  openParamWindow,
  setWindowTitle,
  showParam,
  useParamWindows,
  type ParamWindow,
} from "../paramWindows";
import { useProjectStore } from "../store/projectStore";
import { useUIStore } from "../store/uiStore";
import { ElementForm } from "./panels/PropertiesPanel";

/** Said in Messages once a session, the first time a pop-up is blocked. */
let blockedSaid = false;

/** The parts' parameter windows (paramWindows.ts): the form of each open
 *  window, drawn into it from here. A double-click on a part (and every
 *  other way to its parameters) asks the UI store, which asks this; a
 *  browser that blocks the pop-up gets the old dialog in the main window
 *  (ParameterDialog.tsx). */
export function ParamWindows() {
  const windows = useParamWindows((s) => s.windows);

  useEffect(() => {
    useUIStore.getState().setParamWindowOpener((id, paramKey) => {
      if (openParamWindow(id, paramKey)) return true;
      if (!blockedSaid) {
        blockedSaid = true;
        useProjectStore
          .getState()
          .log(
            "warning",
            "The browser blocked the parameter window, so parameters open in a dialog inside the main window instead. Allow pop-ups for this page to get a window per part.",
          );
      }
      return false;
    });
    // another project opened, or the project closed: its windows close (a
    // Save As gives the same project a new id, and keeps them)
    const unsub = useProjectStore.subscribe((s, prev) => {
      if (s.project === prev.project) return;
      if (!s.project || (s.project.id !== prev.project?.id && s.project.systems !== prev.project?.systems)) {
        closeAllParamWindows();
      }
    });
    return () => {
      unsub();
      useUIStore.getState().setParamWindowOpener(null);
    };
  }, []);

  return windows
    .filter((w) => w.ready)
    .map((w) =>
      createPortal(
        <OwnerWindow.Provider value={w.win}>
          <ParamWindowContent entry={w} />
        </OwnerWindow.Provider>,
        w.root,
        w.id,
      ),
    );
}

/** The Help button of a part's window (and of its dialog): the part's help
 *  page, in the Help window. `from` is the window it is drawn in. */
export function PartHelpButton({ defId, from }: { defId: string; from: Window }) {
  return (
    <button
      className="ss-toolbtn ml-auto shrink-0"
      title="Open this part's help page in the Help window (F1)"
      onClick={() => openHelpWindow(componentHelpPage(defId), from)}
    >
      <CircleHelp size={14} aria-hidden />
      Help
    </button>
  );
}

function ParamWindowContent({ entry }: { entry: ParamWindow }) {
  const element = useProjectStore((s) =>
    s.project?.systems.flatMap((x) => x.elements).find((e) => e.id === entry.id),
  );
  const def = useProjectStore((s) => (element ? s.libraryById[element.componentDefId] : undefined));

  // the part went away (Delete, an undo, an AI agent's edit): so does its window
  const gone = !element || !def;
  useEffect(() => {
    if (gone) closeParamWindow(entry.id);
  }, [gone, entry.id]);

  // the window is named after the part, and follows a rename
  const label = element?.label;
  useEffect(() => {
    if (label !== undefined) setWindowTitle(entry.win, label);
  }, [label, entry.win]);

  // the focus starts on the first field (the Name, after the search and Changed only)
  const body = useRef<HTMLDivElement>(null);
  useEffect(() => {
    body.current
      ?.querySelector<HTMLElement>("input:not([type=search]):not([type=checkbox]), select, textarea")
      ?.focus();
  }, []);

  // opened at a parameter (a table's button, a Problems row): show it
  useEffect(() => {
    if (entry.paramKey) showParam(body.current, entry.paramKey);
  }, [entry.paramKey, entry.seq]);

  if (gone) return null;
  const Icon = componentIcon(def.icon, def.id);
  return (
    <div className="flex h-full flex-col bg-[color:var(--ss-panel)]" data-help-part={componentHelpPage(def.id)}>
      <header className="ss-zoom flex items-center gap-2 border-b border-[color:var(--ss-border)] bg-[color:var(--ss-panel-alt)] px-3 py-2">
        {/* eslint-disable-next-line react-hooks/static-components -- componentIcon picks from a fixed module-level registry, so Icon is the same component every render */}
        <Icon size={16} className="text-[color:var(--ss-accent)]" aria-hidden />
        <h1 className="min-w-0 truncate text-title font-semibold">{element.label}</h1>
        {/* the part's type, unless its name says it already ("E-Motor", not "E-Motor — E-Motor") */}
        {element.label.trim() !== def.name && (
          <span className="min-w-0 truncate text-meta text-[color:var(--ss-text-dim)]">— {def.name}</span>
        )}
        <PartHelpButton defId={def.id} from={entry.win} />
      </header>
      <main ref={body} className="ss-param-scroll min-h-0 flex-1 overflow-y-auto">
        <div className="ss-zoom">
          <ElementForm element={element} def={def} />
        </div>
      </main>
    </div>
  );
}
