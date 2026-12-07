"""Every example carries a card and its own stored reference results, and
checks itself against them (CON-15)."""
from __future__ import annotations

import re

import pytest
from fastapi.testclient import TestClient
from helpers import example_result

from app import reference_results
from app.main import app
from app.storage import load_example

EXAMPLES = ("aero-bev", "bev-car", "fs-electric", "hybrid-car")
CHANGES = reference_results.DIR.parents[1] / "tests" / "golden" / "CHANGES.md"
client = TestClient(app)


def _cases(project_id: str):
    return [c for c in load_example(project_id).cases if not c.realtimeFactor]


@pytest.mark.parametrize("project_id", EXAMPLES)
def test_every_example_has_a_complete_card(project_id):
    card = load_example(project_id).card
    assert card is not None, f"{project_id} has no card"
    assert card.question.endswith("?")
    assert card.learn and card.narrative and card.features and card.tags
    assert card.status in ("demo", "plausibility-checked", "validated")
    assert card.author and card.version and card.licence and card.runTimeS


@pytest.mark.parametrize("project_id", EXAMPLES)
def test_every_example_names_its_own_diagram(project_id):
    """App pass 2, defect 24: the Efficient Electric Sedan's diagram was
    titled "Battery Electric Car", the example it was made from. The top
    diagram's name is the example's own (or the start of it: "FS Electric"
    for "FS Electric (generic)")."""
    project = load_example(project_id)
    top = next(s for s in project.systems if not s.parentId)
    assert project.name.startswith(top.name), (project.name, top.name)


@pytest.mark.parametrize("project_id", EXAMPLES)
def test_every_case_has_expected_values_with_a_band_and_a_source(project_id):
    for case in load_example(project_id).cases:
        assert case.references, f"{project_id} {case.name} has no expected value"
        for ref in case.references:
            assert ref.tolerance > 0 and ref.source.strip()


@pytest.mark.parametrize("project_id,case_id",
                         [(p, c.id) for p in EXAMPLES for c in _cases(p)])
def test_each_case_lands_within_its_expected_values(project_id, case_id):
    result = example_result(project_id, case_id)
    mine = [r for r in result.references if not r.automatic]
    assert mine and all(r.grade == "within" for r in mine), [r.model_dump() for r in mine]
    assert all(r.grade == "within" for r in result.references if r.automatic)


@pytest.mark.parametrize("project_id", EXAMPLES)
def test_the_cards_consumption_figures_are_the_stored_results_rounded(project_id):
    """A figure such as "23.8 kWh/100 km" in the example's description or
    card is typed by hand: it must be one of the stored runs' consumption
    figures, rounded as written (the Start card said 23.7 for 23.763). A
    difference ("adds about 4.8 kWh/100 km") and another source's figure
    in brackets ("EPA city test: 2.91 l/100 km") are not a run's."""
    project = load_example(project_id)
    text = " ".join([project.description or "", *(project.card.narrative if project.card else [])])
    stored = [s["value"] for rec in reference_results.load(project_id)["cases"].values()
              for s in rec["summary"] if "onsumption" in s["label"]]
    for m in re.finditer(r"(?<![\d.–])(\d+)\.(\d+) (?:kWh|l)/100 km", text):
        before = text[:m.start()]
        if "adds" in before[-14:] or before.count("(") > before.count(")"):
            continue
        figure, places = float(m[0].split()[0]), len(m[2])
        assert any(round(v, places) == figure for v in stored), (
            project_id, m[0], sorted(round(v, places) for v in stored))


@pytest.mark.parametrize("project_id", EXAMPLES)
def test_the_stored_results_are_explained_in_the_changelog(project_id):
    data = reference_results.load(project_id)
    assert data is not None, "run tests/update_stored.py --reason '...'"
    note = data["creation"]["note"]
    assert re.search(rf"^## {re.escape(note)}$", CHANGES.read_text(encoding="utf-8"), re.M), (
        f"{project_id}'s stored results name '{note}', which tests/golden/CHANGES.md lacks")
    assert set(data["cases"]) == {c.id for c in _cases(project_id)}


# a fresh run against the stored figures: to the summary's rounding (the
# same machine gives them exactly; another one's maths library can move the
# last digits of a variable-step run)
STORED_REL, STORED_ABS = 1e-4, 1e-4


@pytest.mark.parametrize("project_id", EXAMPLES)
def test_opened_and_run_as_the_app_does_every_case_gives_its_stored_figures(project_id):
    """The example opened through the API, its stored runs fetched as the app
    shows them, and every case run as the app's Run: its status and every
    summary figure are the stored ones, the same engine made both, the
    stored runs graded the case's expected values as they are now, and an
    expected value that is LightSim's own result (a regression check) reads
    within by rounding only. A change that moves them must rewrite the
    stored results (tests/update_stored.py --reason ...)."""
    project = client.get(f"/api/examples/{project_id}").json()
    stored = client.get(f"/api/examples/{project_id}/reference").json()
    assert [r["caseId"] for r in stored] == [c.id for c in _cases(project_id)]
    for run in stored:
        old = run["result"]
        fresh = client.post("/api/simulate", json={"project": project, "caseId": run["caseId"]}).json()
        where = f"{project_id} {run['caseId']}"
        assert fresh["engine"] == old["engine"] == "new", where
        assert fresh["status"] == old["status"] == "success", where
        got = {s["label"]: s["value"] for s in fresh["summary"]}
        assert set(got) == {s["label"] for s in old["summary"]}, where
        for row in old["summary"]:
            assert got[row["label"]] == pytest.approx(row["value"], rel=STORED_REL, abs=STORED_ABS), (
                where, row["label"], row["value"], got[row["label"]])
        expected = {r["kpi"]: r["value"] for c in project["cases"] if c["id"] == run["caseId"]
                    for r in c["references"]}
        assert {r["label"]: r["reference"] for r in old["references"] if not r["automatic"]} == expected, where
        for ref in fresh["references"]:
            if not ref["automatic"] and ref["source"].startswith("LightSim"):
                assert ref["grade"] == "within" and abs(ref["differencePct"]) < 0.05, (where, ref)


def test_the_app_gets_the_stored_runs_of_an_example():
    runs = client.get("/api/examples/bev-car/reference").json()
    assert [r["caseId"] for r in runs] == [c.id for c in _cases("bev-car")]
    speed = next(c for c in runs[0]["result"]["channels"] if c["portId"] == "sig_speed"
                 and c["elementId"] == "el-vehicle")
    assert len(speed["timeSeries"]) == 601  # 600 s, every second
    # a 4 s sprint keeps its shape: the run's own points (every 0.01 s), not 5
    accel = next(r for r in client.get("/api/examples/fs-electric/reference").json()
                 if r["caseId"] == "case-accel-75m")
    power = next(c for c in accel["result"]["channels"] if c["portId"] == "sig_power")
    assert len(power["timeSeries"]) > 300
    assert runs[0]["result"]["messages"][0]["text"].startswith("Stored result")
    assert client.get("/api/examples/nothing/reference").status_code == 404
