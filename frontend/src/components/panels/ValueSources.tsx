import { useState } from "react";
import { useProjectStore } from "../../store/projectStore";
import type { ComponentDef, ElementInstance, ParamValue, ParameterDef, ParameterSource, ScalarValue, SourceKind } from "../../types";

export const SOURCE_KINDS: SourceKind[] = ["measured", "datasheet", "estimated", "generated", "library default"];
export const CONFIDENCE = ["0 · not checked", "1 · agrees with its source", "2 · source and method checked"];
/** The confidence in words, as a row and a tooltip say it ("not checked", not "confidence 0"). */
const SURE = ["not checked", "agrees with its source", "source and method checked"];
/** A value written the same way whatever the order of a table's keys. */
const canonical = (v: unknown): unknown =>
  v && typeof v === "object" && !Array.isArray(v)
    ? Object.keys(v)
        .sort((a, b) => Number(a) - Number(b) || a.localeCompare(b))
        .map((k) => [Number.isFinite(Number(k)) ? Number(k) : k, canonical((v as Record<string, unknown>)[k])])
    : v;

/** Whether a part's value is still the one its source was recorded for:
 *  null when that is not known (a source recorded before 0.3). */
export function sourceMatches(el: ElementInstance, def: ComponentDef, key: string): boolean | null {
  const src = el.parameterSources?.[key];
  if (!src || src.value === undefined) return null;
  const now = el.parameterOverrides[key] ?? def.parameters.find((p) => p.key === key)?.default;
  return JSON.stringify(canonical(now)) === JSON.stringify(canonical(src.value));
}

/** "Generated, not checked": a recorded source's kind and how sure it is; a
 *  value changed since its source was recorded says so instead. */
export const sourceWords = (src: ParameterSource, matches: boolean | null = null) =>
  `${src.kind.charAt(0).toUpperCase()}${src.kind.slice(1)}, ${
    matches === false
      ? `no longer matches its source (recorded for ${typeof src.value === "object" ? "another table" : String(src.value)})`
      : (SURE[src.confidence] ?? SURE[0])
  }`;

/** Values that can carry a source: numbers and tables (settings, text and
 *  scripts are choices, not data). */
export const sourced = (p: ParameterDef) =>
  p.type === "number" || p.type === "table1d" || p.type === "table2d" || p.type === "table";

/** A short tag for a recorded source, its full text in the tooltip;
 *  `matches` false: the value has changed since (sourceMatches). */
export function SourceBadge({
  src,
  matches = null,
  compact = false,
}: {
  src?: ParameterSource;
  matches?: boolean | null;
  /** the docked panel: cut short to leave the name room; a part's window shows it whole */
  compact?: boolean;
}) {
  if (!src) return null;
  const tip = `${src.kind} · ${
    matches === false ? sourceWords(src, false).replace(/^[^,]*, /, "") : (SURE[src.confidence] ?? SURE[0])
  }${src.source ? ` · ${src.source}` : ""}${src.note ? ` · ${src.note}` : ""}`;
  return (
    <span
      // (it may shrink to half its cell and cut its text short, so in the narrow
      // Properties panel it neither sticks out nor takes the whole label; the
      // tooltip has the full text)
      className={`ml-1 ${compact ? "max-w-[50%] min-w-0 shrink truncate" : "shrink-0 whitespace-nowrap"} rounded border px-1 text-meta leading-4 ${
        matches === false
          ? "border-[color:var(--ss-warn)] text-[color:var(--ss-warn)]"
          : "border-[color:var(--ss-border)] text-[color:var(--ss-text-dim)]"
      }`}
      title={tip}
      aria-label={`Source: ${tip}`}
      data-testid="source-badge"
    >
      {/* the kind alone: its confidence, in words, is in the tooltip ("datasheet 1" read as a count) */}
      {src.kind === "library default" ? "default" : src.kind}
      {matches === false ? " · changed" : ""}
    </span>
  );
}

/** The part's values that can have a source and that apply to it: a value
 *  shown only for another setting (a battery's cell values with Defined By
 *  Pack values, MOD-08) is left out, as the parameter form leaves it out. */
function sourcedParams(el: ElementInstance, def: ComponentDef) {
  const value = (key: string) => el.parameterOverrides[key] ?? def.parameters.find((q) => q.key === key)?.default;
  return def.parameters.filter(
    (p) => sourced(p) && (!p.showIf || p.showIf.values.includes(value(p.showIf.key) as ScalarValue)),
  );
}

/** How many of a part's values have a recorded source, and how many still
 *  hold the library's default. */
