"""The help never goes stale (LRN-12).

docs/help/checks.json lists the numbers and messages the help quotes, each
with the run or model state that produces it. These tests build those
models, run them, and fail when a quoted number or message no longer
matches the app, when a tutorial's *Check:* or an exercise's *Answer:*
quotes nothing that is checked, when a Script recipe stops doing what its
page says, or when a fact the README states about the code (the files in
its architecture tree, its API routes, the drive cycles, the examples) is
no longer true. The validation page's reference-suite figures and dates, and
every place that says how far LightSim is validated, are checked against
the suite's own runs (backend/validation/).

To change a page's numbers, change the page and its entry in checks.json
together; the failure message prints the value the app gives now.
"""
from __future__ import annotations

import argparse
import copy
import datetime
import importlib.util
import json
import math
import os
import re
import typing
from functools import lru_cache
from pathlib import Path

import pytest
from helpers import conn, dbc, el

from app import cycles
from app.library import load_library
from app.schemas import Project, SimCase, SystemNode
from app.solver import simulate
from app.solver.scripting import compile_script, run_script
from app.storage import load_example
from app.validation import validate_project
from validation import suite

ROOT = Path(__file__).resolve().parents[2]
HELP = ROOT / "docs" / "help"
CHECKS = json.loads((HELP / "checks.json").read_text(encoding="utf-8"))


def _text(page: str) -> str:
    """A help page's text with its line breaks and runs of spaces as one space."""
    path = ROOT / page if page.startswith(("README", "docs/")) else HELP / page
    return re.sub(r"\s+", " ", path.read_text(encoding="utf-8"))


# ---- the models the pages build or open -------------------------------------
def _build(name: str, upto: str) -> Project:
    """Model `name` from checks.json after its steps up to and including
    `upto`, as the tutorial builds it in the app: parts with the library's
    defaults, then wires, signals and values step by step."""
    spec = CHECKS["models"][name]
    ids = {label: f"e{i}" for i, (label, _) in enumerate(spec["parts"])}
    elements = {label: el(ids[label], def_id, label) for label, def_id in spec["parts"]}
    wires, signals, case = [], [], {"duration": 600.0, "timeStep": 1.0}
    for step, change in spec["steps"].items():
        for a, ap, b, bp in change.get("wires", []):
            wires.append(conn(len(wires) + 1, ids[a], ap, ids[b], bp))
        for a, ap, b, bp in change.get("signals", []):
            signals.append(dbc(len(signals) + 1, ids[a], ap, ids[b], bp))
        for label, values in change.get("set", {}).items():
            elements[label].parameterOverrides.update(values)
        case.update(change.get("case", {}))
        if step == upto:
            break
    else:
        raise KeyError(f"model {name} has no step {upto}")
    return Project(id=name, name=name, systems=[SystemNode(
        id="root", name=name, parentId=None, elements=list(elements.values()), connections=wires)],
        dataBusConnections=signals, cases=[SimCase(id="case-1", name="Case 1", **case)])


def _model(spec: dict) -> tuple[Project, str]:
    """A run's model and case id: an example (with its case's values and
    parts' values changed) or a built model at one of its steps."""
    if "example" in spec:
        project = copy.deepcopy(load_example(spec["example"]))
        case = next(c for c in project.cases if c.id == spec["case"])
        for key, value in spec.get("caseSet", {}).items():
            setattr(case, key, value)
        by_label = {e.label: e for s in project.systems for e in s.elements}
        for label, values in spec.get("set", {}).items():
            by_label[label].parameterOverrides.update(values)
            # a value the case overrides would hide the part's own
            for key in values:
                case.parameterOverrides.get(by_label[label].id, {}).pop(key, None)
        return project, case.id
    name, step = spec["model"].split("@")
    return _build(name, step), "case-1"


@lru_cache(maxsize=None)
def _run_on(name: str, engine: str | None):
    project, case_id = _model(CHECKS["runs"][name])
    return simulate(project, case_id)


def _run(name: str):
    """A run of checks.json, once per engine (a fact of a feature the new
    engine does not run yet reads today's: NOT_PORTED)."""
    return _run_on(name, os.environ.get("LIGHTSIM_ENGINE"))


@lru_cache(maxsize=None)
def _checks(state: str):
    """The Data Checks of a built model at a step: "first-car@wired"."""
    name, step = state.split("@")
    return validate_project(_build(name, step))


def v(run: str, label: str) -> float:
    """A summary value of a run, by its label."""
    for row in _run(run).summary:
        if row.label == label:
            return row.value
    raise KeyError(f"run {run} has no summary row {label!r}: "
                   f"{[r.label for r in _run(run).summary]}")


def status(run: str) -> str:
    return _run(run).status


def message(run: str, text: str) -> bool:
    """Whether a run's messages include `text`."""
    return any(text in m.text for m in _run(run).messages)


def check(state: str, text: str, level: str | None = None) -> bool:
    """Whether the Data Checks of a model state include `text`."""
    return any(text in c.text and (level is None or c.level == level) for c in _checks(state))


def clear(state: str) -> bool:
    """Whether a model state has no Data Check warning or error."""
    return not [c.text for c in _checks(state) if c.level != "info"]


def count(state: str, level: str) -> int:
    return sum(c.level == level for c in _checks(state))


def rises(run: str, channel: str) -> int:
    """How often a run's 0/1 channel turns on: an engine's starts."""
    series = next(c for c in _run(run).channels if c.label == channel).timeSeries
    values = [p["value"] or 0.0 for p in series]
    return sum(a < 0.5 <= b for a, b in zip(values, values[1:]))


def cycle_phase(cycle: str, i: int) -> tuple:
    """A drive cycle's phase: (name, start s, end s)."""
    return tuple(cycles.info(cycle)["phases"][i])


def cycle_top(cycle: str, i: int) -> float:
    """The top speed in a drive cycle's phase, km/h."""
    _, a, b = cycles.info(cycle)["phases"][i]
    return max(v for t, v in cycles.trace(cycle) if a <= t <= b)


FUNCTIONS = {"v": v, "status": status, "message": message, "check": check, "clear": clear,
             "count": count, "rises": rises, "cycle_phase": cycle_phase, "cycle_top": cycle_top,
             "abs": abs, "round": round, "tuple": tuple, "__builtins__": {}}


def _fact_id(fact: dict) -> str:
    return f"{fact['page']}: {fact['text']}"


# the features the new engine does not run yet: a fact read from such a run
# runs today's engine, the oracle for the port (none now: lap cases and the
# Formula Student lap events run on the new engine)
NOT_PORTED = ()


