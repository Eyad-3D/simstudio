import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useParamWindows } from "../paramWindows";
import { useUIStore, type DialogRequest } from "../store/uiStore";

/** The window the user is in: a part's window that has the focus, else the
 *  main window (undefined). A question asked from a part's window (an FMU
 *  chosen there) is drawn there, not behind it in the main window. */
export function userWindow(): Window | undefined {
  return useParamWindows.getState().windows.find((w) => !w.win.closed && w.win.document.hasFocus())?.win;
}

/** Renders the styled confirm/prompt modal requested via dialog.ts helpers.
 *  Mounted once (in App), it draws the modal in the window it was asked in
 *  (a part's window, through a portal) or in the main window. Resolves the
 *  caller's promise on confirm/cancel. */
export function DialogHost() {
  const dialog = useUIStore((s) => s.dialog);
  const closeDialog = useUIStore((s) => s.closeDialog);
  const [text, setText] = useState("");
  const inputRef = useRef<HTMLInputElement | null>(null);

  // seed the prompt input each time a dialog opens, while rendering, so the
  // new dialog never shows the last one's text
  const [seededFor, setSeededFor] = useState<DialogRequest | null>(null);
  // the window it is asked in: the asker's, else the one the user is in
  // as it is asked (found once, so it stays there)
  const [askedIn, setAskedIn] = useState<Window | undefined>(undefined);
  if (dialog !== seededFor) {
    setSeededFor(dialog);
    setText(dialog?.defaultValue ?? "");
    setAskedIn(dialog ? (dialog.win ?? userWindow()) : undefined);
  }

  // focus + select it
  useEffect(() => {
    if (!dialog) return;
    const t = setTimeout(() => {
      inputRef.current?.focus();
      inputRef.current?.select();
    }, 0);
    return () => clearTimeout(t);
  }, [dialog]);

  // the window it is drawn in: the one it was asked in, while that is open
  const win = askedIn && !askedIn.closed ? askedIn : window;

  useEffect(() => {
    if (!dialog) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      dialog.resolve(null);
      closeDialog();
    };
    win.addEventListener("keydown", onKey);
    if (win !== window) win.focus();
    return () => win.removeEventListener("keydown", onKey);
  }, [dialog, closeDialog, win]);

  if (!dialog) return null;

  const settle = (value: boolean | string | null) => {
    dialog.resolve(value);
    closeDialog();
  };
  const onConfirm = () => settle(dialog.kind === "prompt" ? text : true);
  const onCancel = () => settle(dialog.kind === "prompt" ? null : false);

  const modal = (
    <div
      className="fixed inset-0 z-[110] flex items-center justify-center bg-black/35"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onCancel();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="ss-dialog-title"
        className={`${dialog.code ? "w-[640px]" : "w-[380px]"} max-w-[92vw] overflow-hidden rounded-md border border-[color:var(--ss-border)] bg-[color:var(--ss-panel)] shadow-2xl`}
      >
        <div
          id="ss-dialog-title"
          className="border-b border-[color:var(--ss-border)] bg-[color:var(--ss-panel-alt)] px-4 py-2.5 text-title font-semibold"
        >
          {dialog.title}
        </div>
        <div className="px-4 py-3">
          {dialog.message && (
            <p className="text-body leading-snug text-[color:var(--ss-text-dim)]">
              {dialog.message}
            </p>
          )}
          {dialog.note && (
            <p className="mt-2 text-body font-semibold leading-snug">{dialog.note}</p>
          )}
          {dialog.code && (
            <div className="mt-2 max-h-[50vh] space-y-2 overflow-auto" data-testid="dialog-code">
              {dialog.code.map((c, i) => (
                <figure key={i} className="m-0">
                  <figcaption className="mb-1 text-body font-semibold">{c.label}</figcaption>
                  <pre
                    tabIndex={0}
                    aria-label={`Code of ${c.label}`}
                    className="m-0 overflow-auto rounded border border-[color:var(--ss-border)] bg-[color:var(--ss-panel-alt)] p-2 font-mono text-meta leading-snug"
                  >
                    {c.code}
                  </pre>
                </figure>
              ))}
            </div>
          )}
          {dialog.kind === "prompt" && (
            <input
              ref={inputRef}
              className="ss-input mt-2 w-full"
              value={text}
              placeholder={dialog.placeholder}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  onConfirm();
                }
              }}
            />
          )}
        </div>
        <div className="flex justify-end gap-2 border-t border-[color:var(--ss-border)] px-4 py-2.5">
          {dialog.altLabel && (
            <button
              className="ss-toolbtn mr-auto border border-[color:var(--ss-border)] px-3"
              onClick={() => settle("alt")}
            >
              {dialog.altLabel}
            </button>
          )}
          {dialog.kind !== "notice" && (
            <button
              className="ss-toolbtn border border-[color:var(--ss-border)] px-3"
              onClick={onCancel}
            >
              {dialog.cancelLabel ?? "Cancel"}
            </button>
          )}
          <button
            className={`rounded px-3 py-1 text-body font-semibold text-white ${
              dialog.danger ? "bg-red-600 hover:bg-red-700" : "bg-[color:var(--ss-accent-fill)] hover:brightness-110"
            } disabled:opacity-40`}
            disabled={dialog.kind === "prompt" && text.trim() === ""}
            onClick={onConfirm}
          >
            {dialog.confirmLabel ?? "OK"}
          </button>
        </div>
      </div>
    </div>
  );
  return win === window ? modal : createPortal(modal, win.document.body);
}
