import { useEffect, useId, useRef, useState } from "react";
import { FileUp, X } from "lucide-react";
import * as api from "../api";
import { useOwnerWindow } from "../ownerWindow";
import type { Table1D, Table2D } from "../types";
import { fixedNumber, formatNumber } from "../format";

export interface ImportTarget {
  componentDefId: string;
  paramKey: string;
  /** the Road Profile's mode: its x axis is distance or time */
  mode?: string;
}

const UNIT_LABELS: Record<string, string> = {
  x: "the first column",
  y: "the second column",
  cols: "the column values",
  rows: "the row values",
  value: "the map's values",
};

/** "Import from file…" next to a table, map or profile grid (STD-10): pick a
 *  CSV or Excel file, check what was read in a preview, then apply it as one
 *  undo step. The engine finds the data and converts the units. */
export function ImportFromFileButton({
  target,
  onApply,
}: {
  target: ImportTarget;
  onApply: (value: Table1D | Table2D | string) => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const [file, setFile] = useState<{ name: string; data: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  return (
    <>
      <button
        className="ss-toolbtn border border-[color:var(--ss-border)] px-1.5 text-meta"
        title="Read this table from a CSV or Excel (.xlsx) file; you see what was read before anything changes"
        onClick={() => input.current?.click()}
      >
        <FileUp size={12} /> Import from file…
      </button>
      <input
        ref={input}
        type="file"
        accept=".csv,.tsv,.txt,.xlsx,.xlsm,text/csv,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        className="hidden"
        aria-label="Table file to import"
        onChange={async (e) => {
          const f = e.target.files?.[0];
          e.target.value = "";
          if (!f) return;
          try {
            setError(null);
            setFile({ name: f.name, data: await api.fileToBase64(f) });
          } catch (err) {
            setError(`The file could not be read: ${(err as Error).message}`);
          }
        }}
      />
      {error && (
        <span role="alert" className="ss-param-problem text-meta">
          {error}
        </span>
      )}
      {file && (
        <ImportTableDialog
          file={file}
          target={target}
          onClose={() => setFile(null)}
          onApply={(v) => {
            onApply(v);
            setFile(null);
          }}
        />
      )}
    </>
  );
}

function ImportTableDialog({
  file,
  target,
  onClose,
  onApply,
}: {
  file: { name: string; data: string };
  target: ImportTarget;
  onClose: () => void;
  onApply: (value: Table1D | Table2D | string) => void;
}) {
  const [options, setOptions] = useState<api.TableImportOptions>({});
  const [result, setResult] = useState<api.TableImport | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [rangeText, setRangeText] = useState("");
  const titleId = useId();
  const applyRef = useRef<HTMLButtonElement>(null);

  // the target is rebuilt on every render of the editor: compare its content
  const targetKey = JSON.stringify(target);
  useEffect(() => {
    let stale = false;
    api
      .importTableFile(file, JSON.parse(targetKey) as ImportTarget, options)
      .then((r) => {
        if (stale) return;
        setResult(r);
        setFailure(null);
      })
      .catch((e: Error) => !stale && setFailure(e.message.replace(/^\d+ /, "")));
    return () => {
      stale = true;
    };
  }, [file, targetKey, options]);

  useEffect(() => {
    if (result?.ok) applyRef.current?.focus();
  }, [result?.ok]);

  const win = useOwnerWindow();
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    win.addEventListener("keydown", onKey);
    return () => win.removeEventListener("keydown", onKey);
  }, [onClose, win]);

  const set = (patch: api.TableImportOptions) => setOptions((o) => ({ ...o, ...patch }));
  const colName = (c: api.TableImport["columns"][number]) =>
    `${c.letter}: ${c.header || "(no header)"}`;

  return (
    <div
      className="ss-import-dialog fixed inset-0 z-[110] flex items-center justify-center bg-black/35"
      onMouseDown={(e) => e.target === e.currentTarget && onClose()}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        className="flex max-h-[86vh] w-[min(620px,calc(100vw-32px))] flex-col overflow-hidden rounded-md border border-[color:var(--ss-border)] bg-[color:var(--ss-panel)] shadow-2xl"
      >
        <div className="flex items-center gap-2 border-b border-[color:var(--ss-border)] bg-[color:var(--ss-panel-alt)] px-3 py-2">
          <FileUp size={15} className="text-[color:var(--ss-accent)]" />
          <span id={titleId} className="min-w-0 truncate text-title font-semibold">
            Import {result?.target ?? "table"} from {file.name}
          </span>
          <button className="ss-toolbtn ml-auto" title="Close (Esc)" aria-label="Close the dialog" onClick={onClose}>
            <X size={14} />
          </button>
        </div>
        <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto p-3 text-body">
          {failure && (
            <p role="alert" className="ss-param-problem">
              {failure}
            </p>
          )}
          {!result && !failure && <p className="text-[color:var(--ss-text-dim)]">Reading the file…</p>}
          {result && (
            <>
              <div className="flex flex-wrap items-end gap-2">
                <SheetField
                  fileName={file.name}
                  sheet={result.sheet}
                  sheets={result.sheets}
                  onPick={(sheet) => setOptions({ sheet })}
                />
                <label className="flex flex-col gap-0.5">
                  <span className="text-meta text-[color:var(--ss-text-dim)]">Cells (e.g. B3:F20)</span>
                  <input
                    className="ss-input w-[110px]"
                    value={rangeText}
                    placeholder={result.range || "whole sheet"}
                    onChange={(e) => setRangeText(e.target.value)}
                    onBlur={() => set({ range: rangeText.trim() || undefined })}
                    onKeyDown={(e) => e.key === "Enter" && set({ range: rangeText.trim() || undefined })}
                  />
                </label>
                {result.kind !== "table2d" && result.columns.length > 2 && (
                  <>
                    <label className="flex flex-col gap-0.5">
                      <span className="text-meta text-[color:var(--ss-text-dim)]">
                        {result.axes[0]?.name} from
                      </span>
                      <select
                        className="ss-input"
                        value={result.xColumn ?? ""}
                        onChange={(e) => set({ xColumn: Number(e.target.value), units: undefined })}
                      >
                        {result.columns.map((c) => (
                          <option key={c.index} value={c.index}>
                            {colName(c)}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label className="flex flex-col gap-0.5">
                      <span className="text-meta text-[color:var(--ss-text-dim)]">{result.valueName} from</span>
                      <select
                        className="ss-input"
                        value={result.yColumn ?? ""}
                        onChange={(e) => set({ yColumn: Number(e.target.value), units: undefined })}
                      >
                        {result.columns.map((c) => (
                          <option key={c.index} value={c.index}>
                            {colName(c)}
                          </option>
                        ))}
                      </select>
                    </label>
                  </>
                )}
                {result.decimal && (result.decimalQuestion || options.decimal) && (
                  <label className="flex flex-col gap-0.5">
                    <span className="text-meta text-[color:var(--ss-text-dim)]">Decimal mark</span>
                    <select
                      className="ss-input"
                      value={result.decimal}
                      onChange={(e) => set({ decimal: e.target.value as "comma" | "point" })}
                    >
                      <option value="comma">comma (1,5 = 1.5; 1.000 = 1000)</option>
                      <option value="point">point (1.5; 1,000 = 1000)</option>
                    </select>
                  </label>
                )}
                {result.kind === "table2d" && (
                  <label className="flex items-center gap-1 pb-1">
                    <input
                      type="checkbox"
                      checked={result.transpose}
                      onChange={(e) => set({ transpose: e.target.checked, units: undefined })}
                    />
                    Swap rows and columns
                  </label>
                )}
              </div>

              {Object.keys(result.units).length > 0 && (
                <div className="flex flex-wrap gap-2">
                  {Object.entries(result.units).map(([k, u]) => (
                    <label key={k} className="flex flex-col gap-0.5">
                      <span className="text-meta text-[color:var(--ss-text-dim)]">
                        Unit of {UNIT_LABELS[k] ?? k}
                        {u.how === "header" ? " (from the file)" : u.how === "guessed" ? " (guessed)" : ""}
                      </span>
                      <select
                        className="ss-input"
                        value={u.used}
                        onChange={(e) => set({ units: { ...(options.units ?? {}), [k]: e.target.value } })}
                      >
                        {u.options.map((o) => (
                          <option key={o} value={o}>
                            {o === u.target ? `${o} (as stored)` : o === "fraction" ? "fraction (0.05 = 5 %)" : o}
                          </option>
                        ))}
                      </select>
                    </label>
                  ))}
                </div>
              )}
              {result.decimalQuestion && (
                <p className="rounded border border-[color:var(--ss-warning,#b58900)] px-2 py-1">
                  {result.decimalQuestion} Change the decimal mark above if that is wrong.
                </p>
              )}
              {Object.values(result.units)
                .filter((u) => u.question)
                .map((u) => (
                  <p key={u.question} className="rounded border border-[color:var(--ss-warning,#b58900)] px-2 py-1">
                    {u.question} Change the unit above if not.
                  </p>
                ))}

              {result.errors.length > 0 && (
                <div role="alert">
                  <p className="font-semibold">The file cannot be imported as it is:</p>
                  <ul className="ml-4 list-disc">
                    {result.errors.map((e, i) => (
                      <li key={i} className="ss-param-problem">
                        {e.text}
                      </li>
                    ))}
                  </ul>
                </div>
              )}
              {result.warnings.length > 0 && (
                <ul className="ml-4 list-disc text-[color:var(--ss-text-dim)]">
                  {result.warnings.slice(0, 5).map((w, i) => (
                    <li key={i}>{w.text}</li>
                  ))}
                </ul>
              )}
              {result.ok && result.preview && <Preview result={result} />}
              {result.notes.length > 0 && (
                <p className="text-meta text-[color:var(--ss-text-dim)]">{result.notes.join(" · ")}</p>
              )}
              {!result.ok && result.cells.length > 0 && <Cells cells={result.cells} />}
            </>
          )}
        </div>
        <div className="flex items-center justify-end gap-2 border-t border-[color:var(--ss-border)] px-3 py-2">
          <span className="mr-auto text-meta text-[color:var(--ss-text-dim)]">
            {result?.ok ? "Replaces the whole table; Undo (Ctrl+Z) brings it back." : ""}
          </span>
          <button className="ss-toolbtn border border-[color:var(--ss-border)] px-2" onClick={onClose}>
            Cancel
          </button>
          <button
            ref={applyRef}
            className="ss-toolbtn border border-[color:var(--ss-accent)] bg-[color:var(--ss-accent)] px-2 text-white disabled:opacity-40"
            disabled={!result?.ok || result.value == null}
            onClick={() => result?.value != null && onApply(result.value)}
          >
            Apply{result?.ok ? ` (${formatNumber(result.points, "en")} points)` : ""}
          </button>
        </div>
      </div>
    </div>
  );
}

const fmt = (v: number) =>
  Math.abs(v) >= 1000 ? formatNumber(v, "en", { maximumFractionDigits: 1 }) : String(+v.toPrecision(4));

/** What will be stored: a 1-D table or profile as a small line chart, a map
 *  as its first rows and columns. */
export function Preview({
  result,
}: {
  result: Pick<api.TableImport, "axes" | "valueName" | "valueUnit"> & { preview: api.TableImport["preview"] };
}) {
  const p = result.preview;
  if (!p) return null;
  if (Array.isArray(p)) {
    const xs = p.map((q) => q[0]);
    const ys = p.map((q) => q[1]);
    const [x0, x1] = [Math.min(...xs), Math.max(...xs)];
    const [y0, y1] = [Math.min(...ys), Math.max(...ys)];
    const W = 560;
    const H = 150;
    const sx = (x: number) => 40 + ((x - x0) / (x1 - x0 || 1)) * (W - 50);
    const sy = (y: number) => H - 20 - ((y - y0) / (y1 - y0 || 1)) * (H - 30);
    const axis = result.axes[0];
    return (
      <figure className="m-0">
        <svg
          viewBox={`0 0 ${W} ${H}`}
          className="w-full rounded border border-[color:var(--ss-border)]"
          role="img"
          aria-label={`Preview: ${result.valueName} from ${fmt(y0)} to ${fmt(y1)} ${result.valueUnit} over ${axis.name} ${fmt(x0)} to ${fmt(x1)} ${axis.unit}`}
        >
          <polyline
            fill="none"
            stroke="var(--ss-accent)"
            strokeWidth={1.5}
            points={p.map(([x, y]) => `${sx(x).toFixed(1)},${sy(y).toFixed(1)}`).join(" ")}
          />
          <text x={4} y={14} fontSize={12} fill="var(--ss-text-dim)">
            {fmt(y1)}
          </text>
          <text x={4} y={H - 22} fontSize={12} fill="var(--ss-text-dim)">
            {fmt(y0)}
          </text>
          <text x={40} y={H - 5} fontSize={12} fill="var(--ss-text-dim)">
            {fmt(x0)}
          </text>
          <text x={W - 6} y={H - 5} fontSize={12} textAnchor="end" fill="var(--ss-text-dim)">
            {fmt(x1)} {axis.unit}
          </text>
        </svg>
        <figcaption className="text-meta text-[color:var(--ss-text-dim)]">
          {result.valueName} ({result.valueUnit}) over {axis.name} ({axis.unit}), {formatNumber(p.length, "en")} points,
          as it will be stored
        </figcaption>
      </figure>
    );
  }
  const [outer, inner] = result.axes;
  const cols = p.cols.slice(0, 8);
  const rows = p.rows.slice(0, 8);
  return (
    <figure className="m-0 overflow-x-auto">
      <table className="border-collapse text-meta">
        <thead>
          <tr>
            <th className="border border-[color:var(--ss-border)] px-1 text-left font-normal text-[color:var(--ss-text-dim)]">
              {inner.name} \ {outer.name}
            </th>
            {cols.map((c) => (
              <th key={c} className="border border-[color:var(--ss-border)] px-1">
                {fmt(c)}
              </th>
            ))}
            {p.cols.length > cols.length && <th className="px-1">…</th>}
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr key={r}>
              <th className="border border-[color:var(--ss-border)] px-1">{fmt(r)}</th>
              {cols.map((_, j) => (
                <td key={j} className="border border-[color:var(--ss-border)] px-1 text-right">
                  {fmt(p.values[i][j])}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      <figcaption className="text-meta text-[color:var(--ss-text-dim)]">
        Columns: {outer.name} ({outer.unit}), {p.cols.length}; rows: {inner.name} ({inner.unit}), {p.rows.length};
        values: {result.valueName} ({result.valueUnit}), as they will be stored
      </figcaption>
    </figure>
  );
}

/** A workbook's sheet that was read, or null: a text file's "sheet" is the
 *  file itself, and "*" is every sheet. */
export function workbookSheet(fileName: string, sheet: string | null | undefined): string | null {
  return /\.xls[xm]$/i.test(fileName) && sheet && sheet !== "*" ? sheet : null;
}

/** The sheet read: a choice when the workbook has several, else its name
 *  (none for a text file). */
export function SheetField({
  fileName,
  sheet,
  sheets,
  onPick,
}: {
  fileName: string;
  sheet: string;
  sheets: { name: string }[];
  onPick: (sheet: string) => void;
}) {
  if (sheets.length > 1)
    return (
      <label className="flex flex-col gap-0.5">
        <span className="text-meta text-[color:var(--ss-text-dim)]">Sheet</span>
        <select className="ss-input" value={sheet} onChange={(e) => onPick(e.target.value)}>
          {sheets.map((s) => (
            <option key={s.name} value={s.name}>
              {s.name}
            </option>
          ))}
        </select>
      </label>
    );
  const read = workbookSheet(fileName, sheet);
  if (!read) return null;
  return (
    <div className="flex flex-col gap-0.5" data-import-sheet>
      <span className="text-meta text-[color:var(--ss-text-dim)]">Sheet</span>
      <span className="py-[3px]">{read}</span>
    </div>
  );
}

/** The first cells of the sheet as read, to see where the data is; the
 *  cells a problem names (`marked`, "B7") are outlined. */
export function Cells({ cells, marked }: { cells: api.TableImport["cells"]; marked?: Set<string> }) {
  const width = Math.min(10, Math.max(...cells.map((r) => r.length)));
  const letter = (i: number) => String.fromCharCode(65 + i);
  return (
    <div className="overflow-x-auto">
      <p className="text-meta text-[color:var(--ss-text-dim)]">The start of the sheet:</p>
      <table className="border-collapse text-meta">
        <thead>
          <tr>
            <th />
            {Array.from({ length: width }, (_, i) => (
              <th key={i} className="px-1 font-normal text-[color:var(--ss-text-dim)]">
                {letter(i)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {cells.slice(0, 12).map((r, i) => (
            <tr key={i}>
              <th className="pr-1 font-normal text-[color:var(--ss-text-dim)]">{i + 1}</th>
              {Array.from({ length: width }, (_, j) => (
                <td
                  key={j}
                  className={`max-w-[90px] truncate border px-1 ${
                    marked?.has(`${letter(j)}${i + 1}`)
                      ? "border-[color:var(--ss-err)] outline outline-1 outline-[color:var(--ss-err)]"
                      : "border-[color:var(--ss-border)]"
                  }`}
                >
                  {r[j] ?? ""}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

const CYCLE_UNIT_LABELS: Record<string, string> = {
  x: "the time or distance",
  speed: "the speed",
  grade: "the grade",
};

/** "1,800 s · 23.27 km · top 131.3 km/h", or for a cycle against distance
 *  "800 m · top 70 km/h"; " · with grade" when it has one. */
export function cycleFigures(info: api.CycleInfo): string {
  const parts =
    info.axis === "distance"
      ? [`${Math.round(info.distance_km * 1000).toLocaleString("en")} m`]
      : [`${formatNumber(info.duration_s, "en")} s`, `${fixedNumber(info.distance_km, 2)} km`];
  if (info.speed !== false) parts.push(`top ${fixedNumber(info.vmax_kmh, 1)} km/h`);
  if (info.grade) parts.push(info.speed === false ? "grade only" : "with grade");
  return parts.join(" · ");
}

/** Import a drive cycle of one's own from a CSV or Excel file (CON-11):
 *  pick the file, check the columns, units and preview, name it, and keep
 *  it in the project. `onAdd` keeps it (and says under which id), or
 *  returns null when it cannot. */
export function ImportCycleDialog({
  onClose,
  onAdd,
}: {
  onClose: () => void;
  onAdd: (cycle: {
    name: string;
    axis: "time" | "distance";
    x: number[];
    speed: number[] | null;
    grade: number[] | null;
    source: string;
  }) => string | null;
}) {
  const input = useRef<HTMLInputElement>(null);
  const chooseRef = useRef<HTMLButtonElement>(null);
  const nameRef = useRef<HTMLInputElement>(null);
  const [file, setFile] = useState<{ name: string; data: string } | null>(null);
  const [options, setOptions] = useState<api.CycleImportOptions>({});
  const [result, setResult] = useState<api.CycleImport | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [rangeText, setRangeText] = useState("");
  const titleId = useId();
  const nameId = useId();

  useEffect(() => chooseRef.current?.focus(), []);
  useEffect(() => {
    if (!file) return;
    let stale = false;
    api
      .importCycleFile(file, options)
      .then((r) => {
        if (stale) return;
        setResult(r);
        setFailure(null);
      })
      .catch((e: Error) => !stale && setFailure(e.message.replace(/^\d+ /, "")));
    return () => {
      stale = true;
    };
  }, [file, options]);
  useEffect(() => {
    if (result?.ok) nameRef.current?.focus();
  }, [result?.ok]);
  const win = useOwnerWindow();
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    win.addEventListener("keydown", onKey);
    return () => win.removeEventListener("keydown", onKey);
  }, [onClose, win]);

  const read = async (f: File) => {
    try {
      setFailure(null);
      setResult(null);
      setOptions({});
      setRangeText("");
      setName(f.name.replace(/\.[^.]+$/, "").slice(0, 200));
      setFile({ name: f.name, data: await api.fileToBase64(f) });
    } catch (err) {
      setFailure(`The file could not be read: ${(err as Error).message}`);
    }
  };
  const set = (patch: api.CycleImportOptions) => setOptions((o) => ({ ...o, ...patch }));
  const colName = (c: api.TableImport["columns"][number]) => `${c.letter}: ${c.header || "(no header)"}`;
  const xName = result?.axis === "distance" ? "Distance" : "Time";
  const canAdd = Boolean(result?.ok && result.cycle && name.trim());

  return (
    <div
      className="ss-import-dialog fixed inset-0 z-[110] flex items-center justify-center bg-black/35"
      onMouseDown={(e) => e.target === e.currentTarget && onClose()}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        className="flex max-h-[86vh] w-[min(620px,calc(100vw-32px))] flex-col overflow-hidden rounded-md border border-[color:var(--ss-border)] bg-[color:var(--ss-panel)] shadow-2xl"
        onDragOver={(e) => e.preventDefault()}
        onDrop={(e) => {
          e.preventDefault();
          const f = e.dataTransfer.files?.[0];
          if (f) void read(f);
        }}
      >
        <div className="flex items-center gap-2 border-b border-[color:var(--ss-border)] bg-[color:var(--ss-panel-alt)] px-3 py-2">
          <FileUp size={15} className="text-[color:var(--ss-accent)]" />
          <span id={titleId} className="min-w-0 truncate text-title font-semibold">
            Import a drive cycle{file ? ` from ${file.name}` : ""}
          </span>
          <button className="ss-toolbtn ml-auto" title="Close (Esc)" aria-label="Close the dialog" onClick={onClose}>
            <X size={14} />
          </button>
        </div>
        <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto p-3 text-body">
          <p className="text-[color:var(--ss-text-dim)]">
            A CSV or Excel (.xlsx) file with a time column (s) or a distance column (m), and a speed column (km/h, m/s
            or mph), a road grade column (%), or both. The cycle is kept in this project, and its Drive Cycle lists
            offer it beside the standard ones.
          </p>
          <div className="flex items-center gap-2">
            <button
              ref={chooseRef}
              className="ss-toolbtn border border-[color:var(--ss-border)] px-2"
              onClick={() => input.current?.click()}
            >
              <FileUp size={12} /> {file ? "Choose another file…" : "Choose a file…"}
            </button>
            <span className="text-meta text-[color:var(--ss-text-dim)]">or drop it here</span>
            <input
              ref={input}
              type="file"
              accept=".csv,.tsv,.txt,.xlsx,.xlsm,text/csv,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
              className="hidden"
              aria-label="Drive cycle file to import"
              onChange={(e) => {
                const f = e.target.files?.[0];
                e.target.value = "";
                if (f) void read(f);
              }}
            />
          </div>
          {failure && (
            <p role="alert" className="ss-param-problem">
              {failure}
            </p>
          )}
          {file && !result && !failure && <p className="text-[color:var(--ss-text-dim)]">Reading the file…</p>}
          {result && (
            <>
              <div className="flex flex-wrap items-end gap-2">
                <SheetField
                  fileName={file?.name ?? ""}
                  sheet={result.sheet}
                  sheets={result.sheets}
                  onPick={(sheet) => setOptions({ sheet })}
                />
                <label className="flex flex-col gap-0.5">
                  <span className="text-meta text-[color:var(--ss-text-dim)]">Cells (e.g. B3:F20)</span>
                  <input
                    className="ss-input w-[110px]"
                    value={rangeText}
                    placeholder={result.range || "whole sheet"}
                    onChange={(e) => setRangeText(e.target.value)}
                    onBlur={() => set({ range: rangeText.trim() || undefined })}
                    onKeyDown={(e) => e.key === "Enter" && set({ range: rangeText.trim() || undefined })}
                  />
                </label>
                <label className="flex flex-col gap-0.5">
                  <span className="text-meta text-[color:var(--ss-text-dim)]">Points against</span>
                  <select
                    className="ss-input"
                    value={result.axis}
                    onChange={(e) =>
                      set({
                        axis: e.target.value as "time" | "distance",
                        xColumn: undefined,
                        speedColumn: undefined,
                        gradeColumn: undefined,
                        units: undefined,
                      })
                    }
                  >
                    <option value="time">Time (a drive cycle)</option>
                    <option value="distance">Distance (a lap, a route)</option>
                  </select>
                </label>
                {result.decimal && (result.decimalQuestion || options.decimal) && (
                  <label className="flex flex-col gap-0.5">
                    <span className="text-meta text-[color:var(--ss-text-dim)]">Decimal mark</span>
                    <select
                      className="ss-input"
                      value={result.decimal}
                      onChange={(e) => set({ decimal: e.target.value as "comma" | "point" })}
                    >
                      <option value="comma">comma (1,5 = 1.5; 1.000 = 1000)</option>
                      <option value="point">point (1.5; 1,000 = 1000)</option>
                    </select>
                  </label>
                )}
              </div>
              {result.columns.length > 0 && (
                <div className="flex flex-wrap items-end gap-2">
                  {(
                    [
                      ["xColumn", `${xName} from`, false],
                      ["speedColumn", "Speed from", result.axis === "distance"],
                      ["gradeColumn", "Grade from", true],
                    ] as const
                  ).map(([key, text, optional]) => {
                    const current =
                      key === "xColumn"
                        ? result.xColumn
                        : key === "speedColumn"
                          ? result.speedColumn
                          : result.gradeColumn;
                    return (
                      <label key={key} className="flex flex-col gap-0.5">
                        <span className="text-meta text-[color:var(--ss-text-dim)]">{text}</span>
                        <select
                          className="ss-input"
                          value={current ?? -1}
                          onChange={(e) =>
                            set({
                              [key]: Number(e.target.value),
                              units: undefined,
                            })
                          }
                        >
                          {optional && <option value={-1}>(none)</option>}
                          {result.columns.map((c) => (
                            <option key={c.index} value={c.index}>
                              {colName(c)}
                            </option>
                          ))}
                        </select>
                      </label>
                    );
                  })}
                </div>
              )}
              {Object.keys(result.units).length > 0 && (
                <div className="flex flex-wrap gap-2">
                  {Object.entries(result.units).map(([k, u]) => (
                    <label key={k} className="flex flex-col gap-0.5">
                      <span className="text-meta text-[color:var(--ss-text-dim)]">
                        Unit of {CYCLE_UNIT_LABELS[k] ?? k}
                        {u.how === "header" ? " (from the file)" : u.how === "guessed" ? " (guessed)" : ""}
                      </span>
                      <select
                        className="ss-input"
                        value={u.used}
                        onChange={(e) =>
                          set({
                            units: {
                              ...(options.units ?? {}),
                              [k]: e.target.value,
                            },
                          })
                        }
                      >
                        {u.options.map((o) => (
                          <option key={o} value={o}>
                            {o === u.target ? `${o} (as stored)` : o === "fraction" ? "fraction (0.05 = 5 %)" : o}
                          </option>
                        ))}
                      </select>
                    </label>
                  ))}
                </div>
              )}
              {result.decimalQuestion && (
                <p className="rounded border border-[color:var(--ss-warning,#b58900)] px-2 py-1">
                  {result.decimalQuestion} Change the decimal mark above if that is wrong.
                </p>
              )}
              {Object.values(result.units)
                .filter((u) => u.question)
                .map((u) => (
                  <p key={u.question} className="rounded border border-[color:var(--ss-warning,#b58900)] px-2 py-1">
                    {u.question} Change the unit above if not.
                  </p>
                ))}
              {result.errors.length > 0 && (
                <div role="alert">
                  <p className="font-semibold">The file cannot be imported as a cycle as it is:</p>
                  <ul className="ml-4 list-disc">
                    {result.errors.map((e, i) => (
                      <li key={i} className="ss-param-problem">
                        {e.text}
                      </li>
                    ))}
                  </ul>
                </div>
              )}
              {result.warnings.length > 0 && (
                <ul className="ml-4 list-disc text-[color:var(--ss-text-dim)]">
                  {result.warnings.slice(0, 5).map((w, i) => (
                    <li key={i}>{w.text}</li>
                  ))}
                </ul>
              )}
              {result.ok && result.preview && <Preview result={result} />}
              {result.ok && result.info && (
                <p data-testid="cycle-import-figures">
                  {result.axis === "distance" ? "Against distance" : "Against time"}: {cycleFigures(result.info)}
                </p>
              )}
              {result.notes.length > 0 && (
                <p className="text-meta text-[color:var(--ss-text-dim)]">{result.notes.join(" · ")}</p>
              )}
              {!result.ok && result.cells.length > 0 && <Cells cells={result.cells} />}
              {result.ok && (
                <label className="flex flex-col gap-0.5" htmlFor={nameId}>
                  <span className="text-meta text-[color:var(--ss-text-dim)]">Name in the Drive Cycle lists</span>
                  <input
                    id={nameId}
                    ref={nameRef}
                    className="ss-input"
                    maxLength={200}
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                  />
                </label>
              )}
            </>
          )}
        </div>
        <div className="flex items-center justify-end gap-2 border-t border-[color:var(--ss-border)] px-3 py-2">
          <span className="mr-auto text-meta text-[color:var(--ss-text-dim)]">
            {result?.ok ? "Kept in the project file; Undo (Ctrl+Z) takes it out again." : ""}
          </span>
          <button className="ss-toolbtn border border-[color:var(--ss-border)] px-2" onClick={onClose}>
            Cancel
          </button>
          <button
            className="ss-toolbtn border border-[color:var(--ss-accent)] bg-[color:var(--ss-accent)] px-2 text-white disabled:opacity-40"
            disabled={!canAdd}
            onClick={() => {
              if (!result?.cycle || !file || !name.trim()) return;
              const { axis, x, speed, grade } = result.cycle;
              if (
                onAdd({
                  name: name.trim(),
                  axis,
                  x,
                  speed,
                  grade,
                  source: file.name,
                }) !== null
              )
                onClose();
            }}
          >
            Add to project
            {result?.ok ? ` (${formatNumber(result.points, "en")} points)` : ""}
          </button>
        </div>
      </div>
    </div>
  );
}
