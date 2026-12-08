"""A gear shift is a rigid, instantaneous engagement: the speeds jump to the
new ratio keeping the angular (and, through tyres that grip, linear)
momentum, so kinetic energy can only be lost, and the energy books hold
what the speeds hold, the loss being the gearbox's (its 'gear shifts'
term). Before, the shift kept one part's speed and set the others from the
new ratio: with the load on a shaft an upshift made the load jump from
67.5 to 115.8 rad/s and the run ended with 1683 kJ of kinetic energy for
the 1085 kJ the motor gave, while the books said 1086 kJ were stored."""
from __future__ import annotations

import math

import pytest
from helpers import conn, dbc, el, project, series

from app.solver import simulate

RPM = 60.0 / (2.0 * math.pi)
KWH = 3.6e6
J1, J2, T = 0.05, 135.0, 200.0  # motor rotor, load, motor torque (benchmarks' mech_gear_change)


def _motor(n_max: float = 20000.0) -> list:
    flat = {"0": T, f"{n_max:g}": T}
    zero = {"0": 0.0, f"{T:g}": 0.0}
    return [el("src", "electric.voltage_source", "Supply", voltage_V=400.0),
            el("bus", "electric.node", "Bus"),
            el("mot", "motor.emotor", "E-Motor", inertia_kgm2=J1,
               full_load_torque={"100": flat, "1000": flat},
               power_loss={"0": zero, f"{n_max:g}": zero},
               drag_torque={"0": 0.0, f"{n_max:g}": 0.0}, max_speed_rpm=n_max),
            el("dem", "signal.constant", "Demand", value=1.0)]


def _gear_profile(first: float, second: float, at: float) -> str:
    return f"0:{first}; {at - 1e-7!r}:{first}; {at - 1e-7!r}:{second}"


def _rotational(i1: float, i2: float, t_shift: float = 4.0, duration: float = 8.0):
    """E-Motor → lossless two-speed Gearbox → Propeller of zero torque (J2)."""
    elements = _motor() + [
        el("gb", "mech.gearbox", "Gearbox", ratios={"1": i1, "2": i2}, efficiency_pct=100,
           inertia_in_kgm2=0, inertia_out_kgm2=0),
        el("load", "propulsion.propeller", "Load", torque_ref_Nm=0, inertia_kgm2=J2),
        el("gear", "signal.driving_task", "Gear", profile=_gear_profile(1, 2, t_shift)),
    ]
    connections = [conn(1, "src", "pos", "bus", "t1"), conn(2, "bus", "t2", "mot", "pos"),
                   conn(3, "mot", "shaft", "gb", "flange_in"),
                   conn(4, "gb", "flange_out", "load", "shaft")]
    databus = [dbc(1, "dem", "sig_out", "mot", "sig_demand_in"),
               dbc(2, "gear", "sig_demand", "gb", "sig_gear_in")]
    return project(elements, connections, databus, duration=duration, time_step=0.01)


def _speeds(result, el_id: str) -> dict[float, float]:
    return {round(p["t"], 6): p["value"] / RPM for p in series(result, el_id, "sig_speed")}


def _books(result) -> dict:
    return {f.label: f for f in result.partEnergy}


@pytest.mark.parametrize("i1, i2", [(12.0, 7.0), (7.0, 12.0)])  # up, then down
def test_a_shift_keeps_the_angular_momentum_and_books_the_energy_it_loses(i1, i2):
    r = simulate(_rotational(i1, i2), "case")
    w1, w2 = _speeds(r, "mot"), _speeds(r, "load")
    # the gear changes at t_s = 4 s − 1e-7 s (the profile's step), so the
    # 4.0 s point is just after it. Before the shift the motor's constant
    # torque spins both up; at the shift the load's J2 ω2 + i2 J1 ω1 is kept
    t_s = 4.0 - 1e-7
    before = T * i1 * t_s / (J2 + i1 * i1 * J1)
    assert w2[3.99] == pytest.approx(before * 3.99 / t_s, rel=1e-9)
    after = (J2 + i1 * i2 * J1) * before / (J2 + i2 * i2 * J1)
    rate = T * i2 / (J2 + i2 * i2 * J1)
    assert w2[4.0] == pytest.approx(after + rate * (4.0 - t_s), rel=1e-9)
    assert w2[8.0] == pytest.approx(after + rate * (8.0 - t_s), rel=1e-9)
    assert w1[8.0] == pytest.approx(i2 * w2[8.0], rel=1e-12)
    # kinetic energy is lost, never made, up- and downshifting, and the
    # gearbox books it as its loss
    lost = 0.5 * (J2 + i1 * i1 * J1) * before ** 2 - 0.5 * (J2 + i2 * i2 * J1) * after ** 2
    assert lost > 0
    books = _books(r)
    gb = books["Gearbox"]
    assert gb.terms["gear shifts"] * KWH == pytest.approx(lost, rel=1e-6)
    assert gb.losses * KWH == pytest.approx(lost, rel=1e-6)
    # the rotating parts' books hold what the speeds hold
    held = 0.5 * J1 * w1[8.0] ** 2 + 0.5 * J2 * w2[8.0] ** 2
    assert books["Rotating parts"].stored * KWH == pytest.approx(held, rel=1e-9)


