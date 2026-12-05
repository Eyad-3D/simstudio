"""The reference suite (VAL-05): real electric cars against EPA's tests.

Each case of backend/validation/ runs the EPA city (UDDS) and highway
(HWFET) cycles and must land within its tolerance (15 %, blind) of EPA's
unadjusted energy at the wall; a virtual coast-down must give back EPA's
road load within 2 %; the exact-answer tier must be within 0.5 %; and
solving the city cycle again at a tenth of the engine's relative tolerance
must move its energy by less than 0.01 % (test_docs.py checks that the
numbers in docs/VALIDATION-STATUS.md are the ones measured here)."""
from __future__ import annotations

import pytest

from validation import suite

CASES = {c["id"]: c for c in suite.load_cases()}


def _run(case_id: str, cycle: str):
    # shared with test_docs.py, which checks the numbers the validation page quotes
    return suite.measured(case_id, cycle)


def test_the_suite_lists_its_files_and_every_case_states_its_basis():
    assert len(CASES) == len(suite.SUITE["cases"]) >= 3
    for case in CASES.values():
        assert case["mode"] in ("blind", "calibrated") and case["mode_note"]
        assert case["tolerance_pct"] > 0
        for key in ("source",):
            assert case["epa"][key] in suite.SUITE["sources"]
            assert case["fastsim"][key] in suite.SUITE["sources"]
            assert case["target"][key] in suite.SUITE["sources"]


@pytest.mark.parametrize("case_id", CASES)
def test_the_drive_cycles_are_the_ones_the_case_was_written_for(case_id):
    for cycle, sha in CASES[case_id]["cycles"].items():
        assert suite.cycle_sha256(cycle) == sha


def test_mpge_turns_into_wh_per_km_as_epa_counts_it():
    # the Model 3 RWD's 185.3 mpge on the UDDS is 113.0 Wh/km at the wall
    assert suite.mpge_to_wh_per_km(185.3) == pytest.approx(113.02, abs=0.01)


@pytest.mark.parametrize("case_id", CASES)
@pytest.mark.parametrize("cycle", ["udds", "hwfet"])
def test_energy_at_the_wall_is_within_the_case_tolerance_of_epa(case_id, cycle):
    r = _run(case_id, cycle)
    assert r.status == "success", r.messages
    assert abs(r.gap_pct) <= CASES[case_id]["tolerance_pct"], (
        f"{case_id} {cycle}: LightSim {r.wh_per_km:.1f} Wh/km against EPA "
        f"{r.target:.1f} ({r.gap_pct:+.1f} %)")


@pytest.mark.parametrize("case_id", CASES)
def test_a_virtual_coast_down_gives_back_epa_road_load(case_id):
    result = suite.measured_coastdown(case_id)
    assert result["points"] > 50
    assert result["worst_pct"] <= suite.RULES["coastdown_pct"]


@pytest.mark.parametrize("ex", suite.EXACT["cases"], ids=lambda e: e["id"])
def test_exact_answer_tier(ex):
    r = suite.measured_exact(ex["id"])
    assert abs(r["gap_pct"]) <= suite.EXACT["tolerance_pct"], r


@pytest.mark.parametrize("case_id", CASES)
def test_a_tenth_of_the_tolerance_moves_the_city_energy_by_less_than_its_bound(case_id):
    """The new engine's convergence: its first solve is the one the suite
    reports (the app's own run, at the engine's default tolerance), and a
    solve at a tenth of that relative tolerance agrees within the bound."""
    r = suite.measured_tolerance(case_id)
    assert r["status"] == ("success", "success"), r
    assert r["first"] == _run(case_id, "udds").wh_per_km, "the first solve is not the app's run"
    assert abs(r["change_pct"]) <= suite.RULES["tolerance_check_pct"], r


def test_the_tolerance_check_fails_a_solve_that_is_not_converged():
    """The check can fail: a first solve at rtol 1e-3 moves the city energy
    by about 0.2 % against one at 1e-4, twenty times the bound (at 1e-4
    against 1e-5 it is only twice the bound, too thin a margin for a test)."""
    r = suite.tolerance_check(CASES["epa-2022-tesla-model3-rwd"], rtol=1e-3)
    assert abs(r["change_pct"]) > suite.RULES["tolerance_check_pct"], r
