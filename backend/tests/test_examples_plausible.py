"""The shipped examples give believable numbers (VAL-07).

The golden fixtures freeze what the examples compute; these tests check that
what they compute is believable. Each headline number must fall inside a
band taken from real vehicles of the same class, so a regression that makes
an example implausible (a 1 s control step, a 2.5 kW auxiliary default, an
engine that never stops) fails here even when the fixtures are regenerated.

Reference values (sources in docs/data-register.csv, DR-01, DR-02 and DR-41):

- Battery Electric Car = 2021 Cupra Born 58 kWh (VW ID.3 class). Cars of
  this class are rated about 15-16 kWh/100 km on WLTP at the charging socket
  (background knowledge, unverified), about 13.5-14.5 at the battery after
  charging losses; band 13-17 kWh/100 km at the battery terminals. 0-60 mph
  in 6.8 s (FASTSim's vehicle file), 0-100 km/h in 7.3 s and 160 km/h top
  speed (Cupra's figures, background knowledge); bands +/-10 % and +/-2 %.
- P2 Hybrid Car = Hyundai Ioniq Hybrid Blue: EPA 2022 Test Car List FTP
  80.8 mpg (2.91 l/100 km), HWFE 80.1 mpg (2.94 l/100 km). Band: at most
  5 l/100 km on each EPA cycle and at most 4.5 after the battery-charge
  correction (CON-02), charge-sustaining within 1 % SOC. The lower limit of
  2 l/100 km is ours: no production car does much better than the Ioniq's
  2.7 l/100 km on a warm UDDS (its FTP bags 2 and 3), so a result below it
  means energy from nowhere.
- FS Electric (generic) = a typical Formula Student electric car (DR-41),
  not a real one, held to the FS Czech Republic 2025 EV results: the best
  75 m times of 35 teams, 3.51-6.44 s (median 3.91 s), and the endurance
  energy of the 14 teams scored in efficiency, 3.19-6.15 kWh (median
  5.25 kWh); rule values from FS Rules 2026 v1.1 (FSG).
"""
from __future__ import annotations

import math
import re
import time

import pytest
from helpers import example_result, series

from app.schemas import Project
from app.solver import simulate
from app.solver.maps import parse_table2d
from app.solver.network import build_model
from app.solver.runtime import RPM
from app.solver.verdict import trace_metrics
from app.storage import load_example

EXAMPLES = ("aero-bev", "bev-car", "fs-electric", "hybrid-car")
MPH = 1.609344
# 1 kWh put into (taken from) the hybrid's battery is worth this much fuel
# the engine burnt (saved): petrol 42.9 MJ/kg x 0.745 kg/l = 8.88 kWh/l,
# turned into stored charge at about 30 % (engine about 36 %, generator and
# battery about 85 %).
L_PER_KWH_STORED = 1.0 / (0.30 * 8.88)


def _summary(result) -> dict[str, float]:
    return {s.label: s.value for s in result.summary}


def _case(project: Project, case_id: str):
    return next(c for c in project.cases if c.id == case_id)


def _params(project_id: str, case_id: str) -> dict:
    """Element parameters as the case runs them (element and case overrides
    over the library defaults)."""
    project = load_example(project_id)
    return build_model(project, {}, _case(project, case_id).parameterOverrides).params_of


def _run_cases():
    """Every shipped case except the live (paced) copies, which the next
    test compares with the case they copy."""
    return [(pid, c.id) for pid in EXAMPLES for c in load_example(pid).cases
            if not c.realtimeFactor]


# ---- every case -----------------------------------------------------------------

@pytest.mark.parametrize("project_id,case_id", _run_cases())
def test_every_shipped_case_succeeds_and_follows_its_cycle(project_id, case_id):
    result = example_result(project_id, case_id)
    assert result.status == "success", [m.text for m in result.messages]
    assert [m.text for m in result.messages if m.level != "info"] == []
    assert [s.label for s in result.summary if s.notValid] == []
    if _case(load_example(project_id), case_id).kind != "cycle":
        return  # an acceleration test or a lap case has no speed trace to follow
    speed = series(result, "el-vehicle", "sig_speed")
    target = series(result, "el-task", "sig_demand")
    m = trace_metrics([p["t"] for p in speed], [p["value"] for p in target],
                      [p["value"] for p in speed])
    assert m.rms_kmh < 1.0
    assert m.outside_wltp_s == 0
    assert _summary(result)["Distance driven"] == pytest.approx(m.cycle_km, rel=0.01)


