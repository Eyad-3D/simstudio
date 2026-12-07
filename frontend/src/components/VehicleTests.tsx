import { useEffect, useState } from "react";
import * as api from "../api";
import { useProjectStore } from "../store/projectStore";
import { formatNumber } from "../format";

/** The tests, as the engine names them (backend/app/vehicle_tests.py). */
const TESTS: [string, string][] = [
  ["accel_0_100", "0-100 km/h"],
  ["accel_80_120", "80-120 km/h"],
  ["top_speed", "Top speed, and what limits it"],
  ["constant_speed", "Consumption and range at 50, 90 and 120 km/h"],
  ["gradeability", "Steepest grade at 30 km/h"],
  ["coast_down", "Virtual coast-down: road load A, B, C"],
];

const fmt = (v: number) => formatNumber(v, "en", { maximumSignificantDigits: 4 });

/** The last tests' figures, kept while the app is open: the dialog shows them
 *  again as long as the model is unchanged (app pass 2: closing the dialog
 *  lost minutes of work). `model` is the project's content when they ran. */
let last: { model: string; rows: api.VehicleTestRow[]; at: Date; chosen: Set<string> } | null = null;

/** CON-06: one-click vehicle tests on the model as it is. */
export function VehicleTestsDialog({ onClose }: { onClose: () => void }) {
  const project = useProjectStore((s) => s.project);
  const [kept] = useState(() => (project && last?.model === JSON.stringify(project) ? last : null));
  const [chosen, setChosen] = useState<Set<string>>(kept?.chosen ?? new Set(TESTS.map(([id]) => id)));
  const [busy, setBusy] = useState(false);
  const [rows, setRows] = useState<api.VehicleTestRow[] | null>(kept?.rows ?? null);
  const [at, setAt] = useState<Date | null>(kept?.at ?? null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const run = async () => {
    if (!project) return;
    setBusy(true);
    setError(null);
    setRows(null);
    try {
      const ids = TESTS.map(([id]) => id).filter((id) => chosen.has(id));
      const model = JSON.stringify(project);
      const { rows } = await api.vehicleTests(project, ids);
      // kept even if the dialog was closed while they ran
      last = { model, rows, at: new Date(), chosen };
      setRows(rows);
      setAt(last.at);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-[110] flex items-center justify-center bg-black/40">
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Vehicle tests"
        className="flex max-h-[90vh] w-[640px] max-w-[94vw] flex-col overflow-hidden rounded-md border border-[color:var(--ss-border)] bg-[color:var(--ss-panel)] shadow-2xl"
      >
        <div className="border-b border-[color:var(--ss-border)] bg-[color:var(--ss-panel-alt)] px-4 py-2.5 text-title font-semibold">
          Vehicle tests
        </div>
        <div className="flex flex-col gap-2 overflow-y-auto px-4 py-3 text-body">
          <p className="leading-snug text-[color:var(--ss-text-dim)]">
            Runs standard tests on this model as it is, without changing it. Each test adds its own runs; none is stored.
          </p>
          <fieldset className="flex flex-col gap-1">
            {TESTS.map(([id, label]) => (
              <label key={id} className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={chosen.has(id)}
                  onChange={(e) =>
                    setChosen((prev) => {
                      const next = new Set(prev);
                      if (e.target.checked) next.add(id);
                      else next.delete(id);
                      return next;
                    })
                  }
                />
                {label}
              </label>
            ))}
          </fieldset>
          {error && (
            <p role="alert" className="text-red-600">
              {error}
            </p>
          )}
          {rows && at && (
            <p className="text-meta text-[color:var(--ss-text-dim)]">
              Run at {at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })} on the model as it is now.
            </p>
          )}
          {rows && (
            <table className="w-full border-collapse text-left">
              <thead>
                <tr className="text-meta text-[color:var(--ss-text-dim)]">
                  <th className="py-1 pr-2 font-normal">Figure</th>
                  <th className="py-1 pr-2 text-right font-normal">Value</th>
                  <th className="py-1 font-normal">How, and what limits it</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((r, i) => (
                  <tr key={i} className="border-t border-[color:var(--ss-border)]">
                    <td className="py-1 pr-2">{r.what}</td>
                    <td className="whitespace-nowrap py-1 pr-2 text-right tabular-nums">
                      {r.value == null ? "—" : `${fmt(r.value)} ${r.unit}`}
                    </td>
                    <td className="py-1 text-meta text-[color:var(--ss-text-dim)]">
                      {r.how}
                      {r.note && <span className="block text-[color:var(--ss-text)]">{r.note}</span>}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
        <div className="flex justify-end gap-2 border-t border-[color:var(--ss-border)] px-4 py-2.5">
          <button className="ss-toolbtn border border-[color:var(--ss-border)] px-3" onClick={onClose}>
            Close
          </button>
          <button
            className="rounded bg-[color:var(--ss-accent-fill)] px-3 py-1 text-body font-semibold text-white hover:brightness-110 disabled:opacity-40"
            disabled={busy || !project || chosen.size === 0}
            onClick={() => void run()}
          >
            {busy ? "Running the tests…" : "Run the tests"}
          </button>
        </div>
      </div>
    </div>
  );
}
