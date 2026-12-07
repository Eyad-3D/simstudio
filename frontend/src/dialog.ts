// Promise-based helpers for the app's styled confirm/prompt modal — a drop-in
// replacement for window.confirm / window.prompt that matches the app chrome
// (and works in embedded/preview contexts where native dialogs are blocked).
// The modal itself is rendered by <DialogHost/> (mounted in App), in the
// window the user is in: a part's window, or the main window.

import { useParamWindows } from "./paramWindows";
import { useUIStore, type DialogRequest } from "./store/uiStore";

/** The window the user is in: a part's window that has the focus, else the
 *  main window (undefined). A question asked from a part's window (an FMU
 *  chosen there) is drawn there, not behind it in the main window. */
function userWindow(): Window | undefined {
  return useParamWindows.getState().windows.find((w) => !w.win.closed && w.win.document.hasFocus())?.win;
}

/** Open the modal, in `win` when given (the window the asking part is
 *  drawn in), else in the window the user is in. */
function open(req: DialogRequest): void {
  useUIStore.getState().openDialog({ ...req, win: req.win ?? userWindow() });
}

export function confirmDialog(opts: {
  title: string;
  message?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
  /** the window to ask in (default: the one the user is in) */
  win?: Window;
}): Promise<boolean> {
  return new Promise((resolve) => {
    open({
      kind: "confirm",
      ...opts,
      resolve: (v) => resolve(v === true),
    });
  });
}

/** A message with only an OK button (a file that could not be opened). */
export function noticeDialog(opts: { title: string; message: string; win?: Window }): Promise<void> {
  return new Promise((resolve) => {
    open({ kind: "notice", ...opts, resolve: () => resolve() });
  });
}

export function promptDialog(opts: {
  title: string;
  message?: string;
  defaultValue?: string;
  placeholder?: string;
  confirmLabel?: string;
}): Promise<string | null> {
  return new Promise((resolve) => {
    open({
      kind: "prompt",
      ...opts,
      resolve: (v) => resolve(typeof v === "string" ? v : null),
    });
  });
}

/** Save / Don't save / Cancel. Esc or a click outside counts as Cancel. */
export function unsavedChangesDialog(opts: {
  title: string;
  message?: string;
}): Promise<"save" | "discard" | "cancel"> {
  return new Promise((resolve) => {
    open({
      kind: "confirm",
      ...opts,
      confirmLabel: "Save",
      altLabel: "Don't save",
      cancelLabel: "Cancel",
      resolve: (v) => resolve(v === true ? "save" : v === "alt" ? "discard" : "cancel"),
    });
  });
}

/**
 * Show a project's scripts before they run (PLT-35): their code, and two
 * choices. Resolves true for the confirm button ("Run scripts"); Esc, a click
 * outside and the other button all mean "do not run them".
 */
export function scriptTrustDialog(opts: {
  title: string;
  message: string;
  scripts: { label: string; code: string }[];
  confirmLabel: string;
  cancelLabel: string;
  note?: string;
}): Promise<boolean> {
  return new Promise((resolve) => {
    open({
      kind: "confirm",
      title: opts.title,
      message: opts.message,
      code: opts.scripts,
      note: opts.note,
      confirmLabel: opts.confirmLabel,
      cancelLabel: opts.cancelLabel,
      resolve: (v) => resolve(v === true),
    });
  });
}