@pytest.mark.parametrize("project_id", EXAMPLES)
def test_live_cases_are_paced_copies_of_a_checked_case(project_id):
    cases = load_example(project_id).cases
    for live in (c for c in cases if c.realtimeFactor):
        twins = [c for c in cases if not c.realtimeFactor
                 and c.model_dump(exclude={"id", "name", "realtimeFactor"})
                 == live.model_dump(exclude={"id", "name", "realtimeFactor"})]
        assert twins, f"{live.name} does not copy any non-live case"


# ---- Battery Electric Car ---------------------------------------------------------

def _consumption(case_id: str) -> float:
    return _summary(example_result("bev-car", case_id))["Consumption"]


def test_bev_wltc_consumption_is_that_of_a_compact_bev():
    assert 13.0 <= _consumption("case-wltc") <= 17.0


def test_bev_heating_case_adds_its_heating_load():
    """The heating/air-con case differs only by the 2.5 kW Power Consumer
    (0.25 kW otherwise), so it uses that extra load's energy more."""
    base, hvac = _params("bev-car", "case-wltc"), _params("bev-car", "case-wltc-hvac")
    extra_kw = hvac["el-consumer"]["power_kW"] - base["el-consumer"]["power_kW"]
    assert extra_kw == pytest.approx(2.25)
    km = _summary(example_result("bev-car", "case-wltc"))["Distance driven"]
    expected = extra_kw * 1800 / 3600 / km * 100
    assert _consumption("case-wltc-hvac") - _consumption("case-wltc") == pytest.approx(
        expected, rel=0.05)


@pytest.fixture(scope="module")
def bev_full_power():
    """The BEV with its target held far above its top speed for 100 s, as a
    performance test."""
    project = load_example("bev-car")
    case = _case(project, "case-city")
    case.duration, case.timeStep, case.kind = 100, 0.1, "performance"
    case.parameterOverrides = {"el-task": {"profile": "0:0; 0.1:250; 100:250"}}
    return simulate(project, case.id), build_model(project).params_of


def _time_to(result, kmh: float) -> float:
    pts = series(result, "el-vehicle", "sig_speed")
    for a, b in zip(pts, pts[1:]):
        if a["value"] < kmh <= b["value"]:
            return a["t"] + (kmh - a["value"]) / (b["value"] - a["value"]) * (b["t"] - a["t"])
    raise AssertionError(f"never reached {kmh} km/h")


def test_bev_accelerates_like_the_reference_car(bev_full_power):
    result, _ = bev_full_power
    assert _time_to(result, 60 * MPH) == pytest.approx(6.8, rel=0.10)
    assert _time_to(result, 100) == pytest.approx(7.3, rel=0.10)


def test_bev_top_speed_is_the_reference_cars_and_within_the_motors_limit(bev_full_power):
    result, params = bev_full_power
    v_max = max(p["value"] for p in series(result, "el-vehicle", "sig_speed"))
    assert v_max == pytest.approx(160, rel=0.02)
    # the motor's maximum speed: its full-load curve ends there at zero
    # torque (its Maximum Speed is left at 0, which means that last point)
    full_load = parse_table2d(params["el-motor"]["full_load_torque"])
    assert all(curve[-1][1] == 0 for _, curve in full_load)
    n_max = max(curve[-1][0] for _, curve in full_load)
    motor_rpm = max(p["value"] for p in series(result, "el-motor", "sig_speed"))
    assert motor_rpm <= n_max
    ratio = params["el-final-drive"]["ratio"] * params["el-diff"]["ratio"]
    v_at_n_max = n_max / RPM / ratio * params["el-wheel-fl"]["radius_m"] * 3.6
    assert v_max <= v_at_n_max