def _not_ported(fact: dict) -> str | None:
    from app.solver import new_engine
    for name in re.findall(r"'([\w-]+)'", fact["expr"]):
        if name in CHECKS["runs"]:
            why = new_engine.unsupported(*_model(CHECKS["runs"][name]))
            if why is not None and why.code in NOT_PORTED:
                return why.code
    return None


def _facts():
    for fact in CHECKS["facts"]:
        code = _not_ported(fact)
        yield (pytest.param(fact, marks=pytest.mark.todays_engine(
            f"(i) read from a run the new engine refuses ({code}): not ported yet, today's engine is the oracle"))
            if code else fact)


@pytest.mark.parametrize("fact", list(_facts()), ids=_fact_id)
def test_the_help_quotes_what_the_app_gives(fact):
    """Each fact's text is on its page, and its expression gives that text
    (formatted with the fact's format) or is true (a band, a message)."""
    assert fact["text"] in _text(fact["page"]), f"{fact['page']} no longer says {fact['text']!r}"
    got = eval(fact["expr"], dict(FUNCTIONS))  # noqa: S307 - our own file
    if "format" in fact:
        if isinstance(got, tuple):  # a value the format does not show is never checked
            parts = {int(i) for i in re.findall(r"\{0\[(\d+)\]", fact["format"])}
            assert parts == set(range(len(got))), (
                f"{fact['page']}: {fact['text']!r} shows parts {sorted(parts)} of the "
                f"{len(got)} its expression gives ({fact['expr']})")
        shown = fact["format"].format(got)
        assert shown in fact["text"], (
            f"{fact['page']} says {fact['text']!r}; the app gives {shown!r} ({fact['expr']})")
    else:
        assert got is True, f"{fact['page']}: {fact['text']!r} — {fact['expr']} is {got!r}"


# ---- every check and answer a page gives is a checked fact ------------------
MARKED = re.compile(r"\*\*(Check|Answer):\*\*(.*?)(?=\n\n|\n#|\Z)", re.S)


def _marked_pages():
    for path in sorted(HELP.rglob("*.md")):
        text = path.read_text(encoding="utf-8")
        if MARKED.search(text):
            yield path.relative_to(HELP).as_posix()


@pytest.mark.parametrize("page", list(_marked_pages()))
def test_every_check_and_answer_is_tested(page):
    facts = [f["text"] for f in CHECKS["facts"] if f["page"] == page]
    unchecked = []
    for kind, body in MARKED.findall((HELP / page).read_text(encoding="utf-8")):
        flat = re.sub(r"\s+", " ", body)
        if not any(text in flat for text in facts):
            unchecked.append(f"{kind}: {flat.strip()[:80]}")
    assert not unchecked, f"{page}: no checks.json fact for " + "; ".join(unchecked)


def test_the_tutorials_and_lessons_have_checks():
    """A tutorial or lesson gives the reader a check after its steps."""
    pages = [p.relative_to(HELP).as_posix() for p in sorted((HELP / "tutorials").glob("*.md"))]
    pages += [p.relative_to(HELP).as_posix() for p in sorted((HELP / "lessons").glob("*.md"))]
    assert pages
    missing = [p for p in pages if "**Check:**" not in (HELP / p).read_text(encoding="utf-8")]
    assert not missing, f"tutorials with no **Check:**: {missing}"


def test_every_example_has_a_lesson_page_with_exercises():
    """LRN-16: each example has a page with at least two exercises, whose
    answers the facts above check."""
    for f in sorted((ROOT / "backend" / "projects").glob("*.json")):
        pid = json.loads(f.read_text(encoding="utf-8"))["id"]
        page = HELP / "examples" / f"{pid}.md"
        assert page.exists(), f"example {pid} has no page docs/help/examples/{pid}.md"
        assert page.read_text(encoding="utf-8").count("**Answer:**") >= 2, f"{pid}: fewer than 2 exercises"


# ---- the Script cookbook (LRN-15) -------------------------------------------
COOKBOOK = HELP / "reference" / "script-cookbook.md"
RECIPE = re.compile(r"^## (.+?)\n(.*?)```python\n(.*?)```", re.S | re.M)


def _recipes() -> dict[str, str]:
    return {title: code for title, _, code in RECIPE.findall(COOKBOOK.read_text(encoding="utf-8"))}


def test_every_recipe_is_tested():
    assert len(_recipes()) >= 8
    assert set(_recipes()) == set(CHECKS["recipes"]), "recipes and their tests differ"


@pytest.mark.parametrize("title", sorted(CHECKS["recipes"]))
def test_recipe_does_what_its_page_says(title):
    """Each recipe compiles under the Script rules and, called step by step
    as the solver calls it, gives the outputs its test lists."""
    fn = compile_script(_recipes()[title], title)
    state: dict = {}
    for i, call in enumerate(CHECKS["recipes"][title]):
        for _ in range(call.get("repeat", 1)):
            out = run_script(fn, title, call.get("t", 0.0), call.get("dt", 0.01), call["inputs"],
                             state, {})
        for key, want in call["expect"].items():
            assert key in out, f"{title}, call {i + 1}: no output {key!r} in {out}"
            assert out[key] == pytest.approx(want, abs=1e-6), f"{title}, call {i + 1}: {key}"


# ---- what the README says about the code ------------------------------------
README = (ROOT / "README.md").read_text(encoding="utf-8")


def test_the_readme_architecture_tree_names_files_that_exist():
    tree = README.split("## Architecture", 1)[1].split("```", 2)[1]
    missing, base = [], None
    for line in tree.splitlines():
        top = re.match(r"^(frontend|backend|desktop)/", line)
        if top:
            base = top.group(1)
            continue
        m = re.search(r"[├└]─ ((?:app/|src/|scripts/)?[\w./-]+\.(?:py|json|js|mjs|html|spec|yml))", line)
        if m and base:
            name = m.group(1)
            # the solver's modules are listed under app/solver/ by their file name
            candidates = [ROOT / base / name, ROOT / base / "app" / "solver" / name]
            if not any(c.exists() for c in candidates):
                missing.append(f"{base}/{name}")
    assert not missing, f"README's architecture tree names files that do not exist: {missing}"


