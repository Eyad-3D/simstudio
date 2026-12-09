import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it } from "vitest";
import type { ReferenceCheck, SimRun } from "../../types";
import { LONG_SOURCE, ReferenceList, unjudgedWhy } from "./ExpectedValues";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const snapshot = (liveEdits: { note?: string }[]) =>
  ({ liveEdits: liveEdits.map((e) => ({ t: 83, elementId: "el-vehicle", key: "mass_kg", value: 2500, ...e })) }) as SimRun["snapshot"];

it("a sweep point or a run changed while it ran is not judged against the case's expected values", () => {
  const sweep = { sweepParam: "Vehicle Mass", sweepValue: 2300, sweepUnit: "kg" };
  expect(unjudgedWhy(sweep)).toBe(
    "Not judged: this run sets Vehicle Mass to 2,300 kg, and the expected values are for the case as it is.",
  );
  expect(unjudgedWhy({ snapshot: snapshot([{}]) })).toMatch(/^Not judged: a value was changed while this run ran/);
  // an edit the run did not make (it takes effect on the next run) changed nothing
  expect(unjudgedWhy({ snapshot: snapshot([{ note: "on the next run" }]) })).toBeNull();
  expect(unjudgedWhy({ snapshot: snapshot([]) })).toBeNull();
});

it("says why in the grades' place, and keeps the hand calculations", async () => {
  const check = (automatic: boolean, label: string) =>
    ({ label, value: 7.965, reference: 11.11, unit: "kWh/100km", grade: "outside", automatic, bound: "two-sided" }) as ReferenceCheck;
  const host = document.body.appendChild(document.createElement("div"));
  await act(async () =>
    createRoot(host).render(
      <ReferenceList checks={[check(false, "Consumption"), check(true, "Hand check")]} unjudged="Not judged: because." />,
    ),
  );
  expect(host.textContent).toContain("Not judged: because.");
  expect(host.textContent).not.toContain("Consumption");
  expect(host.textContent).toContain("Hand check");
});

it("Results folds a long source under how the expected value was worked out; a short one stays on the line", async () => {
  const check = (source: string) =>
    ({ label: "Consumption", value: 16.77, reference: 16.78, unit: "kWh/100km", grade: "within", automatic: false, bound: "two-sided", source }) as ReferenceCheck;
  const long = `Hand calculation: ${"the air-conditioning's share, ".repeat(Math.ceil(LONG_SOURCE / 30))}`;
  const show = async (list: React.ReactNode) => {
    const host = document.body.appendChild(document.createElement("div"));
    await act(async () => createRoot(host).render(list));
    return host;
  };
  const results = await show(<ReferenceList checks={[check(long)]} compact />);
  const fold = results.querySelector("details")!;
  expect(fold.querySelector("summary")!.textContent).toBe("How 16.78 was worked out");
  expect(fold.open).toBe(false);
  expect(fold.textContent).toContain(long);
  // a citation stays on the verdict's line
  const short = await show(<ReferenceList checks={[check("maker's figure")]} compact />);
  expect(short.querySelector("details")).toBeNull();
  expect(short.textContent).toContain("· maker's figure");
  // Run info, with the room, keeps the long one on the line
  const info = await show(<ReferenceList checks={[check(long)]} />);
  expect(info.querySelector("details")).toBeNull();
  expect(info.textContent).toContain(`· ${long}`);
});