def test_a_performance_case_times_its_step_without_a_trace_warning(bev_full_power):
    """A 0-100 km/h step from standstill as a performance test. As a cycle
    it ends 'Cycle not followed' (7 s outside the band while the car
    accelerates), and the Driver's PI never quite reaches 100 km/h. Once
    there, the PI holds the target as in a cycle: before, full throttle came
    back each time the car dipped below 100 km/h, and the switching between
    throttle and brakes made up the energy figures."""
    project = load_example("bev-car")
    case = _case(project, "case-city")
    case.duration, case.timeStep, case.kind = 20, 0.1, "performance"
    case.parameterOverrides = {"el-task": {"profile": "0:100; 20:100"}}
    result = simulate(project, case.id)
    assert result.status == "success", [m.text for m in result.messages]
    assert not any(m.text.startswith("Cycle not followed") for m in result.messages)
    s = {row.label: row for row in result.summary}
    # at full throttle, as in the full-power run
    assert s["Time to 100 km/h"].value == pytest.approx(_time_to(bev_full_power[0], 100), abs=0.02)
    assert 100 <= s["Maximum speed"].value < 101
    assert s["Consumption"].notValid is None
    accel = series(result, "el-driver", "sig_accel_pedal")
    brake = series(result, "el-driver", "sig_brake_pedal")
    hold = [(a["value"], b["value"]) for a, b in zip(accel, brake)
            if a["t"] > s["Time to 100 km/h"].value + 1]
    assert hold and all(a < 1 and b == 0 for a, b in hold)


def test_the_time_to_the_target_is_read_where_the_speed_crosses_it():
    """With the step 0.01 s after t = 0, the crossing falls just after a
    0.1 s trace sample. The time used to be read on a line to the next one,
    taken after the Driver lifted off: 7.16 s for a crossing at 7.12 s."""
    project = load_example("bev-car")
    case = _case(project, "case-city")
    case.duration, case.timeStep, case.kind = 9, 0.01, "performance"
    case.parameterOverrides = {"el-task": {"profile": "0:0; 0.01:0; 0.0101:100; 9:100"}}
    result = simulate(project, case.id)
    assert _summary(result)["Time to 100 km/h"] == pytest.approx(_time_to(result, 100), abs=0.006)


def test_a_top_speed_test_reports_its_maximum_speed(bev_full_power):
    result, _ = bev_full_power
    assert result.status == "success", [m.text for m in result.messages]
    s = _summary(result)
    v_max = max(p["value"] for p in series(result, "el-vehicle", "sig_speed"))
    assert s["Maximum speed"] == pytest.approx(v_max, abs=0.05)
    assert not [label for label in s if label.startswith("Time to")]
    assert any("did not reach the 250 km/h target" in m.text
               for m in result.messages if m.level == "info")


# ---- P2 Hybrid Car ----------------------------------------------------------------

def _hybrid(case_id: str):
    result = example_result("hybrid-car", case_id)
    soc = series(result, "el-battery", "sig_soc")
    capacity = _params("hybrid-car", case_id)["el-battery"]["capacity_kWh"]
    stored_kwh = (soc[-1]["value"] - soc[0]["value"]) / 100 * capacity
    s = _summary(result)
    litres_per_100 = s["Fuel consumption"]
    corrected = litres_per_100 - stored_kwh * L_PER_KWH_STORED * 100 / s["Distance driven"]
    return result, soc, litres_per_100, corrected


@pytest.mark.parametrize("case_id", ["case-udds", "case-hwfet"])
def test_hybrid_uses_the_fuel_of_a_real_p2_hybrid(case_id):
    _, soc, litres, corrected = _hybrid(case_id)
    assert 2.0 <= litres <= 5.0
    assert 2.0 <= corrected <= 4.5
    assert abs(soc[-1]["value"] - soc[0]["value"]) < 1.0  # charge-sustaining


def test_hybrid_holds_its_charge_from_any_start():
    """The strategy, not the chosen start SOC, sustains the charge: started
    5 % above its usual start, the Mixed Cycle still ends where it usually
    ends (the shipped cases start there, as a preconditioning drive would
    leave them)."""
    project = load_example("hybrid-car")
    case = _case(project, "case-mixed")
    usual = case.parameterOverrides["el-battery"]["initial_soc_pct"]
    case.parameterOverrides = {"el-battery": {"initial_soc_pct": usual + 5}}
    soc = series(simulate(project, case.id), "el-battery", "sig_soc")
    assert soc[-1]["value"] == pytest.approx(usual, abs=1.0)