def test_the_readme_api_table_matches_the_routes():
    from app.main import app

    def norm(path: str) -> str:  # /api/projects/{id} and /api/projects/{project_id}
        return re.sub(r"\{[^}]*\}", "{}", path)

    def paths(routes, prefix=""):
        # FastAPI 0.141 keeps an included router as one entry in app.routes
        # (holding the router and the prefix it was included with) instead of
        # copying its routes in, so look inside those too.
        for r in routes:
            router = getattr(r, "original_router", None)
            if router is not None:
                yield from paths(router.routes, prefix + getattr(r.include_context, "prefix", ""))
            elif hasattr(r, "path"):
                yield prefix + r.path

    routes = {norm(p) for p in paths(app.routes) if p.startswith("/api")}
    listed = set()
    for row in README.split("### API", 1)[1].split("\n## ", 1)[0].splitlines():
        for path in re.findall(r"`(?:[A-Z/]+ )+(/api/[^`]*)`", row):
            listed.add(norm(path))
    missing = sorted(p for p in listed if p not in routes)
    assert listed and not missing, f"README lists API routes the engine does not have: {missing}"


def test_the_readme_names_the_bundled_cycles_and_examples():
    cycles = json.loads((ROOT / "backend" / "app" / "cycles" / "cycles.json").read_text(encoding="utf-8"))
    assert f"one of {len(cycles['cycles'])} standard drive cycles" in README, "README's cycle count needs updating"
    for word in ("WLTC", "NEDC", "UDDS", "HWFET", "US06", "WMTC"):
        assert word in README
    files = sorted(f.name for f in (ROOT / "backend" / "projects").glob("*.json"))
    line = next(line for line in README.splitlines() if "example projects (" in line)
    assert all(f in line for f in files), f"README's tree lists {line.strip()}, the folder has {files}"


def test_the_glossary_has_the_words_the_results_use():
    """LRN-10: every summary row and every glossary term has a definition."""
    glossary = (HELP / "glossary.md").read_text(encoding="utf-8")
    terms = re.findall(r"^\*\*(.+?)\*\*:", glossary, re.M)
    assert len(terms) >= 60, f"the glossary has {len(terms)} terms"
    assert len(terms) == len(set(terms)), "a glossary term is defined twice"


def test_every_summary_row_is_defined():
    """LRN-10: each summary row the examples' runs give has a row in the
    Results reference (a part's name stands as *part*, a number as *N*)."""
    page = (HELP / "reference" / "results.md").read_text(encoding="utf-8")
    patterns = []
    for name in re.findall(r"^\| \*\*(.+?)\*\* \|", page, re.M):
        rx = re.escape(name).replace(r"\*part\*", ".+").replace(r"\*N\*", r"[\d.]+")
        rx = rx.replace(r"\*what\*", ".+").replace(r"\*axis\*", ".+").replace(r"\*limit\*", ".+")
        patterns.append(re.compile(f"^{rx}$"))
    assert patterns
    rows = {r.label for run in CHECKS["runs"] for r in _run(run).summary}
    undefined = sorted(r for r in rows if not any(p.match(r) for p in patterns))
    assert not undefined, f"summary rows with no definition in reference/results.md: {undefined}"


def test_every_component_is_in_the_library_page_count():
    """The help's front page and README do not quote a part count that drifted."""
    n = len(load_library())
    for text in (README, (HELP / "index.md").read_text(encoding="utf-8")):
        for said in re.findall(r"\b(\d+) (?:parts|components) in the library", text):
            assert int(said) == n, f"a page says {said} parts in the library; there are {n}"


# ---- what the validation page says about the reference suite ------------------
VALIDATION = ROOT / "docs" / "VALIDATION-STATUS.md"
MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August",
          "September", "October", "November", "December"]
MINUS = "\u2212"
NUMBERS = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"]
CYCLES = ("udds", "hwfet")
SUITE_CASES = suite.load_cases()


def _measured():
    """The suite's eight runs, in the order of the page's table: (case, cycle, result)."""
    return [(c, cyc, suite.measured(c["id"], cyc)) for c in SUITE_CASES for cyc in CYCLES]


def _gap_text(gap: float) -> str:
    """A gap as the page writes it: +5.0 %, a true minus for -1.4 %, 0.0 %."""
    shown = f"{abs(gap):.1f}"
    sign = "+" if gap > 0 else MINUS
    return "0.0 %" if shown == "0.0" else f"{sign}{shown} %"


def _span(values, digits: int) -> str:
    """The smallest and largest of `values`, as the page writes a range."""
    lo, hi = (f"{f(values):.{digits}f}" for f in (min, max))
    return lo if lo == hi else f"{lo}-{hi}"


def _page_date(text: str) -> datetime.date:
    m = re.fullmatch(r"(\d{1,2}) (\w+) (\d{4})", text.strip())
    assert m and m.group(2) in MONTHS, f"not a date written as '20 October 2026': {text!r}"
    return datetime.date(int(m.group(3)), MONTHS.index(m.group(2)) + 1, int(m.group(1)))


def _whole_percent_within() -> int:
    """How far the reference suite's worst figure is from EPA's, rounded up
    to a whole percent: the "within 8 %" the README, the About box and the
    AI texts say."""
    return math.ceil(max(abs(r.gap_pct) for _, _, r in _measured()))


def test_the_validation_pages_table_is_what_the_suite_measures():
    """Each row of the page's table (EPA's figure, LightSim's, the gap, EPA's
    repeat tests) is what the reference suite gives, to the digits shown."""
    text = VALIDATION.read_text(encoding="utf-8")
    table = text.split("Measured on ", 1)[1].split("Mean of the gaps", 1)[0]
    rows = [[c.strip() for c in line.strip().strip("|").split("|")]
            for line in table.splitlines() if line.startswith("| ") and not line.startswith(("| Car", "|---"))]
    runs = _measured()
    assert len(rows) == len(runs) == 8, f"the page has {len(rows)} rows, the suite {len(runs)} runs"
    car = ""
    for row, (case, cyc, r) in zip(rows, runs):
        car = row[0] or car
        assert case["name"].startswith(car), f"{row}: the suite's car is {case['name']!r}"
        assert row[1] == cyc.upper(), row
        repeats = [suite.mpge_to_wh_per_km(mpge) for _, mpge in case["target"]["repeat_tests"][cyc]]
        want = [f"{r.target:.1f}", f"{r.wh_per_km:.1f}", _gap_text(r.gap_pct)]
        assert row[2:5] == want, f"{case['name']} {cyc.upper()}: the page says {row[2:5]}, the suite gives {want}"
        if len(repeats) == 1:
            assert row[5] == "one test", row
        else:
            apart = 100 * (max(repeats) - min(repeats)) / min(repeats)
            assert row[5].startswith(f"{min(repeats):.1f}-{max(repeats):.1f}"), (row, repeats)
            if "apart" in row[5]:
                assert f"({round(apart)} % apart)" in row[5], (row, apart)


