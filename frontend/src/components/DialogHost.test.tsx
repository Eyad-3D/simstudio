import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, expect, test } from "vitest";
import { confirmDialog, noticeDialog } from "../dialog";
import { askToAllow } from "../fmu";
import { useParamWindows, type ParamWindow } from "../paramWindows";
import { useUIStore } from "../store/uiStore";
import { DialogHost } from "./DialogHost";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root | null = null;
afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = "";
  useUIStore.setState({ dialog: null });
  useParamWindows.setState({ windows: [] });
});

/** A second window, as a part's window is (an iframe's, in jsdom). */
function otherWindow(): Window {
  const frame = document.body.appendChild(document.createElement("iframe"));
  frame.contentWindow!.focus = () => {}; // (jsdom has no window focus)
  return frame.contentWindow!;
}

test("a question asked from a part's window is drawn there, not behind it in the main window (app pass 2, defect 10)", async () => {
  root = createRoot(document.body.appendChild(document.createElement("div")));
  act(() => root!.render(<DialogHost />));
  const win = otherWindow();
  let answer: boolean | null = null;
  act(() => void askToAllow("BouncingBall.fmu", win).then((v) => (answer = v)));
  expect(win.document.querySelector('[role="dialog"]')?.textContent).toContain("Allow BouncingBall.fmu to run?");
  expect(document.querySelector('[role="dialog"]')).toBeNull();
  // Esc in that window answers it
  await act(async () => void win.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })));
  expect(answer).toBe(false);
  expect(win.document.querySelector('[role="dialog"]')).toBeNull();
});

test("a question with no window given goes to the part's window that has the focus, else the main window", () => {
  const focused = { closed: false, document: { hasFocus: () => true } } as unknown as Window;
  const other = { closed: false, document: { hasFocus: () => false } } as unknown as Window;
  void confirmDialog({ title: "Main?" });
  expect(useUIStore.getState().dialog?.win).toBeUndefined();
  useParamWindows.setState({
    windows: [{ win: other } as ParamWindow, { win: focused } as ParamWindow],
  });
  void confirmDialog({ title: "Here?" });
  expect(useUIStore.getState().dialog?.win).toBe(focused);
});
test("a notice (a file that could not be opened) has only OK", async () => {
  root = createRoot(document.body.appendChild(document.createElement("div")));
  act(() => root!.render(<DialogHost />));
  let done = false;
  act(() => void noticeDialog({ title: "The project was not opened", message: "'car.json' is damaged" }).then(() => (done = true)));
  const box = document.querySelector('[role="dialog"]')!;
  expect([...box.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["OK"]);
  await act(async () => box.querySelector("button")!.click());
  expect(done).toBe(true);
});