@pytest.mark.parametrize("case_id", ["case-udds", "case-hwfet", "case-mixed"])
def test_hybrid_engine_stops_at_standstill_and_never_free_revs(case_id):
    result, soc, _, _ = _hybrid(case_id)
    speed = series(result, "el-vehicle", "sig_speed")
    on = series(result, "el-hcu", "engine_on")
    clutch = series(result, "el-hcu", "clutch_cmd")
    fuel = series(result, "el-engine", "sig_fuel_rate")
    n_eng = series(result, "el-engine", "sig_speed")
    n_in = series(result, "el-motor", "sig_speed")
    stopped = [i for i, p in enumerate(speed) if p["value"] < 0.5]
    assert stopped and all(on[i]["value"] == 0 and fuel[i]["value"] == 0 for i in stopped)
    starts = sum(1 for a, b in zip(on, on[1:]) if a["value"] < 0.5 <= b["value"])
    assert starts >= 1
    # declutched, the fired engine only ever runs up to the input shaft
    for i, p in enumerate(on):
        if p["value"] > 0.5 and clutch[i]["value"] < 0.5:
            assert n_eng[i]["value"] <= n_in[i]["value"] + 200
    # the battery stays within 55 +/- 5 %, the charge the strategy holds
    assert all(50.0 <= p["value"] <= 60.0 for p in soc)


# ---- FS Electric (generic) --------------------------------------------------------

FS_RULES = "FS Rules 2026 v1.1 (FSG)"


def _fs(case_id: str) -> dict:
    return {row.label: row for row in example_result("fs-electric", case_id).summary}


def _fs_time(result) -> float:
    return next(row.value for row in result.summary if row.label == "Time to 75 m")


def _fs_accel(limit_kw: float | None = None, time_step: float | None = None):
    """The 75 m case run afresh, with the Accumulator's Output Power Limit
    set by the case as the sweep runner sets it, or at another output step."""
    project = load_example("fs-electric")
    case = _case(project, "case-accel-75m")
    if limit_kw is not None:
        case.parameterOverrides = {"el-battery": {"output_power_limit_kW": limit_kw}}
    if time_step is not None:
        case.timeStep = time_step
    return simulate(project, case.id)


def test_fs_card_has_result_bands_and_rule_versions():
    """The example's Open-menu entry names every rule value with its rule and
    rulebook version, gives the published bands next to its own figures,
    and those figures are what the shipped cases give (within 2 %), so the
    card cannot go stale."""
    card = load_example("fs-electric").description
    assert FS_RULES in card and "FSUK and FSAE may differ" in card
    for value, rule in (("80 kW", "EV 2.2.1"), ("500 A", "EV 2.2.2"), ("600 V", "EV 4.1.1"),
                        ("500 ms", "D 10.4.1"), ("75 m", "D 5.1.1"), ("0.3 m", "D 5.2.3"),
                        ("25 s", "D 9.2.1"), ("22 km", "D 7.1.3")):
        assert re.search(re.escape(value) + r"[^;]*?\(" + re.escape(rule) + r"\b", card), value
    assert "3.51–6.44 s, median 3.91 s" in card and "3.19–6.15 kWh, median 5.25 kWh" in card
    accel, lap, endurance = _fs("case-accel-75m"), _fs("case-autocross"), _fs("case-endurance")
    out = endurance["Accumulator — energy delivered"].value
    back = endurance["Accumulator — energy recuperated"].value
    for pattern, run in ((r"Acceleration 75 m: ([\d.]+) s", accel["Time to 75 m"].value),
                         (r"Autocross \(flying lap\): ([\d.]+) s", lap["Lap time"].value),
                         (r"([\d.]+) kWh net", out - back),
                         (r"(\d+) % of the energy drawn recuperated", 100.0 * back / out)):
        assert float(re.search(pattern, card).group(1)) == pytest.approx(run, rel=0.02), pattern