def test_the_validation_pages_summary_lines_agree_with_its_table():
    """The one-line summary, the one claim the page lets others quote, the
    mean and the largest gap, the tolerance and the figures the suite also
    checks (coast-down, a tighter tolerance, the exact answers) are what the
    suite measures."""
    text = re.sub(r"\s+", " ", VALIDATION.read_text(encoding="utf-8"))
    gaps = [abs(r.gap_pct) for _, _, r in _measured()]
    mean, largest = f"{sum(gaps) / len(gaps):.1f}", f"{max(gaps):.1f}"
    cars = len(SUITE_CASES)
    one_line = (f"the energy {NUMBERS[cars]} production electric cars use on EPA's city and highway "
                f"test cycles has been compared with EPA's official results, blind (no input tuned "
                f"to them): LightSim is within {_whole_percent_within()} % on all {NUMBERS[len(gaps)]} "
                f"figures (the largest gap is {largest} %, the mean {mean} %)")
    assert one_line in text, f"the page's one line is not: {one_line}"
    # the one claim the page lets others quote, in the form it gives it
    years = {c["name"].split()[0] for c in SUITE_CASES}
    assert len(years) == 1
    assert all(c["target"]["what"].startswith("EPA unadjusted energy at the wall") for c in SUITE_CASES)
    claim = (f"*\"LightSim reproduces the EPA unadjusted city (UDDS) and highway (HWFET) energy at the "
             f"wall of {cars} production electric cars of model year {years.pop()} within "
             f"{_whole_percent_within()} % (the largest gap {largest} %, the mean {mean} %), blind: no "
             f"input tuned to those results\"*")
    assert claim in text, f"the claim the page lets others quote is not: {claim}"
    tolerance = {c["tolerance_pct"] for c in SUITE_CASES}
    assert len(tolerance) == 1
    assert (f"Mean of the gaps' sizes {mean} %, largest {largest} %, against a tolerance of "
            f"{tolerance.pop():g} % (blind)") in text
    assert all(c["mode"] == "blind" for c in SUITE_CASES)

    coast = _span([suite.measured_coastdown(c["id"])["worst_pct"] for c in SUITE_CASES], 2)
    # (the largest change only: they are about 1e-4 %, so a range would sit on a rounding edge)
    tighter = f"up to {max(abs(suite.measured_tolerance(c['id'])['change_pct']) for c in SUITE_CASES):.4f}"
    exact = [suite.measured_exact(e["id"]) for e in suite.EXACT["cases"]]
    rows = {
        "A virtual coast-down from 130 km/h gives back EPA's road load, 20-120 km/h":
            (suite.RULES["coastdown_pct"], coast),
        "A tenth of the solver's relative tolerance (1e-6 to 1e-7) moves the city energy":
            (suite.RULES["tolerance_check_pct"], tighter),
        f"Exact-answer tier: {NUMBERS[len(exact)]} coast-downs with closed-form answers":
            (suite.EXACT["tolerance_pct"], _span([abs(e["gap_pct"]) for e in exact], 3)),
    }
    for what, (tol, got) in rows.items():
        assert f"| {what} | {tol:g} % | {got} % |" in text, f"{what}: the suite gives {got} % (tolerance {tol:g} %)"


def test_what_the_validation_page_says_about_the_suites_cars_is_true():
    text = re.sub(r"\s+", " ", VALIDATION.read_text(encoding="utf-8"))
    runs = _measured()
    # "The highway figures are higher than EPA's for three cars of four."
    higher = sum(r.gap_pct > 0 for _, cyc, r in runs if cyc == "hwfet")
    assert f"higher than EPA's for {NUMBERS[higher]} cars of {NUMBERS[len(SUITE_CASES)]}" in text
    # "EPA's own repeat tests of one car differ by up to 6 % (the Bolt EUV's city tests)."
    spreads = {}
    for case in SUITE_CASES:
        for cyc in CYCLES:
            v = [suite.mpge_to_wh_per_km(m) for _, m in case["target"]["repeat_tests"][cyc]]
            spreads[(case["name"], cyc)] = 100 * (max(v) - min(v)) / min(v)
    (worst_car, worst_cycle), worst = max(spreads.items(), key=lambda kv: kv[1])
    assert f"differ by up to {round(worst)} % (the Bolt EUV's city tests)" in text
    assert "Bolt EUV" in worst_car and worst_cycle == "udds"
    # the Model 3's motor power is EPA's rated 257 hp (192 kW)
    model3 = next(c for c in SUITE_CASES if "model3" in c["id"])
    assert f"EPA's rated {model3['epa']['rated_hp']} hp ({round(model3['epa']['rated_hp'] * suite.HP_KW)} kW)" in text
    assert f"(case version {model3['version']}, suite {suite.SUITE['version']}, " in text
    assert "a charger efficiency of 0.86" in text and suite.RULES["wall_energy"].count("0.86") == 1


def test_the_validation_pages_dates_agree_with_each_other_and_with_the_suite():
    """The date the figures were measured is one date; it is not before the
    suite's own version, nor after the day the tests run."""
    text = VALIDATION.read_text(encoding="utf-8")
    head = re.sub(r"\s+", " ", text.split("**In one line:**", 1)[0])
    said = re.search(r"Reference-suite figures measured on (\d+ \w+ \d{4}), for version ([\d.]+)\.", head)
    assert said, "the page's first lines no longer say when the figures were measured"
    table = re.search(r"Measured on (\d+ \w+ \d{4}), with reference suite ([\d.]+):", text)
    assert table, "the table no longer says when it was measured"
    assert said.group(1) == table.group(1), "the page gives two dates for one measurement"
    measured = _page_date(table.group(1))
    assert table.group(2) == suite.SUITE["version"], "the table is for another suite version"
    assert measured >= datetime.date.fromisoformat(suite.SUITE["version_date"]), (
        "figures dated before the suite version that made them")
    assert measured <= datetime.date.today(), "figures dated in the future"
    # the version the page is for is the one the release notes are writing
    notes = (ROOT / "docs" / "RELEASE-NOTES.md").read_text(encoding="utf-8")
    assert said.group(2) == re.search(r"^## (\d+\.\d+\.\d+)", notes, re.M).group(1)


# ---- every place that says how far LightSim is validated ----------------------
def _joined(js: str) -> str:
    """JavaScript text with its "a" + "b" string pieces joined, line breaks as spaces."""
    return re.sub(r"\s+", " ", re.sub(r'"\s*\+\s*"', "", js))


