// Part names keep their 12 px on screen whatever the zoom (.ss-node-label), so
// on a zoomed-out diagram a name takes more room than its part. A name is
// shown whole, on one or two lines, where it has room. One that, shown whole,
// would run into another part or another part's name keeps one line, cut with
// "…" to about its part's width (index.css, data-name-cut). One that still
// runs into a name gives way (data-name-hidden). The selected part's name is
// always whole, and every part's name is in its tooltip. Worked out on the
// drawn diagram (in screen pixels) when the layout or the zoom step changes.
import { boxOf, type Box } from "./energyRoom";

export interface Name {
  box: Box;
  /** the selected part's name: never cut or hidden */
  fixed: boolean;
}

const GAP = 2; // px on screen a whole name keeps from what it would run into
const near = (a: Box, b: Box, gap: number) =>
  a.x < b.x + b.w + gap && b.x < a.x + a.w + gap && a.y < b.y + b.h + gap && b.y < a.y + a.h + gap;

/** Which names to cut: those whose whole box runs into another part (parts[i]
 *  is name i's own part) or another name. */
export function namesToCut(names: Name[], parts: Box[]): boolean[] {
  return names.map(
    (n, i) =>
      !n.fixed &&
      (parts.some((p, j) => j !== i && near(n.box, p, GAP)) || names.some((m, k) => k !== i && near(n.box, m.box, GAP))),
  );
}

/** Which names give way: the fixed ones are kept first, then each in turn
 *  unless it overlaps a name kept. */
export function namesToHide(names: Name[]): boolean[] {
  const order = names.map((_, i) => i).sort((a, b) => Number(names[b].fixed) - Number(names[a].fixed));
  const kept: Box[] = [];
  const hide = names.map(() => false);
  for (const i of order) {
    if (!names[i].fixed && kept.some((k) => near(names[i].box, k, 0))) hide[i] = true;
    else kept.push(names[i].box);
  }
  return hide;
}

/** Cut or hide the part names in `root` that have no room; show the others whole. */
export function fitNames(root: HTMLElement) {
  const parts = [...root.querySelectorAll<HTMLElement>(".react-flow__node")].flatMap((n) => {
    const box = n.querySelector("[data-node-box]");
    const label = n.querySelector<HTMLElement>(".ss-node-label");
    const name = n.querySelector("[data-node-name]");
    return box && label && name ? [{ box, label, name }] : [];
  });
  const set = (attr: string, on: boolean[]) => parts.forEach((p, i) => p.label.toggleAttribute(attr, on[i]));
  const read = () =>
    parts.map((p) => ({ box: boxOf(p.name.getBoundingClientRect()), fixed: p.label.hasAttribute("data-selected") }));
  set("data-name-hidden", parts.map(() => false));
  set("data-name-cut", parts.map(() => false));
  set("data-name-cut", namesToCut(read(), parts.map((p) => boxOf(p.box.getBoundingClientRect()))));
  set("data-name-hidden", namesToHide(read()));
}
