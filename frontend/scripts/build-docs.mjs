// Build the help pages (LRN-04): the repo's Markdown and the component
// catalogue, rendered to static HTML in frontend/public/help (not tracked).
// Vite copies that folder into dist, the engine serves it at /help/ and the
// desktop app ships it, so the help opens with no network. Runs before
// `npm run dev` and `npm run build`, after sync-data.mjs.
//
// Pages come from docs/help/ (written by hand), README sections, the docs/
// pages, the examples, components.json and cycles.json. A link to a page or
// heading that does not exist, or a README section that was renamed, stops
// the build. Each page's Markdown is written beside its HTML.
//
// The app's copy holds only what a user needs (forUsers below), and the
// developer pages (DEVELOPER) are built, so links in the repo's pages still
// resolve, but not listed or searched; a user page that links to one shows
// the words without the link.
// ponytail: substring search over the whole text (help.js); MiniSearch (MIT)
// once the help passes a few hundred pages or ranking starts to matter.
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, posix } from "node:path";
import { fileURLToPath } from "node:url";
import { Marked } from "marked";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..", "..");
const out = join(here, "..", "public", "help");
const t0 = Date.now();
const read = (p) => readFileSync(join(root, p), "utf8").replace(/\r\n/g, "\n");
const VERSION = read("VERSION").trim();
const GITHUB = `https://github.com/Eyad-3D/simstudio/blob/v${VERSION}/`;
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const cell = (s) => String(s ?? "").replace(/\|/g, "\\|").replace(/\n/g, " ");
const SECTIONS = ["Get started", "Tutorials", "How-to guides", "Examples", "Reference", "Theory",
  "Validation", "Known issues", "Release notes", "Data sources", "Glossary"];

// Pages for people who work on LightSim or write its files by program, and
// the README's quick start, which begins with building the installer.
const DEVELOPER = /^(reference\/(spec\/.*|api\.md|file-format\.md)|data-sources\.md|quick-start\.md)$/;