def test_everything_that_says_how_far_lightsim_is_validated_gives_the_suites_figure():
    """The README, the About box, the validation page, the text the AI tools
    send and the AI skills say the same: the energy of four electric cars on
    EPA's two cycles, within the percent the suite measures. The false blanket
    claim (nothing is validated) is nowhere."""
    from app.ai import mcp_server, overview

    within = f"within {_whole_percent_within()} %"
    readme = re.sub(r"\s+", " ", re.sub(r"^> ?", "", README, flags=re.M))
    assert (f"only the energy use of four electric cars on EPA's two test cycles has been compared "
            f"with official results ({within}, with no tuning)") in readme
    about = _joined((ROOT / "desktop" / "src" / "about.js").read_text(encoding="utf-8"))
    assert f"only the energy use of four electric cars on EPA's two test cycles has been compared " \
           f"with official results ({within}, with no tuning; nothing else is validated)" in about
    note = overview.VALIDATION_NOTE
    assert note.startswith("Only the energy use of four electric cars on EPA's two test cycles has "
                           f"been compared with official results ({within}, with no tuning);")
    assert note in mcp_server.INSTRUCTIONS
    assert note in overview.model_overview(load_example("bev-car"))
    spec = importlib.util.spec_from_file_location("build_mcpb", ROOT / "scripts" / "mcp" / "build-mcpb.py")
    builder = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(builder)
    assert note in builder.manifest("0.0.0")["long_description"]
    skill = _joined((ROOT / "backend" / "app" / "ai" / "skills" / "lightsim-what-it-cannot-do"
                     / "SKILL.md").read_text(encoding="utf-8"))
    assert f"Only one thing in LightSim has been validated against measurements: the energy four " \
           f"production electric cars use on EPA's city and highway test cycles, {within} with no tuning." in skill

    # the 0.3.0 release notes quote the suite too
    gaps = [abs(r.gap_pct) for _, _, r in _measured()]
    coast = max(suite.measured_coastdown(c["id"])["worst_pct"] for c in SUITE_CASES)
    exact = max(abs(suite.measured_exact(e["id"])["gap_pct"]) for e in suite.EXACT["cases"])
    notes = re.sub(r"\s+", " ", (ROOT / "docs" / "RELEASE-NOTES.md").read_text(encoding="utf-8"))
    assert (f"Their energy at the wall is {within} of EPA's unadjusted figures on all {NUMBERS[len(gaps)]} "
            f"({sum(gaps) / len(gaps):.1f} % on average); a virtual coast-down gives back EPA's road load "
            f"within {coast:.2f} %, and an exact-answer tier of {NUMBERS[len(suite.EXACT['cases'])]} "
            f"coast-downs is within {exact:.3f} %.") in notes

    blanket = re.compile(r"\bnothing (is|in lightsim has been) validated|nothing in lightsim has been validated",
                         re.I)
    scanned = [ROOT / "README.md", ROOT / "desktop" / "src" / "about.js", ROOT / "desktop" / "src" / "main.js",
               ROOT / "scripts" / "mcp" / "build-mcpb.py"]
    scanned += sorted((ROOT / "docs").glob("*.md")) + sorted((ROOT / "docs" / "help").rglob("*.md"))
    scanned += sorted((ROOT / "backend" / "app" / "ai").rglob("*.md")) + sorted((ROOT / "backend" / "app" / "ai").rglob("*.py"))
    scanned += [p for p in sorted((ROOT / "frontend" / "src").rglob("*.ts*")) if ".test." not in p.name]
    found = [p.relative_to(ROOT).as_posix() for p in scanned
             if blanket.search(re.sub(r"\s+", " ", p.read_text(encoding="utf-8")))]
    assert not found, f"these still say that nothing is validated: {found}"


# ---- the install steps ----------------------------------------------------------
WORKFLOW = (ROOT / ".github" / "workflows" / "desktop-build.yml").read_text(encoding="utf-8")
BUILDER = (ROOT / "desktop" / "electron-builder.yml").read_text(encoding="utf-8").replace("\r\n", "\n")
RELEASE_NOTES = (ROOT / "docs" / "RELEASE-NOTES.md").read_text(encoding="utf-8")
#: the installer file types of the platforms the build does not make today
OTHER_INSTALLERS = {"linux": ["AppImage", ".deb", "apt install"], "macos": [".dmg"]}
#: pages that tell a reader how to get LightSim (the release notes are history)
INSTALL_PAGES = ([ROOT / "README.md", ROOT / "CONTRIBUTING.md", ROOT / "SECURITY.md",
                  ROOT / "scripts" / "mcp" / "launcher.js"]
                 + sorted((ROOT / "docs").glob("*.md")) + sorted((ROOT / "docs" / "help").rglob("*.md"))
                 + sorted((ROOT / "docs" / "user-panel").glob("*.md")))


def _built_platforms() -> set[str]:
    matrix = WORKFLOW.split("matrix:", 1)[1].split("runs-on:", 1)[0]
    return set(re.findall(r"^\s+name: (\w+)\s*$", matrix, re.M))


def test_the_install_steps_are_for_the_platforms_the_build_makes():
    """The build makes the Windows installers only (x64), so the README says
    Windows 10/11 (64-bit) and no page offers a Linux or macOS installer."""
    assert _built_platforms() == {"windows"}, "the build makes other installers: update the install steps"
    win = BUILDER.split("\nwin:\n", 1)[1].split("\nnsis:", 1)[0]
    assert re.findall(r"arch: \[(\w+)\]", win) == ["x64", "x64"], "Windows installers for other CPUs"
    intro = README.split("## Quick start", 1)[0]
    assert "desktop app for Windows 10/11 (64-bit)" in re.sub(r"\s+", " ", intro)
    assert "Linux" not in intro
    steps = README.split("## Quick start", 1)[1].split("3. **Run the example.**", 1)[0]
    assert "Windows 10/11 (64-bit)" in re.sub(r"\s+", " ", steps)
    install = README.split("## Install the desktop app", 1)[1].split("### Where your work is saved", 1)[0]
    assert "LightSim-Setup-<version>.exe" in install and ".msi" in install
    offered = {}
    for page in INSTALL_PAGES:
        text = page.read_text(encoding="utf-8")
        for platform, words in OTHER_INSTALLERS.items():
            for word in words:
                if platform not in _built_platforms() and word in text:
                    offered.setdefault(page.relative_to(ROOT).as_posix(), []).append(word)
    assert not offered, f"these pages offer installers the build does not make: {offered}"