def _geared_vehicle(locked_clutch_engine: bool = False):
    """E-Motor → Gearbox (3.9 → 2.4) → Final Drive → Differential → two
    Wheels under a Vehicle at 40 km/h, the gear stepping up at 1 s; with
    ``locked_clutch_engine`` an idling Engine behind a closed Clutch on the
    gearbox's input, as in the P2 Hybrid Car."""
    elements = _motor(12000.0) + [
        el("veh", "vehicle.body", "Vehicle", initial_speed_kmh=40.0),
        el("gb", "mech.gearbox", "Gearbox", ratios={"1": 3.9, "2": 2.4}),
        el("fd", "mech.final_drive", "Final Drive", ratio=3.4),
        el("diff", "mech.differential", "Differential"),
        el("wl", "propulsion.wheel", "Wheel L", vehicle_load_share_pct=50),
        el("wr", "propulsion.wheel", "Wheel R", vehicle_load_share_pct=50),
        el("gear", "signal.driving_task", "Gear", profile=_gear_profile(1, 2, 1.0)),
    ]
    connections = [conn(1, "src", "pos", "bus", "t1"), conn(2, "bus", "t2", "mot", "pos"),
                   conn(4, "gb", "flange_out", "fd", "flange_in"),
                   conn(5, "fd", "flange_out", "diff", "flange_in"),
                   conn(6, "diff", "flange_out_a", "wl", "shaft"),
                   conn(7, "diff", "flange_out_b", "wr", "shaft")]
    if locked_clutch_engine:
        elements += [el("eng", "engine.combustion", "Engine"), el("cl", "mech.clutch", "Clutch"),
                     el("node", "mech.node", "Node")]
        connections += [conn(8, "eng", "shaft", "cl", "flange_a"),
                        conn(9, "cl", "flange_b", "node", "f1"),
                        conn(10, "mot", "shaft", "node", "f2"),
                        conn(11, "node", "f3", "gb", "flange_in")]
    else:
        connections.append(conn(3, "mot", "shaft", "gb", "flange_in"))
    databus = [dbc(1, "dem", "sig_out", "mot", "sig_demand_in"),
               dbc(2, "gear", "sig_demand", "gb", "sig_gear_in")]
    return project(elements, connections, databus, duration=2.0, time_step=0.01)