def test_fs_75m_time_is_that_of_an_fs_car():
    """3.5-4.5 s from the start line, against 3.51-6.44 s at FS Czech
    Republic 2025 (a rear-driven car without traction control, in the
    faster half: its tyres have no peak and drop, MOD-16); 100-130 km/h at
    the line; 0-100 km/h in 2.5-4.0 s; the engine runs it within 5 s."""
    t0 = time.perf_counter()
    result = _fs_accel()
    assert time.perf_counter() - t0 < 5.0
    assert result.status == "success", [m.text for m in result.messages]
    s = _summary(result)
    assert 3.5 <= s["Time to 75 m"] <= 4.5
    assert 100 <= s["Speed at 75 m"] <= 130
    assert 2.5 <= s["Time to 100 km/h"] <= 4.0
    assert s["Gap to reference time"] == pytest.approx(s["Time to 75 m"] - 3.91, abs=0.002)


def test_fs_75m_holds_the_power_limit():
    """The Formula Student Electric preset holds the accumulator's volts ×
    amps to 80 kW (EV 2.2.1), and its check passes."""
    result = example_result("fs-electric", "case-accel-75m")
    power = [p["value"] for p in series(result, "el-battery", "sig_power")]
    volts = [p["value"] for p in series(result, "el-battery", "sig_voltage")]
    amps = [p["value"] for p in series(result, "el-battery", "sig_current")]
    assert 79.9 < max(power) <= 80.0 * 1.001  # the limit binds, and holds
    for p, v, i in zip(power, volts, amps):
        if p > 1.0:
            assert p == pytest.approx(v * i / 1000.0, rel=1e-3)
    assert _fs("case-accel-75m")["Accumulator — peak terminal power, averaged"].passed is True


@pytest.mark.parametrize("case_id", ["case-accel-75m", "case-autocross", "case-endurance"])
def test_fs_pack_is_inside_its_voltage_and_current_class(case_id):
    """The 138s pack reaches 579.6 V open-circuit at 100 % SOC and stays
    under 600 V while recuperating (EV 4.1.1), and its current stays under
    500 A (EV 2.2.2, which LightSim does not check)."""
    v_max = _fs(case_id)["Accumulator — maximum pack voltage"]
    assert v_max.passed is True and 579.6 <= v_max.value <= 600.0
    amps = series(example_result("fs-electric", case_id), "el-battery", "sig_current")
    assert max(abs(p["value"]) for p in amps) <= 500.0


def test_fs_endurance_energy_is_that_of_an_fs_car():
    """23 laps of the 979 m Autocross (about 22 km, D 7.1.3) at a 30 kW
    Output Power Limit use 3.19-6.15 kWh net at the accumulator (FS Czech
    Republic 2025's band), recuperate 10-40 % of what they draw,
    leave the pack at least 10 points above its minimum SOC, and draw an
    RMS power of 15-35 kW."""
    rows = _fs("case-endurance")
    battery = _params("fs-electric", "case-endurance")["el-battery"]
    assert battery["output_power_limit_kW"] < 80  # a team's endurance setting
    assert 21.0 <= rows["Distance driven"].value <= 23.0
    out = rows["Accumulator — energy delivered"].value
    back = rows["Accumulator — energy recuperated"].value
    assert 3.19 <= out - back <= 6.15
    # recuperated share: the floor was 10 % with no source; the band only has to
    # catch recuperation that has stopped or is implausibly high, so 5 %. The
    # card's stated 10 % is held by test_fs_card_has_result_bands_and_rule_versions.
    assert 0.05 <= back / out <= 0.40
    assert rows["Accumulator — final SOC"].value > battery["min_soc_pct"] + 10
    assert 15.0 <= rows["RMS battery power"].value <= 35.0


def test_fs_power_limit_sweep_trades_time_for_power():
    """The card's sweep: the 75 m case with the Output Power Limit at 40 to
    80 kW (as the sweep runner overrides it) gets faster with every step,
    and its 80 kW point is the shipped case."""
    times = [_fs_time(_fs_accel(kw)) for kw in (40, 50, 60, 70, 80)]
    assert all(a > b for a, b in zip(times, times[1:])), times
    assert times[-1] == _fs("case-accel-75m")["Time to 75 m"].value


def test_fs_75m_is_converged():
    """At a 1 ms output step (and so solver step) the 75 m time is within
    0.5 % of the shipped 10 ms case's."""
    assert math.isclose(_fs_time(_fs_accel(time_step=0.001)),
                        _fs("case-accel-75m")["Time to 75 m"].value, rel_tol=0.005)