def test_no_page_links_to_a_release_while_none_is_published():
    """The newest release in the release notes is not released yet, so a
    link to the releases page leads nowhere: the README says so and sends
    the reader to what works (building from source)."""
    newest = re.search(r"^## (\d+\.\d+\.\d+) .*$", RELEASE_NOTES, re.M).group(0)
    quick = README.split("## Quick start", 1)[1].split("3. **Run the example.**", 1)[0]
    install = README.split("## Install the desktop app", 1)[1].split("### Where your work is saved", 1)[0]
    if "not released yet" in newest:
        links = {p.relative_to(ROOT).as_posix() for p in INSTALL_PAGES
                 if re.search(r"simstudio/releases", p.read_text(encoding="utf-8"))}
        assert not links, f"{newest!r}: these still link to a release that does not exist: {sorted(links)}"
        for part in (quick, install):
            flat = re.sub(r"\s+", " ", part)
            assert "no public release yet" in flat and "#building-the-app-from-source" in part
    assert "## Building the app from source" in README


def test_the_install_pages_do_not_say_there_is_nothing_to_download():
    """Each push to main builds the Windows installers and keeps them as a
    workflow artifact anyone signed in to GitHub can download, so no page
    says there is nothing to download; the README and the IT page name that
    artifact and how long GitHub keeps it (90 days unless the workflow sets
    retention-days)."""
    assert re.search(r"^  push:\n    branches: \[main\]", WORKFLOW, re.M)
    upload = WORKFLOW.split("uses: actions/upload-artifact", 1)[1].split("\n      - ", 1)[0]
    assert "name: lightsim-${{ matrix.name }}" in upload and "*.sha256" in upload
    assert "retention-days" not in WORKFLOW
    said = {p.relative_to(ROOT).as_posix() for p in INSTALL_PAGES
            if re.search(r"nothing to download|no installer to download",
                         re.sub(r"\s+", " ", p.read_text(encoding="utf-8")))}
    assert not said, f"these say there is nothing to download: {sorted(said)}"
    for text in (README.split("## Install the desktop app", 1)[1].split("### Where your work is saved", 1)[0],
                 (HELP / "how-to" / "deploy-for-it.md").read_text(encoding="utf-8")):
        flat = re.sub(r"\s+", " ", text)
        assert "`lightsim-windows` artifact" in flat and "expires 90 days after it was made" in flat


def test_the_readme_says_which_installer_definitions_the_build_uses():
    """electron-builder.yml keeps its Linux and macOS targets (only the
    workflow's matrix leaves them out), so the README's file tree does not
    call them switched off."""
    tree = next(line for line in README.splitlines() if "electron-builder.yml " in line)
    kept = [platform for platform in ("linux", "mac")
            if (section := re.search(rf"^{platform}:\n((?:[ #].*\n|\n)*)", BUILDER, re.M))
            and re.search(r"^  target:", section.group(1), re.M)]
    if kept == ["linux", "mac"]:
        assert "switched off" not in tree and "Linux and macOS targets stay" in tree, tree
    else:
        assert "targets stay" not in tree, tree
    assert "CI builds Windows only" in tree and _built_platforms() == {"windows"}


# ---- Formula Student lesson 2: the lap import ---------------------------------
def test_lesson_2_describes_the_lap_import_the_app_has():
    """The lesson used to say that LightSim cannot read a logger's or lap
    simulator's file. The app has Import lap; the lesson's clicks, defaults and
    the layouts its how-to names are what the app and the engine have."""
    from app import laplog

    lesson = _text("lessons/fs-2-endurance.md")
    assert "cannot read" not in lesson and "STD-35" not in lesson
    assert "cannot read a lap trace" not in (ROOT / "docs" / "KNOWN-LIMITS.md").read_text(encoding="utf-8")
    ribbon = (ROOT / "frontend" / "src" / "components" / "Ribbon.tsx").read_text(encoding="utf-8")
    dialog = re.sub(r"\s+", " ", (ROOT / "frontend" / "src" / "components"
                                   / "LapImportDialog.tsx").read_text(encoding="utf-8"))
    store = (ROOT / "frontend" / "src" / "store" / "projectStore.ts").read_text(encoding="utf-8")
    # the buttons are on the Simulations tab, with the labels the lesson uses
    assert '{ id: "simulations", label: "Simulations" }' in ribbon
    tab = ribbon.split("function SimulationsTab()", 1)[1].split("\nfunction ", 1)[0]
    assert 'label="Import lap"' in tab and 'label="Calibrate lap"' in tab
    for words in ("On the *Simulations* tab of the ribbon, click **Import lap**", "**Calibrate lap**",
                  "**Layout**", "**Repeat to a 22 km endurance**", "**Add as case**"):
        assert words in lesson, words
    for label in ("Layout", "Repeat to a 22 km endurance", "Add as case"):
        assert label in dialog, label
    # the endurance is 22 km with a driver change stop of 180 s, as the dialog sets it
    assert laplog.ENDURANCE_M == 22_000 and "useState(180)" in dialog
    assert "with a stop for the driver change at half distance (180 s unless you change it)" in lesson
    # the case is a Cycle case, and a car with a Driver but no Driving Task gets one, named so
    assert 'kind: "cycle"' in store and 'label: "Imported lap"' in store
    fs = load_example("fs-electric")
    parts = {e.componentDefId for s in fs.systems for e in s.elements}
    assert "driver.driver" in parts and "signal.driving_task" not in parts
    assert "The FS example has a Driver but no Driving Task" in lesson and "named *Imported lap*" in lesson
    assert "set({ activeCaseId: caseId })" in store and "is now the active one" in lesson
    # the how-to the lesson links names the layouts the engine reads
    howto = _text("how-to/import-a-lap.md")
    assert "../how-to/import-a-lap.md" in (HELP / "lessons" / "fs-2-endurance.md").read_text(encoding="utf-8")
    for name in laplog.PRESETS:
        assert f"*{name}*" in howto, f"the how-to does not name the layout {name!r}"


# ---- what docs/FORMATS.md says ------------------------------------------------
FORMATS = ROOT / "docs" / "FORMATS.md"


def _formats_text() -> str:
    return re.sub(r"\s+", " ", FORMATS.read_text(encoding="utf-8"))