def test_through_gripping_tyres_the_vehicle_takes_part_in_the_shift():
    """The tyres grip, so the motor's momentum reaches the Vehicle. A tyre's
    force is bounded, so it passes no impulse: at the upshift the wheels'
    speed jumps with the driveline's, their slip takes up the difference
    (0.43 here) and hands the momentum to the car as it relaxes, back to
    its slip under the new gear's torque within about 50 ms (the older
    engine's tyres passed it at once). The books close on the kinetic energy
    the speeds hold."""
    r = simulate(_geared_vehicle(), "case")
    v = {round(p["t"], 6): p["value"] / 3.6 for p in series(r, "veh", "sig_speed")}
    w = {round(p["t"], 6): p["value"] / RPM for p in series(r, "wl", "sig_speed")}
    mot = _speeds(r, "mot")
    radius = 0.33  # the library's wheel
    # no wheel spin: the tyres' slip (about 3.5 % under the full first-gear
    # torque) carries on through the shift; before, the wheels kept their
    # speed and the motor's momentum was lost
    slip = {t: w[t] * radius / v[t] - 1.0 for t in (0.98, 0.99, 1.05, 1.1, 1.5, 2.0)}
    # no lasting wheel spin: the slip of first gear before, and back under
    # the second gear's (smaller) torque once relaxed
    assert all(0.0 < s < 0.05 for s in slip.values()), slip
    # the motor's momentum went into the car: from 0.99 s to 1.05 s it gained
    # well over what the first gear's own acceleration gives in that time
    assert v[1.05] - v[0.99] > 1.3 * 6.0 * (v[0.99] - v[0.98])
    # the motor's speed meets the new ratio at once
    assert mot[1.0] / w[1.0] == pytest.approx(2.4 * 3.4, rel=1e-9)
    assert mot[1.01] / w[1.01] == pytest.approx(2.4 * 3.4, rel=1e-9)
    books = _books(r)
    assert books["Gearbox"].terms["gear shifts"] > 0
    for f in r.partEnergy:  # every part's books close
        assert f.energyIn - f.energyOut - f.losses - f.stored == pytest.approx(0.0, abs=1e-9)


def test_an_engine_behind_a_closed_clutch_keeps_its_speed_and_the_clutch_slips():
    """A clutch's torque is limited, so it passes no impulse: at the shift
    the engine keeps its speed and the clutch slips at its torque until the
    engine meets the new input speed, then sticks again (its heat is the
    clutch's loss). Before the clutch stuck in the step its slip passed
    through zero, it overshot at the 10 ms step and rang from one side to
    the other for the rest of this run."""
    r = simulate(_geared_vehicle(locked_clutch_engine=True), "case")
    eng, mot = _speeds(r, "eng"), _speeds(r, "mot")
    slip = {round(p["t"], 6): p["value"] / RPM for p in series(r, "cl", "sig_slip_speed")}
    torque = {round(p["t"], 6): p["value"] for p in series(r, "cl", "sig_torque")}
    # stuck: no slip but the round-off the integrator holds it to
    assert abs(slip[0.99]) < 1e-9  # stuck before the shift
    assert eng[1.01] > mot[1.01] + 30.0  # the engine kept its speed, the input dropped
    assert torque[1.01] == pytest.approx(300.0)  # slipping at its whole torque
    stuck = next(t for t in sorted(slip) if t > 1.0 and abs(slip[t]) < 1e-9)
    assert stuck < 1.2 and all(abs(slip[t]) < 1e-9 for t in slip if t >= stuck)  # for good
    books = _books(r)
    assert books["Clutch"].losses > 0 and books["Gearbox"].terms["gear shifts"] > 0


def test_the_hybrid_started_at_speed_is_in_its_own_gear_from_the_first_step():
    """The hybrid example's control script started in gear 1 whatever the
    speed and shifted one gear a call: from 100 km/h its first point was in
    2nd at 6941 1/min, the next in 6th at 1993. It now starts in the gear
    its shift map holds at the starting speed (from rest: 1st, as before)."""
    import re

    from app.schemas import SimCase
    from app.storage import load_example

    p = load_example("hybrid-car")
    code = next(e for s in p.systems for e in s.elements if e.id == "el-hcu").parameterOverrides["code"]
    up = [float(u) for u in re.search(r"^UP = \(([^)]*)\)", code, re.M).group(1).split(",")]
    p.cases.append(SimCase(id="at-100", name="At 100 km/h", duration=1.0, timeStep=0.1, kind="cycle",
                           chargeBalance=False,
                           parameterOverrides={"el-task": {"profile": "0:100; 1:100", "cycle": ""},
                                               "el-vehicle": {"initial_speed_kmh": 100.0}}))
    r = simulate(p, "at-100")
    gear = series(r, "el-hcu", "gear")
    rpm = [x["value"] for x in series(r, "el-hcu", "motor_rpm")]
    # the shift map's gear at 100 km/h: one more than the upshift speeds below it
    assert gear[0]["t"] == 0.0 and gear[0]["value"] == 1 + sum(100.0 > u for u in up) == 6
    assert all(x["value"] == 6 for x in gear)
    assert max(rpm) - min(rpm) < 0.01 * min(rpm)  # no jump: 2025 to 2024 1/min