// What the repo's pages keep for developers: passages marked
// <!-- developers --> … <!-- /developers -->, roadmap ids, and the table
// columns that name roadmap items or tests.
const ROADMAP = "(?:AI|CON|DR|ENG|GUI|LRN|MOD|PLT|RES|STD|STU|UX|VAL)-\\d{2}";
const IDS = `${ROADMAP}(?:(?:,\\s+|\\s+and\\s+)${ROADMAP})*`;
const DEV_COLUMNS = ["Roadmap", "Test file", "Tested by", "Tests that fail when it is undone"];
function forUsers(md) {
  const text = md.replace(/^<!-- developers -->\n[\s\S]*?^<!-- \/developers -->\n/gm, "")
    .replace(/<!-- developers -->[\s\S]*?<!-- \/developers -->/g, "")
    // the stamp the tests hold to the release notes: not the installed app's version
    .replace(/, for version \d+\.\d+\.\d+(?=\.)/g, "")
    .replace(/ ?Last updated for version \d+\.\d+\.\d+\./g, "")
    // "(`backend/tests/x.py::name`)", "(`backend/tests/x.py`; …"
    .replace(/\s*\(`(?:backend\/tests|frontend\/(?:e2e|src))\/[^`]*`\)/g, "")
    .replace(/\(`(?:backend\/tests|frontend\/(?:e2e|src))\/[^`]*`; /g, "(")
    // "*Roadmap:* …", to the end of its paragraph or list item
    .replace(/[ \t]*\*Roadmap:\*[\s\S]*?(?=\n[ \t]*\n|\n[ \t]*[-*] |\n#|\n\||$)/g, "")
    // "(RES-14)", "(ENG-16, above)", "(**Calibrate lap**, VAL-38)", "(ENG-05; …"
    .replace(new RegExp(`\\s*\\((?:roadmap )?${IDS}\\)`, "g"), "")
    .replace(new RegExp(`\\((?:roadmap )?${IDS}, (above|below)\\)`, "g"), "($1)")
    .replace(new RegExp(`, ${IDS}(?=\\))`, "g"), "")
    .replace(new RegExp(`\\(${IDS}; `, "g"), "(")
    // "(JSON, [spec](…))": a "spec" link says nothing without its page
    .replace(/\s*\(\[spec\]\([^)]*\)\)|, \[spec\]\([^)]*\)/g, "");
  let drop = [];
  return text.split("\n").map((line, i, lines) => {
    if (!line.startsWith("|")) return (drop = []), line;
    const cells = line.split(/(?<!\\)\|/);
    if (/^\|[-| :]+\|$/.test(lines[i + 1] ?? "")) drop = cells.map((c, k) => (DEV_COLUMNS.includes(c.trim()) ? k : -1)).filter((k) => k >= 0);
    return cells.filter((_, k) => !drop.includes(k)).join("|");
  }).join("\n");
}

/** { sec, path: the page's .md path in the help, md, from: its source in the repo, ids } */
const pages = [];
const add = (sec, path, md, from = `docs/help/${path}`, ids = []) =>
  pages.push({ sec, path, md: DEVELOPER.test(path) ? md : forUsers(md), from, ids });

// A README section, from its heading to the next heading of the same or a
// higher level, with its headings moved up so that it becomes the page title.
const readme = read("README.md").split("\n");
function section(title) {
  let fenced = false;
  const level = (line) => (/^```/.test(line) ? ((fenced = !fenced), 0) : fenced ? 0 : /^(#+) /.exec(line)?.[1].length ?? 0);
  const start = readme.findIndex((l) => level(l) && l.replace(/^#+ /, "") === title);
  if (start < 0) throw new Error(`README.md has no section '${title}'`);
  const top = level(readme[start]);
  const body = [`# ${title}`];
  fenced = false;
  for (const line of readme.slice(start + 1)) {
    const h = level(line);
    if (h && h <= top) break;
    body.push(h ? "#".repeat(h - top + 1) + line.slice(h) : line);
  }
  return body.join("\n");
}

// ---- written for the help: docs/help/ -------------------------------------
const DIRS = { "": "Get started", tutorials: "Tutorials", lessons: "Tutorials", "how-to": "How-to guides", reference: "Reference",
  theory: "Theory" };
for (const [dir, sec] of Object.entries(DIRS)) {
  const d = join(root, "docs", "help", dir);
  if (!existsSync(d)) continue;
  // the index first, then the pages a newcomer reads first, then by name
  const rank = (f) => ["index.md", "first-run.md", "first-electric-car.md"].indexOf(f) >>> 0;
  for (const f of readdirSync(d).filter((f) => f.endsWith(".md")).sort((a, b) => rank(a) - rank(b) || a.localeCompare(b))) {
    const path = posix.join(dir, f);
    if (f !== "glossary.md") {
      add(sec, path, read(`docs/help/${path}`));
      continue;
    }
    // each term gets an anchor, for links straight to it: glossary.html#data-bus
    const ids = [];
    const md = read(`docs/help/${path}`).replace(/^\*\*(.+?)\*\*:/gm, (all, term) => {
      const id = term.split(",")[0].toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "-").replace(/^-|-$/g, "");
      ids.push(id);
      return `<span id="${id}"></span>${all}`;
    });
    add("Glossary", path, md, undefined, ids);
  }
}
add("Get started", "quick-start.md", section("Quick start"), "README.md");
add("Get started", "install.md", section("Install the desktop app"), "README.md");
add("Theory", "theory/solver.md", section("Solver"), "README.md");
add("Reference", "reference/file-format.md", section("Data model"), "README.md");
add("Reference", "reference/api.md", section("API"), "README.md");
// ---- the docs/ pages -------------------------------------------------------
for (const [sec, path, src] of [["Validation", "validation.md", "VALIDATION-STATUS.md"], ["Known issues", "known-limits.md", "KNOWN-LIMITS.md"],
  ["Release notes", "release-notes.md", "RELEASE-NOTES.md"], ["Data sources", "data-sources.md", "DATA-REGISTER.md"]])
  add(sec, path, read(`docs/${src}`), `docs/${src}`);
// what LightSim reads and writes (STD-34), and the file-format specification (AI-07)
add("Reference", "reference/formats.md", read("docs/FORMATS.md"), "docs/FORMATS.md");
for (const f of readdirSync(join(root, "docs", "spec")).filter((f) => f.endsWith(".md")).sort((a, b) => (b === "README.md") - (a === "README.md") || a.localeCompare(b)))
  add("Reference", `reference/spec/${f === "README.md" ? "index.md" : f}`, read(`docs/spec/${f}`), `docs/spec/${f}`);
// ---- generated: examples, components, drive cycles -------------------------
for (const f of readdirSync(join(root, "backend", "projects")).filter((f) => f.endsWith(".json")).sort()) {
  const p = JSON.parse(read(`backend/projects/${f}`));
  const text = (p.description ?? "").split("\n").map((l) => l.replace(/^• /, "- ")).join("\n").replace(/^(?!- )(.+)$/gm, "$1\n")
    .replace(/^(- .*)\n(?!- |\n)/gm, "$1\n\n"); // a plain line after a list is not part of its last item
  // a lesson page written for the example (LRN-16), or its card's text
  const own = `docs/help/examples/${p.id}.md`;
  const page = existsSync(join(root, own)) ? read(own).trimEnd() : `# ${p.name}\n\n${text}`;
  add("Examples", `examples/${p.id}.md`, `${page}\n\n## Open it\n\n` +
    // an acceleration test ends at its line and a lap case on its track, not at its duration
    `Its cases: ${p.cases.map((c) => `*${c.name}* (${c.kind === "lap" ? "lap mode" : c.kind === "acceleration"
      ? `acceleration test over ${c.endDistance} m` : `${c.duration.toLocaleString("en")} s`})`).join(", ")}.\n\n` +
    "Open it from the *Start* page, under *New from an example*, or with **Open** on the *Home* tab. " +
    "It opens as a copy, so change it freely; **Save** keeps your copy as a project of your own.\n",
  existsSync(join(root, own)) ? own : `backend/projects/${f}`);
}
const lib = JSON.parse(read("backend/app/library/components.json"));
// the parts whose engine side is still to come (the Map block) have pages too
lib.components = [...lib.components, ...(lib.awaitingEngine ?? [])];
for (const c of lib.components) {
  const ports = c.ports.map((p) => `| ${cell(p.name)} | ${p.direction} | ${p.kind} | ${cell(p.unitGroup)} (${cell(lib.unitGroups[p.unitGroup] ?? "-")}) |`);
  // the Meaning column shows once the catalogue explains a parameter (LRN-05)
  const texts = c.parameters.map((p) => [p.description, p.options && `One of: ${p.options.join(", ")}.`,
    p.typical && `Typical: ${p.typical}`, p.whereToFind && `Where to find it: ${p.whereToFind}`].filter(Boolean).join(" "));
  const meaning = texts.some(Boolean);
  const params = c.parameters.map((p, i) => {
    const def = p.type.startsWith("table") ? "a table" : p.type === "maps" ? "a table per output" : p.type === "code" ? "a script" : cell(p.default === "" ? "(none)" : p.default);
    return `| <span id="${p.key}"></span>${cell(p.label)} | ${cell(p.unit)} | ${def} |${meaning ? ` ${cell(texts[i])} |` : ""}`;
  });
  // how the part computes, written from the engine's code
  const how = `docs/help/components/${c.id}.md`;
  const hasHow = existsSync(join(root, how));
  add("Reference", `reference/components/${c.id}.md`,
    `# ${c.name}\n\n${c.description ?? ""}\n\nGroup in the library: ${c.category}. Id: \`${c.id}\`.\n\n` +
    (hasHow ? `${read(how).trimEnd()}\n\n` : "") +
    (ports.length ? `## Ports\n\n| Port | Direction | Kind | Quantity (unit) |\n|---|---|---|---|\n${ports.join("\n")}\n\n` : "") +
    (params.length ? `## Parameters\n\n| Parameter | Unit | Default |${meaning ? " Meaning |" : ""}\n|---|---|---|${meaning ? "---|" : ""}\n${params.join("\n")}\n` : ""),
    undefined, c.parameters.map((p) => p.key)); // links in `how` resolve from docs/help/reference/components/
}
add("Reference", "reference/components/index.md", "# Components\n\nEvery part in the library, by its group. Select a part on the diagram and press F1 to open its page.\n\n" +
  [...new Set(lib.components.map((c) => c.category))].map((cat) => `## ${cat}\n\n` + lib.components.filter((c) => c.category === cat)
    .map((c) => `- [${c.name}](${c.id}.md): ${cell((c.description ?? "").split(/(?<=\.) /)[0])}`).join("\n")).join("\n\n"));
const cycles = JSON.parse(read("backend/app/cycles/cycles.json")).cycles;
// duration, distance and top speed from the trace itself, as the app shows them
const traceFigures = (id) => {
  const rows = read(`backend/app/cycles/${id}.csv`).trim().split("\n").slice(1).map((l) => l.split(",").map(Number));
  const km = rows.slice(1).reduce((s, [t, v], i) => s + ((t - rows[i][0]) * (v + rows[i][1])) / 7200, 0);
  return { s: rows[rows.length - 1][0] - rows[0][0], km, vmax: Math.max(...rows.map((r) => r[1])), grade: rows[0].length > 2 };
};
add("Reference", "reference/drive-cycles.md", "# Drive cycles\n\nThe standard cycles LightSim includes. Pick one in a Driving Task's " +
  "**Drive Cycle** field ([how](../how-to/pick-a-drive-cycle.md)); a Road Profile's **Grade From Cycle** takes the road grade of a cycle that has one. " +
  "Each cycle comes from an official text whose terms allow LightSim to ship it, or from a permissive copy checked against one. " +
  "\n\n" +
  "| Cycle | Id | Region | Duration | Distance | Top speed | Phases | Source |\n|---|---|---|---|---|---|---|---|\n" + Object.entries(cycles).map(([id, c]) => {
    const f = traceFigures(id);
    return `| ${c.name}${f.grade ? " (with grade)" : ""} | \`${id}\` | ${c.region} | ${f.s.toLocaleString("en")} s | ${f.km.toFixed(2)} km | ${f.vmax.toFixed(1)} km/h | ${c.phases.map((p) => p[0]).join(", ") || "none"} | ${cell(c.source)} |`;
  }).join("\n") + "\n");

// ---- anchors: heading ids as GitHub makes them, so links match the repo ----
const slugger = () => {
  const seen = new Map();
  return (text) => {
    const s = text.toLowerCase().replace(/<[^>]+>/g, "").replace(/[^\p{L}\p{N}\s_-]/gu, "").trim().replace(/\s/g, "-");
    const n = seen.get(s) ?? 0;
    seen.set(s, n + 1);
    return n ? `${s}-${n}` : s;
  };
};
const marked = new Marked({ gfm: true });
const byPath = new Map(pages.map((p) => [p.path, p]));
const bySource = new Map(pages.filter((p) => p.from !== "README.md").map((p) => [p.from, p.path]));
for (const p of pages) {
  const slug = slugger();
  p.anchors = new Set(p.ids);
  marked.walkTokens(marked.lexer(p.md), (t) => t.type === "heading" && p.anchors.add(slug(t.text)));
}

// ---- links: pages and headings in the help; other repo files on GitHub ----
const broken = [];
const images = new Map();
let page;
function resolve(tok) {
  if (/^[a-z][a-z\d+.-]*:/i.test(tok.href)) return;
  const [target, frag] = tok.href.split("#");
  const abs = target ? posix.normalize(posix.join(posix.dirname(page.from), target)) : page.from;
  let to = abs === page.from ? page.path : bySource.get(abs);
  // a README heading that one of its sections' pages holds
  if (abs === "README.md") to = pages.find((q) => q.from === "README.md" && q.anchors.has(frag))?.path;
  if (tok.type === "image" && existsSync(join(root, abs))) {
    images.set(`images/${posix.basename(abs)}`, abs);
    tok.href = posix.relative(posix.dirname(page.path), `images/${posix.basename(abs)}`);
  } else if (to && (!frag || byPath.get(to).anchors.has(frag)) && DEVELOPER.test(to) && !DEVELOPER.test(page.path)) {
    tok.href = ""; // a developer page: the link's words stay (renderer below)
  } else if (to && (!frag || byPath.get(to).anchors.has(frag))) {
    tok.href = (to === page.path && frag ? "" : posix.relative(posix.dirname(page.path), to).replace(/\.md$/, ".html")) + (frag ? `#${frag}` : "");
  } else if (!to && existsSync(join(root, abs)) && !abs.startsWith("..")) {
    tok.href = GITHUB + abs + (frag ? `#${frag}` : "");
  } else broken.push(`${page.from} → ${tok.href}`);
}
let slug;
marked.use({
  walkTokens: (tok) => (tok.type === "link" || tok.type === "image") && resolve(tok),
  renderer: { link({ href, tokens }) { return href ? false : this.parser.parseInline(tokens); },
    heading({ tokens, depth, text }) { return `<h${depth} id="${slug(text)}">${this.parser.parseInline(tokens)}</h${depth}>\n`; } },
});

// ---- render ----------------------------------------------------------------
rmSync(out, { recursive: true, force: true });
const title = (md) => /^# (.+)$/m.exec(md)?.[1] ?? "Untitled";
const inNav = (p) => !DEVELOPER.test(p.path) && (!p.path.startsWith("reference/components/") || p.path.endsWith("index.md"));
const used = SECTIONS.filter((s) => pages.some((p) => p.sec === s && inNav(p)));
const index = [];
for (page of pages) {
  slug = slugger();
  const h1 = slug(title(page.md));
  const body = marked.parse(page.md.replace(/^# .+\n/, ""));
  const up = "../".repeat(page.path.split("/").length - 1);
  const nav = used.map((sec) => `<h2>${sec}</h2><ul>${pages.filter((q) => q.sec === sec && inNav(q)).map((q) =>
    `<li><a href="${up}${q.path.replace(/\.md$/, ".html")}"${q === page ? ' aria-current="page"' : ""}>${esc(title(q.md))}</a></li>`).join("")}</ul>`).join("");
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title(page.md))} · LightSim ${VERSION} help</title><link rel="stylesheet" href="${up}help.css"><script src="${up}theme.js"></script></head><body>
<a class="skip" href="#main">Skip to the page</a>
<nav aria-label="Help pages"><p class="brand"><a href="${up}index.html">LightSim ${VERSION} help</a></p>
<div role="search"><label for="q">Search the help</label><input id="q" type="search" autocomplete="off"><ul id="hits" aria-live="polite"></ul></div>
<details id="toc" open><summary>All help pages</summary>${nav}</details></nav>
<main id="main"><h1 id="${h1}">${esc(title(page.md))}</h1>
${body}</main>
<footer>LightSim ${VERSION}</footer><script src="${up}search-index.js"></script><script src="${up}help.js"></script></body></html>
`;
  const file = join(out, page.path.replace(/\.md$/, ".html"));
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, html);
  writeFileSync(join(out, page.path), page.md);
  if (!DEVELOPER.test(page.path))
    index.push({ u: page.path.replace(/\.md$/, ".html"), t: title(page.md), s: page.sec, x: body.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim() });
}
if (broken.length) throw new Error(`Broken links in the help:\n${broken.join("\n")}`);
mkdirSync(join(out, "images"), { recursive: true });
for (const [to, from] of images) copyFileSync(join(root, from), join(out, to));
writeFileSync(join(out, "search-index.js"), `window.HELP_INDEX=${JSON.stringify(index)};\n`);
// the Results summary's hover texts (LRN-10): each row of the Results
// reference as a pattern (*part* and the like match any name, *N* a number)
// and its definition's first sentence, with the row's anchor-free page
const terms = [...read("docs/help/reference/results.md").matchAll(/^\| \*\*(.+?)\*\* \| [^|]* \| (.+?) \|$/gm)].map(([, name, text]) => ({
  pattern: "^" + name.replace(/[.+?^${}()[\]\\|]/g, "\\$&").replace(/\*N\*/g, "[\\d.]+").replace(/\*(?:part|what|axis)\*/g, ".+") + "$",
  text: text.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1").replace(/[*]/g, "").split(/(?<=\.) /)[0].replace(/\.?$/, "."),
}));
if (terms.length < 30) throw new Error(`docs/help/reference/results.md: only ${terms.length} summary rows found`);
writeFileSync(join(out, "summary-terms.json"), JSON.stringify(terms));
for (const f of ["help.js", "help.css", "theme.js"]) copyFileSync(join(here, "help-assets", f), join(out, f));
console.log(`help: ${pages.length} pages in ${used.length} sections, LightSim ${VERSION}, ${Date.now() - t0} ms → ${out}`);