def _code(*folders: str, suffixes=(".py", ".ts", ".tsx", ".js")) -> dict[str, str]:
    """The source files under these folders of the repository, by path."""
    return {p.relative_to(ROOT).as_posix(): p.read_text(encoding="utf-8")
            for folder in folders for p in sorted((ROOT / folder).rglob("*"))
            if p.suffix in suffixes and "node_modules" not in p.parts and "__pycache__" not in p.parts
            and ".test." not in p.name and not p.name.startswith("test_")}


def test_the_formats_page_names_what_the_code_reads_and_writes():
    """Every file type a file picker of the app accepts, every file type the
    command line writes and every layout the lap import reads is named on the
    page; the number of bundled drive cycles and the version are the code's."""
    from app import cycles, laplog
    from lightsim import cli

    page = _formats_text()
    accepted = set()
    for path, text in _code("frontend/src").items():
        for literal in re.findall(r'accept="([^"]*)"', text):
            accepted |= {t for t in literal.split(",") if t.startswith(".")}
    assert {".csv", ".tsv", ".xlsx", ".xlsm", ".fmu", ".lightsim", ".json", ".zip"} <= accepted
    missing = sorted(t for t in accepted if t not in page)
    assert not missing, f"the app accepts files the page does not name: {missing}"
    with pytest.raises(cli.UsageError) as bad:
        cli._write_outputs(type("R", (), {"case_name": "x", "case_id": "x"})(), ["x.nope"])
    written = re.findall(r"\.\w+", str(bad.value).split("give a", 1)[1])
    assert set(written) == {".csv", ".mat", ".json", ".parquet"}
    assert not [t for t in written if t not in page], "the command line writes files the page does not name"
    for name in laplog.PRESETS:
        assert name.replace(" CSV", "").lower() in page.lower(), f"the page does not name the lap layout {name!r}"
    assert f"The {len(cycles.CYCLES)} standard drive cycles" in page
    newest = re.search(r"^## (\d+\.\d+\.\d+)", RELEASE_NOTES, re.M).group(1)
    assert f"Last updated for version {newest}." in page


def _works_rows() -> list[list[str]]:
    """The rows of the page's *Works today* table, as their cells."""
    works = FORMATS.read_text(encoding="utf-8").split("## Works today", 1)[1].split("\n## ", 1)[0]
    return [[c.strip() for c in line.strip().strip("|").split("|")] for line in works.splitlines()
            if line.startswith("| ") and not line.startswith(("| Format", "|---"))]


def _subcommands(parser: argparse.ArgumentParser) -> dict[str, argparse.ArgumentParser]:
    return next(a for a in parser._actions if isinstance(a, argparse._SubParsersAction)).choices


def _options(parser: argparse.ArgumentParser) -> dict[str, argparse.Action]:
    return {o: a for a in parser._actions for o in a.option_strings}


def test_each_command_the_formats_page_names_does_what_its_row_says():
    """Each `lightsim …` and `lightsim-backend …` command in the table is a
    command of the parser that runs it, with the options and choices the page
    gives it; a command named for a format that is written takes the file to
    write, and the parameter sheet's row names a command that exports it and
    one that imports it. (`lightsim params` only prints a project's values.)"""
    from app.dataio import cli as backend_cli
    from lightsim import cli

    # run_backend.py sends these to app/dataio/cli.py; app/server.py sends mcp
    # to app/ai/cli.py, and the rest to the Python package's command line
    routed = re.search(r"sys\.argv\[1\] in \(([^)]*)\)",
                       (ROOT / "backend" / "run_backend.py").read_text(encoding="utf-8"))
    routed = set(re.findall(r'"([\w-]+)"', routed.group(1)))
    assert routed == set(_subcommands(backend_cli.parser()))
    ai_cli = (ROOT / "backend" / "app" / "ai" / "cli.py").read_text(encoding="utf-8")
    named = 0
    for fmt, _reads, writes, where, _test in _works_rows():
        words_named = set()
        for command in re.findall(r"`(lightsim(?:-backend)? [^`]+)`", where):
            tool, name, *rest = command.split()
            named += 1
            if tool == "lightsim-backend" and name == "mcp":
                assert not rest or f'("{rest[0]}", ' in ai_cli, f"{fmt}: no command `{command}`"
                continue
            parser = backend_cli.parser() if tool == "lightsim-backend" and name in routed else cli.parser()
            subs = _subcommands(parser)
            assert name in subs, f"{fmt}: {tool} has no command {name!r}"
            sub, options = subs[name], _options(subs[name])
            choices = [a.choices for a in sub._actions if not a.option_strings and a.choices]
            words = iter(rest)
            for word in words:
                if word.startswith("-"):
                    assert word in options, f"{fmt}: `{tool} {name}` has no option {word}"
                    action = options[word]
                    if action.nargs != 0:
                        value = next(words)
                        assert not action.choices or value in action.choices, f"{fmt}: `{command}`"
                elif choices:
                    assert word in choices[0], f"{fmt}: `{tool} {name}` has no {word!r}"
                    words_named.add(word)
            if writes == "yes":
                assert {"--out", "-o"} & set(options), f"{fmt}: `{command}` writes no file"
        if fmt.startswith("Parameter sheet"):
            assert {"export", "import"} <= words_named, f"{fmt}: name the commands that export and import it"
    assert named >= 10


def test_the_command_line_page_names_the_commands_the_engine_program_runs_its_own_way():
    """The installed engine program (run_backend.py) sends some commands to
    its own command line (app/dataio/cli.py), whose options differ from the
    Python package's; the page names each of them and does not say the
    engine program takes the same commands without that."""
    from app.dataio import cli as backend_cli

    routed = re.search(r"sys\.argv\[1\] in \(([^)]*)\)",
                       (ROOT / "backend" / "run_backend.py").read_text(encoding="utf-8"))
    routed = re.findall(r'"([\w-]+)"', routed.group(1))
    assert set(routed) == set(_subcommands(backend_cli.parser()))
    spec = (ROOT / "backend" / "lightsim-backend.spec").read_text(encoding="utf-8")
    assert re.search(r'Analysis\(\s*\["run_backend\.py"\]', spec), "the engine program starts elsewhere"
    page = _text("reference/command-line.md")
    where = page.split("**In the desktop app**", 1)[1].split("## Commands", 1)[0]
    assert f"takes the same commands except {NUMBERS[len(routed)]}," in where
    for name in routed:
        assert f"`{name}`" in where, f"the page does not say that `lightsim-backend {name}` is the engine's own"
    assert "the engine program takes the same commands." not in page