export function sourceCounts(el: ElementInstance, def: ComponentDef) {
  const params = sourcedParams(el, def);
  const withSource = params.filter((p) => el.parameterSources?.[p.key]).length;
  const atDefault = params.filter((p) => !(p.key in el.parameterOverrides) && !el.parameterSources?.[p.key]).length;
  return { total: params.length, withSource, atDefault };
}

/** CON-13: where each value of the part comes from, how sure it is, and a
 *  form to record or change that. */
export function ValueSources({ element, def }: { element: ElementInstance; def: ComponentDef }) {
  const setParameterSource = useProjectStore((s) => s.setParameterSource);
  const params = sourcedParams(element, def);
  const [key, setKey] = useState("");
  const [source, setSource] = useState("");
  const [kind, setKind] = useState<SourceKind>("datasheet");
  const [confidence, setConfidence] = useState<0 | 1 | 2>(0);
  if (params.length === 0) return null;
  const { total, withSource, atDefault } = sourceCounts(element, def);
  const recorded = params.filter((p) => element.parameterSources?.[p.key]);
  const valueOf = (k: string): ParamValue | undefined =>
    element.parameterOverrides[k] ?? def.parameters.find((p) => p.key === k)?.default;
  const pick = (k: string) => {
    setKey(k);
    const src = element.parameterSources?.[k];
    setSource(src?.source ?? "");
    setKind(src?.kind ?? (k in element.parameterOverrides ? "datasheet" : "library default"));
    setConfidence(src?.confidence ?? 0);
  };
  return (
    <details className="text-meta" data-testid="value-sources">
      <summary className="cursor-pointer text-[color:var(--ss-text-dim)]">
        Value sources: {withSource} of {total} recorded, {atDefault} at the library default
      </summary>
      <div className="mt-1 flex flex-col gap-1">
        {recorded.map((p) => {
          const src = element.parameterSources![p.key];
          return (
            <div key={p.key} className="flex items-start gap-1">
              <span className="w-[96px] shrink-0 truncate" title={p.label}>
                {p.label}
              </span>
              {/* one line; the source in full in the tooltip */}
              <span
                className={`min-w-0 flex-1 truncate ${
                  sourceMatches(element, def, p.key) === false ? "text-[color:var(--ss-warn)]" : "text-[color:var(--ss-text-dim)]"
                }`}
                title={src.source || undefined}
              >
                {sourceWords(src, sourceMatches(element, def, p.key))}
                {src.source && ` · ${src.source}`}
              </span>
              <button
                className="ss-toolbtn px-1"
                title={`Forget the source of ${p.label}`}
                aria-label={`Forget the source of ${p.label}`}
                onClick={() => setParameterSource(element.id, p.key, null)}
              >
                ×
              </button>
            </div>
          );
        })}
        <div className="flex flex-col gap-1 border-t border-[color:var(--ss-border)] pt-1">
          <select className="ss-input" aria-label="Parameter to record a source for" value={key} onChange={(e) => pick(e.target.value)}>
            <option value="">Record a source for…</option>
            {params.map((p) => (
              <option key={p.key} value={p.key}>
                {p.label}
              </option>
            ))}
          </select>
          {key && (
            <>
              <input
                className="ss-input"
                aria-label="Source"
                placeholder="Document, URL or test, with its date"
                value={source}
                onChange={(e) => setSource(e.target.value)}
              />
              <div className="flex gap-1">
                <select className="ss-input flex-1" aria-label="Kind of source" value={kind} onChange={(e) => setKind(e.target.value as SourceKind)}>
                  {SOURCE_KINDS.map((k) => (
                    <option key={k} value={k}>
                      {k}
                    </option>
                  ))}
                </select>
                <select
                  className="ss-input flex-1"
                  aria-label="Confidence"
                  value={confidence}
                  onChange={(e) => setConfidence(Number(e.target.value) as 0 | 1 | 2)}
                >
                  {CONFIDENCE.map((c, i) => (
                    <option key={c} value={i}>
                      {c}
                    </option>
                  ))}
                </select>
              </div>
              <button
                className="ss-toolbtn justify-center border border-[color:var(--ss-border)]"
                onClick={() => {
                  // (with the value it is for: an edit after it shows the source no longer matches)
                  const value = valueOf(key);
                  setParameterSource(element.id, key, {
                    source: source.trim(),
                    kind,
                    confidence,
                    ...(value === undefined ? {} : { value: structuredClone(value) }),
                  });
                  setKey("");
                }}
              >
                Save source
              </button>
            </>
          )}
        </div>
      </div>
    </details>
  );
}