def test_the_formats_page_names_every_file_the_engine_and_the_desktop_app_write_or_read():
    """Each --format of `lightsim-backend run` and `export`, and of the
    engine's export route, has a row naming it; so does the policy file the
    desktop app reads when it starts."""
    from app.dataio import api
    from app.dataio import cli as backend_cli

    rows = _works_rows()
    kinds = {"mat": "MAT-file", "csv": "CSV", "json": "JSON"}
    for name, sub in _subcommands(backend_cli.parser()).items():
        if "--format" not in _options(sub):
            continue
        for choice in _options(sub)["--format"].choices:
            assert [r for r in rows if kinds[choice] in r[0] and f"`lightsim-backend {name}" in r[3]], (
                f"`lightsim-backend {name} --format {choice}` writes a file no row names")
    for choice in typing.get_args(api.ExportFormat):
        if choice != "mat":  # the app's MATLAB button is that route
            assert [r for r in rows if kinds[choice] in r[0] and f"`export?format={choice}` route" in r[3]], (
                f"the engine's export?format={choice} route writes a file no row names")
    assert any("MAT-file" in r[0] and "the app (**MATLAB**" in r[3] for r in rows)
    # `lightsim-backend run --out x.csv` also writes the run card next to the CSV
    run = (ROOT / "backend" / "app" / "dataio" / "cli.py").read_text(encoding="utf-8")
    assert 'out_path.with_suffix(".runcard.json")' in run
    assert any(r[0].startswith("Run card") and "`lightsim-backend run --out x.csv`" in r[3]
               and "`x.runcard.json`" in r[3] for r in rows), "the page does not say where the run card goes"
    policy = (ROOT / "desktop" / "src" / "policy.js").read_text(encoding="utf-8")
    assert 'path.win32.join(base, "LightSim", "policy.json")' in policy
    row = next((r for r in rows if "\\ProgramData\\LightSim\\policy.json" in r[0]), None)
    assert row and row[1:3] == ["yes", "—"], "the page has no row for the policy file the app reads"


def test_what_the_formats_page_calls_planned_is_not_in_the_code():
    """Planned means no code yet: when a format below is built, this fails
    until the page lists it as working."""
    page = _formats_text().lower()
    planned = page.split("## planned", 1)[1].split("## on request only", 1)[0]
    on_request = page.split("## on request only", 1)[1].split("## the licence rule", 1)[0]
    sources = _code("backend/app", "backend/lightsim", "frontend/src", "desktop/src", "scripts/mcp")
    sources = {p: t for p, t in sources.items() if "/skills/" not in p}
    for word, where in (("gpx", planned), ("mdf4", planned), ("reqif", planned), ("opendrive", on_request),
                        ("sysml", on_request)):
        assert word in where, f"the page no longer lists {word}"
        hits = [p for p, t in sources.items() if word in t.lower()]
        assert not hits, f"{word} is in the code ({hits}) but the page calls it planned"
    plot = sources["frontend/src/components/panels/Plot.tsx"]
    results = sources["frontend/src/components/panels/ResultsPanel.tsx"]
    assert "image/png" in plot and "image/svg+xml" not in plot, "charts as SVG are not built"
    assert "image/svg+xml" in sources["frontend/src/components/panels/EnergyView.tsx"]
    assert 'type="file"' not in results and "accept=" not in results, "the Results tab takes no file"
    assert "measured signals from a csv file, plotted beside a run's results" in planned
    assert not [p for p, t in sources.items() if p.startswith("backend/app") and "import pyarrow" in t], (
        "the app writes Parquet, but the page says only the Python package does")
    assert "to_parquet" in sources["backend/lightsim/result.py"]


# the words the quick mode page gives each kind of row quick mode keeps
# (new_engine.QUICK_ROWS, each alternative of its pattern)
QUICK_ROW_WORDS = {
    "final_soc_pct": "final SOC", "energy_delivered_kwh": "energy delivered",
    "energy_recuperated_kwh": "energy recuperated", "internal_losses_kwh": "internal losses",
    "energy_used_kwh": "energy used", "fuel_used_kg": "fuel used", "distance_km": "distance driven",
    "consumption_kwh_per_100km": "consumptions", "consumption_ac_kwh_per_100km": "at the socket",
    "mpge_ac": "MPGe", "range_km": "range", "fuel_consumption_l_per_100km": "fuel consumption",
    "fuel_consumption_corrected_l_per_100km": "fuel consumption", "co2_g_per_km": "CO₂ per km",
    "battery_energy_change_pct_of_fuel": "energy change", "simulated_duration_s": "simulated duration",
    r"phase\d+_(?:distance_km|consumption_kwh_per_100km|fuel_consumption_l_per_100km)":
        "each phase's distance and consumption",
}


# the help page says in words why quick mode refuses, one phrase per QUICK-* code
QUICK_CODE_WORDS = {
    "QUICK-KIND": "the case drives no cycle",
    "QUICK-BALANCE": "charge-balanced case",
    "QUICK-END": "ends at a *Distance*",
    "QUICK-SAMPLED": "*Sample Time* longer than 10 ms",
    "QUICK-LIMITS": "outside its parameter's limits",
    "QUICK-MISSING": "engine is not installed",
    "QUICK-BUILD": "could not be built",
    "QUICK-FAILED": "refused the case or stopped",
    "QUICK-TABLE-TIME": "too near what the run allows",
    "QUICK-NOT-FOUND": "not in the project",
    "QUICK-ERROR": "fault of LightSim's own",
}


def test_the_quick_mode_pages_say_what_it_gives_and_why_it_refuses():
    """The help states quick mode's limits: a reason in words for every
    QUICK-* code of the path's (Known issues links to them), and each kind of
    row it gives (a row added to quick mode without its words here fails)."""
    from app.solver import new_engine

    page, limits = _text("how-to/run-in-quick-mode.md"), _text("docs/KNOWN-LIMITS.md")
    assert {c for c in new_engine.CODES if c.startswith("QUICK-")} == set(QUICK_CODE_WORDS)
    reasons = " ".join(page.split("## When it does not run", 1)[1].split())
    for code, words in QUICK_CODE_WORDS.items():
        assert words in reasons, (code, words)
    assert "help/how-to/run-in-quick-mode.md#when-it-does-not-run" in limits
    alternatives = re.findall(r"\(\?:([^()]*(?:\([^()]*\))?[^()]*)\)", new_engine.QUICK_ROWS.pattern)
    kinds = {k for a in alternatives for k in re.split(r"\|(?![^(]*\))", a)} - {r"[^.]+\."}
    assert kinds == set(QUICK_ROW_WORDS)
    for kind, words in QUICK_ROW_WORDS.items():
        assert words in page, (kind, words)
