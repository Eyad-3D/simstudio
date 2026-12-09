"""Data Checks that catch models which would run 'successfully' but wrongly."""
import copy
import re

import pytest
from fastapi.testclient import TestClient
from helpers import bev_axle, conn, dbc, el, project
from test_broken_models import EXAMPLES, faults

from app.library import load_library
from app.main import app
from app.schemas import Connection, Project, SimCase
from app.storage import load_example
from app.validation import run_blockers, validate_project

client = TestClient(app)


def _errors(project):
    return [c.text for c in validate_project(project) if c.level == "error"]


# ---- defect 6 (app pass 2): an emptied cell in a two-axis map --------------------------

def _loss_map(proj):
    motor = next(e for s in proj.systems for e in s.elements if e.componentDefId == "motor.emotor")
    lib = {c.id: c for c in load_library()}["motor.emotor"]
    table = copy.deepcopy(motor.parameterOverrides.get(
        "power_loss", next(p.default for p in lib.parameters if p.key == "power_loss")))
    return motor, table


def test_an_emptied_cell_in_a_two_axis_map_is_named_by_data_checks():
    proj = load_example("bev-car")
    motor, table = _loss_map(proj)
    assert not [c for c in validate_project(proj) if "empty" in c.text]
    first = sorted(table, key=float)[0]
    low = sorted(table[first], key=float)[0]
    del table[first][low]  # Delete on a cell, or a paste that grew the table
    motor.parameterOverrides["power_loss"] = table
    found = [c for c in validate_project(proj) if "empty" in c.text]
    assert len(found) == 1 and found[0].level == "warning" and found[0].paramKey == "power_loss"
    assert found[0].text.startswith(f"'{motor.label}.Power Loss (Motor + Inverter)': 1 cell is empty: at Speed {float(first):g} ")
    assert f"Torque {float(low):g}" in found[0].text and "Fill the empty cells in" in found[0].fix


# ---- UX-37: two signals wired into one input ----------------------------------------

def test_two_sources_on_one_input_is_an_error_naming_both_links():
    proj = load_example("bev-car")
    proj.dataBusConnections.append(dbc(99, "el-vehicle", "sig_speed", "el-driver", "sig_target_in"))
    errors = [e for e in _errors(proj) if "sources" in e]
    assert errors == [
        "'Driver.Target Speed' has 2 sources: 'Vehicle Task.Target Speed' and "
        "'Vehicle.Vehicle Speed' — "
        "an input takes one signal and the run would silently use only the last link. "
        "Remove all but one of them."
    ]


def test_the_run_is_refused_instead_of_driving_zero_km():
    proj = load_example("bev-car")
    proj.dataBusConnections.append(dbc(99, "el-vehicle", "sig_speed", "el-driver", "sig_target_in"))
    result = client.post("/api/simulate",
                         json={"project": proj.model_dump(), "caseId": "case-city"}).json()
    assert result["status"] == "failed"
    assert any("2 sources" in m["text"] for m in result["messages"])


def test_fan_in_is_found_across_canvas_wires_and_data_bus_links():
    proj = load_example("hybrid-car")
    # an older file kept a signal link as a canvas wire, input side first
    proj.systems[0].connections.append(Connection(
        id="c-sig", sourceElementId="el-hcu", sourcePortId="soc",
        targetElementId="el-vehicle", targetPortId="sig_speed"))
    errors = [e for e in _errors(proj) if "sources" in e]
    assert len(errors) == 1
    # listed in the order the solver applies them: the last one would win
    assert errors[0].startswith("'Hybrid Control Unit.soc' has 2 sources: 'Vehicle.Vehicle Speed' "
                                "and 'HV Battery.SOC'")


def test_repeated_link_and_fan_out_are_fine():
    proj = load_example("bev-car")
    # the same link twice feeds the input from one source only
    proj.dataBusConnections.append(dbc(98, "el-task", "sig_demand", "el-driver", "sig_target_in"))
    # one output feeding many inputs (brake command → four brakes) is normal
    assert not [e for e in _errors(proj) if "sources" in e]


def test_shipped_examples_have_no_fan_in():
    for name in ("bev-car", "fs-electric", "hybrid-car"):
        assert not [e for e in _errors(load_example(name)) if "sources" in e]


# ---- VAL-01: models that cannot drive must not pass -------------------------------

def _without(name: str, *faults: str) -> Project:
    """The example with elements (and their wires/links), wires or links deleted."""
    d = load_example(name).model_dump()
    for s in d["systems"]:
        s["elements"] = [e for e in s["elements"] if e["id"] not in faults]
        s["connections"] = [c for c in s["connections"] if not set(faults) &
                            {c["id"], c["sourceElementId"], c["targetElementId"]}]
    d["dataBusConnections"] = [c for c in d["dataBusConnections"] if not set(faults) &
                               {c["id"], c["element1Id"], c["element2Id"]}]
    return Project.model_validate(d)


@pytest.mark.parametrize("name, fault, expected", [
    ("bev-car", "el-battery", "E-Motor 'E-Motor' has no power source"),
    ("bev-car", "c-1", "E-Motor 'E-Motor' has no power source"),
    ("bev-car", "el-motor", "The model has no E-Motor or Engine — nothing drives the wheels."),
    ("bev-car", "el-final-drive", "E-Motor 'E-Motor' is not mechanically connected"),
    ("bev-car", "el-diff", "E-Motor 'E-Motor' is not connected to any wheel"),
    ("bev-car", "el-wheel-fl", "'Differential': Flange Out A reaches no wheel"),
    ("bev-car", "db-2", "E-Motor 'E-Motor' has no Traction Command signal"),
    ("bev-car", "db-1", "Driver 'Driver' has no Target Speed signal"),
    ("bev-car", "el-driver", "No Driver follows the Driving Task 'Vehicle Task'"),
    ("bev-car", "el-vehicle", "Wheels present but no Vehicle element"),
    ("hybrid-car", "el-gearbox", "No E-Motor or Engine is connected to the wheels"),
    ("hybrid-car", "el-clutch", "Engine 'Engine' is not mechanically connected"),
    ("hybrid-car", "db-4", "Driver 'Driver' does not command any E-Motor or Engine"),
    ("hybrid-car", "db-6", "Engine 'Engine' has no Throttle signal — it will only idle."),
])
def test_a_model_that_cannot_drive_is_blocked(name, fault, expected):
    errors = _errors(_without(name, fault))
    assert any(e.startswith(expected) for e in errors), errors


@pytest.mark.parametrize("fault, part, port", [
    ("db-1", "el-driver", "sig_target_in"),
    ("db-2", "el-motor", "sig_demand_in"),
    ("db-3", "el-brake-fl", "sig_demand_in"),
])
def test_a_missing_signal_names_its_input_for_problems_to_open_it(fault, part, port):
    # (app pass 2, slow task 1: Problems opens Data Bus Connections at the input)
    found = [c for c in validate_project(_without("bev-car", fault)) if " signal" in c.text]
    assert found and found[0].elementIds[0] == part, found
    assert found[0].portId == port


@pytest.mark.parametrize("name, fault, expected", [
    ("bev-car", "el-brake-rl", "'Wheel RL' is not connected to anything"),
    ("bev-car", "c-3", "'Power Consumer' has nothing connected to its Positive Terminal (+)"),
    ("bev-car", "el-brake-fl", "'Wheel FL' has no brake (3 of 4 wheels have one)"),
    ("bev-car", "db-3", "Brake 'Brake FL' has no Brake Command signal"),
    ("hybrid-car", "db-3", "'Hybrid Control Unit' input 'speed' is not connected"),
    ("hybrid-car", "db-9", "Gearbox 'Gearbox' has no Gear Select signal — it stays in gear 1"),
    ("hybrid-car", "db-8", "Clutch 'Clutch' has no Engagement signal"),
    # the hybrid's battery also feeds its 12 V loads (CON-02), so without its
    # E-Motor it is the control script's speed input that reads 0
    ("hybrid-car", "el-motor", "'Hybrid Control Unit' input 'motor_rpm' is not connected"),
    ("hybrid-car", ("el-motor", "el-aux"), "'HV Battery' supplies nothing"),
])
def test_parts_that_silently_do_nothing_are_warned_about(name, fault, expected):
    checks = validate_project(_without(name, *([fault] if isinstance(fault, str) else fault)))
    assert any(c.level == "warning" and c.text.startswith(expected) for c in checks), \
        [c.text for c in checks]


def test_the_run_is_refused_instead_of_success_with_zero_km():
    # before: status 'success', 0.0 km driven, "All data checks passed"
    proj = _without("bev-car", "el-motor")
    result = client.post("/api/simulate",
                         json={"project": proj.model_dump(), "caseId": "case-city"}).json()
    assert result["status"] == "failed"
    assert any("nothing drives the wheels" in m["text"] for m in result["messages"])


def test_all_clear_says_what_was_and_was_not_checked():
    texts = [c.text for c in validate_project(load_example("bev-car"))]
    assert len(texts) == 1 and texts[0].startswith("All data checks passed: wiring, power supply")
    assert "ready to run" not in texts[0] and "cannot tell whether the results" in texts[0]


def test_a_generator_set_is_not_mistaken_for_a_broken_drive():
    # series hybrid: an engine turns a generator on a shaft with no wheels
    proj = bev_axle()
    proj.systems[0].elements += [
        el("eng", "engine.combustion", "Engine"),
        el("tank", "fuel.tank", "Tank"),
        el("gen", "motor.emotor", "Generator"),
        el("gcmd", "signal.constant", "Generator Cmd", value=-0.3),
        el("thr", "signal.constant", "Throttle", value=0.4),
    ]
    proj.systems[0].connections += [
        conn(40, "eng", "shaft", "gen", "shaft"),
        conn(41, "hvbus", "t2", "gen", "pos"),
    ]
    proj.dataBusConnections += [
        dbc(40, "gcmd", "sig_out", "gen", "sig_demand_in"),
        dbc(41, "thr", "sig_out", "eng", "sig_throttle_in"),
    ]
    assert _errors(proj) == []


def test_a_test_bench_without_a_vehicle_needs_no_wheels():
    # a motor on a dyno brake: no Vehicle, so nothing has to reach a wheel
    proj = project(
        [el("batt", "battery.generic", "Battery"), el("mot", "motor.emotor", "Motor"),
         el("dyno", "mech.brake", "Dyno"), el("cmd", "signal.constant", "Cmd", value=0.5),
         el("load", "signal.constant", "Load", value=0.2)],
        [conn(1, "batt", "pos", "mot", "pos"), conn(2, "mot", "shaft", "dyno", "flange")],
        [dbc(1, "cmd", "sig_out", "mot", "sig_demand_in"),
         dbc(2, "load", "sig_out", "dyno", "sig_demand_in")],
    )
    assert [(c.level, c.text) for c in validate_project(proj) if c.level != "info"] == []


def test_a_locked_differential_may_have_a_free_output():
    proj = bev_axle(locked=True)
    proj.systems[0].elements = [e for e in proj.systems[0].elements if e.id != "whr"]
    proj.systems[0].connections = [c for c in proj.systems[0].connections if c.id != "c6"]
    assert not [e for e in _errors(proj) if "reaches no wheel" in e]


# ---- a coast-down and a gear schedule are valid models, not broken drives ----------

NO_WHEELS = "Vehicle present but no connected wheels — it will not move."
NO_MOTOR = "The model has no E-Motor or Engine — nothing drives the wheels."
NO_DRIVER_FOLLOWS = "No Driver follows the Driving Task 'Gear'"


def _coast_down(speed_kmh: float = 100.0, mode: str = "Coefficients A/B/C", extra=(), links=(),
                **vehicle) -> Project:
    """A Vehicle alone, as a coast-down test has it: no wheels, no motor."""
    return project(
        [el("veh", "vehicle.body", "Vehicle", initial_speed_kmh=speed_kmh, road_load_mode=mode,
            **vehicle), *extra],
        [], list(links), duration=20, time_step=1)


def _levels(proj: Project) -> dict[str, list[str]]:
    found: dict[str, list[str]] = {"error": [], "warning": [], "info": []}
    for c in validate_project(proj):
        found[c.level].append(c.text)
    return found


def test_a_vehicle_with_an_initial_speed_and_nothing_else_may_coast_down():
    found = _levels(_coast_down(100.0))
    assert found["error"] == [] and found["warning"] == []
    # the model's own "it will not move" warning is not repeated either
    assert not any("will not move" in t for t in found["info"])
    assert any("coasts down from its Initial Speed" in t for t in found["info"])
    assert not any("nothing will happen" in t for t in found["info"])


def test_a_coast_down_run_is_not_refused():
    proj = _coast_down(100.0)
    result = client.post("/api/simulate", json={"project": proj.model_dump(),
                                                "caseId": "case"}).json()
    assert result["status"] != "failed", result["messages"]
    assert not any(m["text"].startswith("Data check failed") for m in result["messages"])


def test_a_vehicle_at_rest_with_nothing_to_move_it_is_still_an_error():
    # (the first tutorial's model: its first check, by these very words)
    assert _levels(_coast_down(0.0))["error"] == [NO_WHEELS]
    check = next(c for c in validate_project(_coast_down(0.0)) if c.level == "error")
    assert check.caseId is None and check.elementIds == ["veh"]


@pytest.mark.parametrize("source, params, moves", [
    ("signal.constant", {"value": -4}, True),
    ("signal.constant", {"value": 0}, False),
    ("signal.constant", {"value": 6}, False),
    ("signal.road_profile", {"profile": "0:0; 100:-3; 200:0"}, True),
    ("signal.road_profile", {"profile": "0:0; 100:3; 200:0"}, False),
    ("signal.road_profile", {"profile": "0:0; 200:0"}, False),
    ("signal.lookup", {}, True),  # a block that might say anything
])
def test_a_vehicle_at_rest_moves_only_if_a_slope_can_pull_it_downhill(source, params, moves):
    proj = _coast_down(0.0, extra=[el("slope", source, "Slope", **params)],
                       links=[dbc(1, "slope", "sig_grade" if "road" in source else "sig_out",
                                  "veh", "sig_grade_in")])
    errors = _levels(proj)["error"]
    assert errors == ([] if moves else [NO_WHEELS])


def test_a_case_that_starts_the_vehicle_at_speed_stops_only_the_cases_that_do_not():
    proj = _coast_down(0.0)
    proj.cases = [SimCase(id="rest", name="At rest", duration=10, timeStep=1),
                  SimCase(id="coast", name="From 80", duration=10, timeStep=1,
                          parameterOverrides={"veh": {"initial_speed_kmh": 80}})]
    checks = validate_project(proj)
    errors = [(c.caseId, c.text) for c in checks if c.level == "error"]
    assert errors == [("rest", "Case 'At rest': " + NO_WHEELS.rstrip(".") + ", as the vehicle "
                       "starts at rest with no slope to pull it.")]
    assert [c.text for c in run_blockers(checks, "coast")] == []
    assert len(run_blockers(checks, "rest")) == 1
    # ... and when the model itself starts at speed, a case that sets it back to 0 is the one stopped
    proj = _coast_down(80.0)
    proj.cases = [SimCase(id="rest", name="At rest", duration=10, timeStep=1,
                          parameterOverrides={"veh": {"initial_speed_kmh": 0}}),
                  SimCase(id="coast", name="From 80", duration=10, timeStep=1)]
    checks = validate_project(proj)
    assert [c.caseId for c in checks if c.level == "error"] == ["rest"]
    assert run_blockers(checks, "coast") == []


def test_a_coast_down_with_the_default_road_load_warns_that_only_the_air_slows_it():
    # "Drag and rolling resistance": the wheels carry the rolling resistance, and there are none
    found = _levels(_coast_down(100.0, mode="Drag and rolling resistance"))
    assert found["error"] == []
    assert len(found["warning"]) == 1
    assert "only the air drag slows it" in found["warning"][0]
    assert "Coefficients A/B/C" in next(c.fix for c in validate_project(
        _coast_down(100.0, mode="Drag and rolling resistance")) if c.level == "warning")


def _unpowered_car(speed_kmh: float) -> Project:
    """The axle of bev_axle() with its battery, bus and motor taken away."""
    proj = bev_axle()
    proj.systems[0].elements = [e for e in proj.systems[0].elements
                                if e.id not in ("batt", "hvbus", "mot")]
    proj.systems[0].connections = [c for c in proj.systems[0].connections
                                   if c.id not in ("c1", "c2", "c3")]
    proj.dataBusConnections = [d for d in proj.dataBusConnections if d.id != "db2"]
    next(e for e in proj.systems[0].elements if e.id == "veh").parameterOverrides[
        "initial_speed_kmh"] = speed_kmh
    return proj


def test_a_car_with_wheels_and_no_motor_may_coast_down_from_a_speed():
    found = _levels(_unpowered_car(100.0))
    assert found["error"] == []
    assert any("nothing drives the wheels" in t and "coasts down" in t for t in found["info"])
    assert not any("No Driver element" in t for t in found["warning"])  # nothing to command


def test_a_car_with_wheels_and_no_motor_that_starts_at_rest_is_still_an_error():
    assert _levels(_unpowered_car(0.0))["error"] == [NO_MOTOR]


def test_a_motor_that_does_not_reach_the_wheels_is_an_error_even_at_speed():
    # an initial speed does not excuse a motor and a wheel train that are not joined
    proj = bev_axle()
    proj.systems[0].connections = [c for c in proj.systems[0].connections if c.id != "c3"]
    proj.systems[0].elements = [e if e.id != "veh" else
                                el("veh", "vehicle.body", "Vehicle", initial_speed_kmh=100)
                                for e in proj.systems[0].elements]
    errors = _levels(proj)["error"]
    assert any("is not mechanically connected" in t for t in errors), errors


def _gear_schedule_car(schedule_to: str | None = "gb", demand: bool = True) -> Project:
    """Voltage source -> E-Motor -> Gearbox -> Wheel -> Vehicle with no Driver: a Constant
    commands the motor and a Driving Task sets the gear (the reference suite's gear change)."""
    elements = [
        el("veh", "vehicle.body", "Vehicle", mass_kg=1000),
        el("src", "electric.voltage_source", "Supply", voltage_V=350),
        el("bus", "electric.node", "Bus"),
        el("mot", "motor.emotor", "E-Motor"),
        el("gb", "mech.gearbox", "Gearbox", ratios={"1": 12, "2": 7}),
        el("whl", "propulsion.wheel", "Wheel"),
        el("dem", "signal.constant", "Demand", value=0.5),
        el("gear", "signal.driving_task", "Gear", profile="0:1; 3.99:1; 3.99:2"),
    ]
    connections = [conn(1, "src", "pos", "bus", "t1"), conn(2, "bus", "t2", "mot", "pos"),
                   conn(3, "mot", "shaft", "gb", "flange_in"),
                   conn(4, "gb", "flange_out", "whl", "shaft")]
    databus = []
    if demand:
        databus.append(dbc(1, "dem", "sig_out", "mot", "sig_demand_in"))
    if schedule_to:
        databus.append(dbc(2, "gear", "sig_demand", schedule_to, "sig_gear_in"))
    return project(elements, connections, databus, duration=8, time_step=0.01)


def test_a_driving_task_that_sets_the_gear_needs_no_driver():
    found = _levels(_gear_schedule_car())
    assert found["error"] == []
    assert not any("No Driver" in t for t in found["warning"])  # the demand is wired


def test_a_gear_schedule_may_pass_through_a_lookup_to_the_clutch_or_brake():
    proj = _gear_schedule_car(schedule_to=None)
    proj.systems[0].elements += [el("lut", "signal.lookup", "Lookup"),
                                 el("clu", "mech.clutch", "Clutch")]
    proj.systems[0].connections = [c for c in proj.systems[0].connections if c.id != "c3"] + [
        conn(5, "mot", "shaft", "clu", "flange_a"), conn(6, "clu", "flange_b", "gb", "flange_in")]
    proj.dataBusConnections += [dbc(3, "gear", "sig_demand", "lut", "sig_x_in"),
                                dbc(4, "lut", "sig_out", "clu", "sig_engage_in")]
    assert _levels(proj)["error"] == []


def test_a_driving_task_that_feeds_nothing_still_needs_a_driver():
    errors = _levels(_gear_schedule_car(schedule_to=None))["error"]
    assert len(errors) == 1 and errors[0].startswith(NO_DRIVER_FOLLOWS)
    assert "add a Driver" in errors[0]


def test_a_driving_task_that_feeds_only_a_dead_end_still_needs_a_driver():
    proj = _gear_schedule_car(schedule_to=None)
    proj.systems[0].elements.append(el("lut", "signal.lookup", "Lookup"))  # its output goes nowhere
    proj.dataBusConnections.append(dbc(3, "gear", "sig_demand", "lut", "sig_x_in"))
    errors = _levels(proj)["error"]
    assert len(errors) == 1 and errors[0].startswith(NO_DRIVER_FOLLOWS)


def test_a_second_driving_task_with_no_driver_to_follow_it_is_the_one_named():
    proj = _gear_schedule_car()
    proj.systems[0].elements.append(el("speed", "signal.driving_task", "Speed Profile"))
    errors = _levels(proj)["error"]
    assert len(errors) == 1 and errors[0].startswith(
        "No Driver follows the Driving Task 'Speed Profile'")


def test_a_gear_schedule_does_not_excuse_a_motor_with_no_command():
    errors = _levels(_gear_schedule_car(demand=False))["error"]
    assert errors == ["E-Motor 'E-Motor' has no Traction Command signal — it will never "
                      "produce torque."]


def test_a_driving_task_that_commands_the_motor_itself_is_as_before():
    proj = _gear_schedule_car(schedule_to=None)
    proj.dataBusConnections = [dbc(1, "gear", "sig_demand", "mot", "sig_demand_in")]
    assert _levels(proj)["error"] == []


def test_the_no_driver_note_stays_where_the_commands_are_not_wired():
    proj = _gear_schedule_car(demand=False)
    assert any(c.text.startswith("No Driver element") and c.level == "warning"
               for c in validate_project(proj))


# ---- VAL-01: implausible parameters (warnings quoting the numbers) -------------------

@pytest.mark.parametrize("element, key, value, expected", [
    ("el-vehicle", "mass_kg", 180_000, "has a mass of 180000 kg, outside the range"),
    ("el-battery", "capacity_kWh", 0.05, "has a capacity of 0.05 kWh, too small"),
    ("el-consumer", "power_kW", 250, "draws a constant 250 kW"),
    ("el-final-drive", "ratio", 97, "has a ratio of 97, far above"),
    ("el-battery", "initial_soc_pct", 4, "starts at 4 % SOC, at or below its minimum of 4 %"),
])
def test_implausible_parameters_are_warned_about(element, key, value, expected):
    proj = load_example("bev-car")
    target = next(e for e in proj.systems[0].elements if e.id == element)
    target.parameterOverrides[key] = value
    new = [c for c in validate_project(proj) if c.level != "info"]
    assert len(new) == 1 and new[0].level == "warning" and expected in new[0].text, new


@pytest.mark.parametrize("key, value, expected", [
    ("coulombic_efficiency_pct", 0,
     "Coulombic Efficiency of 'HV Battery Pack' must be above 0 and at most 100 % — got 0."),
    ("coulombic_efficiency_pct", 101,
     "Coulombic Efficiency of 'HV Battery Pack' must be above 0 and at most 100 % — got 101."),
    ("capacity_Ah", -1,
     "Charge Capacity of 'HV Battery Pack' must be at least 0 and at most 100000 Ah — got -1."),
    ("capacity_Ah", 0, None),
])
def test_battery_charge_parameters_are_range_checked(key, value, expected):
    """MOD-38: 0 % would divide by zero and over 100 % would create energy;
    a Charge Capacity of 0 means 'from the Usable Capacity'."""
    proj = load_example("bev-car")
    next(e for e in proj.systems[0].elements if e.id == "el-battery").parameterOverrides[key] = value
    errors = _errors(proj)
    if expected is None:
        assert errors == []
    else:
        assert len(errors) == 1 and errors[0].startswith(expected), errors


@pytest.mark.parametrize("cells, flagged", [(150, True), (140, False)])
def test_voltage_class_data_check(cells, flagged):
    """MOD-39: a pack whose open-circuit voltage at 100 % SOC is above its
    Voltage Class is flagged before the run (150 × 4.2 V = 630 V against
    600 V); 140 cells (588 V) are not."""
    proj = load_example("bev-car")
    bat = next(e for e in proj.systems[0].elements if e.id == "el-battery")
    cell = {0: 3.0, 10: 3.45, 50: 3.7, 100: 4.2}
    bat.parameterOverrides.update(voltage_class_V=600,
                                  ocv_table={str(k): round(v * cells, 3) for k, v in cell.items()})
    hits = [c for c in validate_project(proj) if "Voltage Class" in c.text]
    if flagged:
        assert len(hits) == 1 and hits[0].level == "warning", hits
        assert "630 V" in hits[0].text and "600 V" in hits[0].text
    else:
        assert hits == []


@pytest.mark.parametrize("key, value, expected", [
    ("output_power_limit_kW", -5, "Output Power Limit of 'HV Battery Pack' must be at least 0 kW — got -5."),
    ("power_limit_margin_pct", 150,
     "Power Limit Margin of 'HV Battery Pack' must be at least 0 and at most 100 % — got 150."),
    ("power_limit_window_s", -1,
     "Power Check Window of 'HV Battery Pack' must be at least 0 and at most 60 s — got -1."),
    ("voltage_class_V", -600, "Voltage Class of 'HV Battery Pack' must be at least 0 V — got -600."),
    ("output_power_limit_kW", 80, None),
])
def test_power_limit_parameters_are_range_checked(key, value, expected):
    proj = load_example("bev-car")
    next(e for e in proj.systems[0].elements if e.id == "el-battery").parameterOverrides[key] = value
    errors = _errors(proj)
    if expected is None:
        assert errors == []
    else:
        assert len(errors) == 1 and errors[0].startswith(expected), errors


def test_wheel_load_shares_must_add_up():
    proj = load_example("bev-car")
    for e in proj.systems[0].elements:
        if e.componentDefId == "propulsion.wheel":
            e.parameterOverrides["vehicle_load_share_pct"] = 5
    new = [c.text for c in validate_project(proj) if c.level != "info"]
    assert len(new) == 1 and new[0].startswith("Wheel load shares add up to 20 %, not 100 %")


# ---- MOD-40: vehicle geometry --------------------------------------------------------

@pytest.mark.parametrize("values, level, expected", [
    ({"cg_height_m": 0.3, "untag": True}, "error",
     "Vehicle 'Vehicle' has a Centre of Gravity Height of 0.3 m, but all its wheels are on the "
     "Front axle, so no load can shift between axles. Set Axle to Rear on the rear wheels."),
    ({"cg_height_m": 0.3, "all_rear": True}, "error",
     "Vehicle 'Vehicle' has a Centre of Gravity Height of 0.3 m, but all its wheels are on the "
     "Rear axle, so no load can shift between axles. Set Axle to Front on the front wheels."),
    ({"cg_height_m": 30, "wheelbase_m": 1.55}, "warning",
     "Vehicle 'Vehicle' has a Centre of Gravity Height of 30 m, above its Wheelbase of 1.55 m"),
    ({"wheelbase_m": 0}, "error", "Wheelbase of 'Vehicle' must be above 0 m — got 0."),
    ({"aero_balance_front_pct": 120}, "error",
     "Front Aero Balance of 'Vehicle' must be at least 0 and at most 100 % — got 120."),
    ({"cg_height_m": -0.1}, "error",
     "Centre of Gravity Height of 'Vehicle' must be at least 0 m — got -0.1."),
    ({"cg_height_m": 0.55, "downforce_cza_m2": -0.5}, None, None),  # tagged, lift allowed
])
def test_vehicle_geometry_data_checks(values, level, expected):
    """A CG height needs wheels on both axles (the examples' are tagged by
    their labels; untagged wheels count as Front); a height above the
    wheelbase is most likely the wrong unit."""
    proj = load_example("bev-car")
    values = dict(values)
    untag, all_rear = values.pop("untag", False), values.pop("all_rear", False)
    for e in proj.systems[0].elements:
        if e.id == "el-vehicle":
            e.parameterOverrides.update(values)
        elif untag and e.componentDefId == "propulsion.wheel":
            del e.parameterOverrides["axle"]
        elif all_rear and e.componentDefId == "propulsion.wheel":
            e.parameterOverrides["axle"] = "Rear"
    new = [c for c in validate_project(proj) if c.level != "info"]
    if expected is None:
        assert new == []
    else:
        assert len(new) == 1 and new[0].level == level and new[0].text.startswith(expected), new
        assert new[0].elementId == "el-vehicle"
        if "axle" in expected:  # Problems also points at the wheels to re-tag
            assert set(new[0].elementIds) == {"el-vehicle", *WHEELS}


# ---- MOD-11: road load counted once, and the Ambient's air -------------------------

@pytest.mark.parametrize("mode, included, warned", [
    ("Coefficients A/B/C", False, True),
    ("Coefficients A/B/C", True, False),
    ("Drag and rolling resistance", False, False),
])
def test_road_load_double_count_warning(mode, included, warned):
    """Coast-down coefficients hold the axle's drag; its lossy gears would
    count it again (the BEV's Final Drive is 98 %)."""
    proj = load_example("bev-car")
    next(e for e in proj.systems[0].elements if e.id == "el-vehicle").parameterOverrides.update(
        road_load_mode=mode, abc_include_driveline_losses=included)
    new = [c.text for c in validate_project(proj) if c.level != "info"]
    if warned:
        assert len(new) == 1 and "'Final Drive' 98 %" in new[0], new
        assert "Tick 'Coefficients Include Driveline Losses'" in new[0]
    else:
        assert new == []


@pytest.mark.parametrize("mode, warned", [("Coefficients A/B/C", True),
                                           ("Drag and rolling resistance", False)])
def test_negative_road_load_coefficients_warn(mode, warned):
    """A negative A or C drives the car instead of holding it back (a
    negative B is real: EPA lists some)."""
    proj = load_example("bev-car")
    next(e for e in proj.systems[0].elements if e.id == "el-vehicle").parameterOverrides.update(
        road_load_mode=mode, road_load_a_N=-50, road_load_b_N_per_kmh=-0.5,
        road_load_c_N_per_kmh2=-0.03)
    new = [c.text for c in validate_project(proj) if c.level != "info"]
    assert new == (["Vehicle 'Vehicle' has a road-load A of -50 N and C of -0.03 N/(km/h)² — a "
                    "negative A or C pushes the car along, so it speeds up when it coasts. "
                    "Check the sign."] if warned else [])


def _with_ambients(*values):
    proj = load_example("bev-car")
    # these Ambients only (the example has one of its own since CON-30)
    proj.systems[0].elements = [e for e in proj.systems[0].elements
                                if e.componentDefId != "boundary.ambient"]
    proj.systems[0].elements += [
        el(f"amb{i}", "boundary.ambient", f"Ambient {i}", temperature_C=t, pressure_kPa=p)
        for i, (t, p) in enumerate(values)]
    return [(c.level, c.text) for c in validate_project(proj) if c.level != "info"]


@pytest.mark.parametrize("values, expected", [
    ([(20, 101.325)], []),
    ([(20, 101.325), (35, 85)],
     [("warning", "Only the first Ambient ('Ambient 0') sets the air density; "
                  "the others are ignored.")]),
    ([(20, 101.325), (20, 1.013)],  # an unused Ambient's air sets no density
     [("warning", "Only the first Ambient ('Ambient 0') sets the air density; "
                  "the others are ignored.")]),
    ([(20, 1.013)], [("warning", "'Ambient 0' has a pressure of 1.013 kPa (50 to 110 kPa is "
                                 "usual; 1 bar = 100 kPa), which gives the Vehicle's drag an air "
                                 "density of 0.012 kg/m³ — check the value and its unit.")]),
    ([(293.15, 101.325)], [("warning", "'Ambient 0' has a temperature of 293.15 °C (-60 to 60 °C "
                                       "is usual), which gives the Vehicle's drag an air density "
                                       "of 0.623 kg/m³ — check the value and its unit.")]),
    ([(20, 0)], [("error", "Pressure of 'Ambient 0' must be above 0 kPa — got 0.")]),
    ([(-300, 101.325)], [("error", "Temperature of 'Ambient 0' must be above -273.15 and at most "
                                   "1000 °C — got -300.")]),
])
def test_ambient_checks(values, expected):
    assert _with_ambients(*values) == expected


# ---- UX-10 / LRN-05: the catalogue's limits are the ones Data Checks use -----------

LIMITED = [(c.id, p) for c in load_library() for p in c.parameters
           if p.type == "number" and (p.minimum, p.exclusiveMinimum, p.maximum) != (None,) * 3]


def _range_errors(cid: str, pdef, value) -> list[str]:
    values = {pdef.key: value}
    if pdef.showIf is not None:  # with the setting that shows it: a hidden value breaks no limit
        values[pdef.showIf.key] = pdef.showIf.values[0]
    proj = project([el("x", cid, "X", **values)], [], [])
    return [c.text for c in validate_project(proj) if c.level == "error" and " of 'X' " in c.text]


@pytest.mark.parametrize("cid, pdef", LIMITED, ids=[f"{c}.{p.key}" for c, p in LIMITED])
def test_every_catalog_limit_is_checked(cid, pdef):
    """A value just outside a parameter's limits in components.json is one
    error that says what is allowed; the edges and the default are fine."""
    outside, edges = [], [pdef.minimum, pdef.maximum]
    if pdef.exclusiveMinimum is not None:
        outside.append(pdef.exclusiveMinimum)
    if pdef.minimum is not None:
        outside.append(pdef.minimum - 0.0001)
    if pdef.maximum is not None:
        outside.append(pdef.maximum + 1)
    name = pdef.label.split(" (")[0]
    for v in outside:
        assert _range_errors(cid, pdef, v) == [
            f"{name} of 'X' {pdef.range_problem(v)} — got {v:g}."]
    for v in (pdef.default, *(e for e in edges if e is not None)):
        assert _range_errors(cid, pdef, v) == []
    assert _range_errors(cid, pdef, "abc") == [f"{name} of 'X' is not a number."]


def test_a_case_override_keeps_to_the_limits_too():
    """A case cannot run on an Initial SOC of 150 %: its own values are
    checked like the part's, and the fix line says where to change them."""
    proj = load_example("bev-car")
    case = proj.cases[0]
    case.parameterOverrides["el-battery"] = {"initial_soc_pct": 150, "capacity_kWh": 70}
    errors = [(c.text, c.elementIds, c.fix, c.caseId, c.paramKey)
              for c in validate_project(proj) if c.level == "error"]
    # (its key: the Problems row opens the part's window there, with the case active)
    assert errors == [(f"Initial SOC of 'HV Battery Pack' in case '{case.name}' must be above 0 "
                       "and at most 100 % — got 150.", ["el-battery"],
                       "Change or remove the override in Cases & Parameters.", case.id,
                       "initial_soc_pct")]
    result = client.post("/api/simulate",
                         json={"project": proj.model_dump(), "caseId": case.id}).json()
    assert result["status"] == "failed" and "150" in result["messages"][0]["text"]


# ---- a case's own errors stop only that case ------------------------------------------

def _blockers(proj, case_id):
    return [c.text for c in run_blockers(validate_project(proj), case_id)]


def test_an_error_about_one_case_stops_only_that_case():
    """The FS example with a Cycle case added: the Driver's unwired Target
    Speed stops the Cycle case only, not the acceleration test or the lap
    cases, which do not read it; the error names the case."""
    proj = load_example("fs-electric")
    proj.cases.append(SimCase(id="case-new", name="Case 4", duration=10, timeStep=0.1))
    checks = validate_project(proj)
    target = [c for c in checks if "Target Speed" in c.text and c.level == "error"]
    assert [(c.text, c.caseId) for c in target] == [(
        "Driver 'Driver' has no Target Speed signal, which case 'Case 4' (Cycle) reads — it "
        "will hold 0 km/h, so the vehicle will not move.", "case-new")]
    for other in ("case-accel-75m", "case-autocross", "case-endurance"):
        assert run_blockers(checks, other) == []
    refused = client.post("/api/simulate",
                          json={"project": proj.model_dump(), "caseId": "case-new"}).json()
    assert refused["status"] == "failed"
    assert refused["messages"][0]["text"] == "Data check failed: " + target[0].text


def test_one_error_for_the_model_when_every_case_reads_the_target():
    proj = load_example("bev-car")
    proj.dataBusConnections = [d for d in proj.dataBusConnections
                               if (d.element2Id, d.port2Id) != ("el-driver", "sig_target_in")]
    target = [c for c in validate_project(proj) if "Target Speed signal" in c.text]
    assert [(c.text, c.caseId) for c in target] == [(
        "Driver 'Driver' has no Target Speed signal — it will hold 0 km/h, so the vehicle "
        "will not move.", None)]


def test_a_lap_case_s_problems_stop_only_the_lap_case():
    """A Lap case in the hybrid example (which a lap case refuses: it has an
    engine and a clutch) or in the BEV example before it has a Race Track:
    the errors stop that case, the drive cycles still run."""
    proj = load_example("hybrid-car")
    proj.systems[0].elements.append(el("trk", "track.lap", "Race Track"))
    proj.cases.append(SimCase(id="case-lap", name="Lap", duration=600, timeStep=1, kind="lap"))
    assert any("Combustion Engine" in t for t in _blockers(proj, "case-lap"))
    assert _blockers(proj, "case-udds") == []

    proj = load_example("bev-car")
    proj.cases.append(SimCase(id="case-lap", name="Lap", duration=600, timeStep=1, kind="lap"))
    assert _blockers(proj, "case-lap") == [
        "Case 'Lap': A lap case needs a Race Track: add one from Vehicle & road and choose "
        "its layout."]
    assert _blockers(proj, "case-city") == []


def test_a_case_s_out_of_range_value_stops_only_that_case():
    proj = load_example("bev-car")
    proj.cases[1].parameterOverrides["el-battery"] = {"initial_soc_pct": 150}
    assert len(_blockers(proj, proj.cases[1].id)) == 1
    assert _blockers(proj, proj.cases[0].id) == []


def test_a_case_s_drive_cycle_this_version_does_not_have_is_an_error():
    """A case's own Drive Cycle that this version does not include (from a
    project saved by a newer build) is a Data Checks error of that case, as
    one set on the part is, instead of a run that fails."""
    proj = load_example("bev-car")
    case = next(c for c in proj.cases if c.name == "WLTC Class 3b")
    case.parameterOverrides["el-task"]["cycle"] = "jc08"
    found = [c for c in validate_project(proj) if c.level == "error"]
    assert [(c.caseId, c.elementIds) for c in found] == [(case.id, ["el-task"])]
    assert found[0].text == (
        "Case 'WLTC Class 3b': Driving Task 'Vehicle Task' uses the drive cycle 'jc08', which "
        "this version of LightSim does not include.")
    assert "Cases & Parameters" in found[0].fix
    refused = client.post("/api/simulate",
                          json={"project": proj.model_dump(), "caseId": case.id}).json()
    assert refused["status"] == "failed"
    assert refused["messages"][0]["text"].startswith("Data check failed: Case 'WLTC Class 3b'")
    assert _blockers(proj, "case-city") == []


# ---- UX-09: every problem names its parts and says what to do ---------------------

# words of a check text that already say what to do (it then needs no fix line)
ADVICE = re.compile(r"\b(wire|connect|remove|give|set them|lower|extend|tick|check the|add a|"
                    r"add one|drag|lock it|fewer)\b", re.I)


def test_every_corpus_problem_names_its_part_and_says_what_to_do():
    """Over the 156 broken models of VAL-01, a Problems row can always show
    its part(s) on the diagram and say how to fix it."""
    unnamed, unadvised = set(), set()
    for name in EXAMPLES:
        for _, d in faults(name):
            for c in validate_project(Project.model_validate(d)):
                if c.level == "info":
                    continue
                if not c.elementIds or c.elementId != c.elementIds[0]:
                    unnamed.add(c.text)
                if not c.fix and not ADVICE.search(c.text):
                    unadvised.add(c.text)
    assert unnamed == set()
    assert unadvised == set()


WHEELS = {"el-wheel-fl", "el-wheel-fr", "el-wheel-rl", "el-wheel-rr"}


def _bev(edit) -> list:
    d = load_example("bev-car").model_dump()
    edit(d, d["systems"][0])
    return validate_project(Project.model_validate(d))


def _twin(system: dict, el_id: str) -> None:
    """A copy of `el_id` ('<id>-2'), wired like it."""
    twin = copy.deepcopy(next(e for e in system["elements"] if e["id"] == el_id))
    twin["id"], twin["label"] = f"{el_id}-2", f"{twin['label']} 2"
    system["elements"].append(twin)
    system["connections"] += [{**c, "id": f"{c['id']}-2", "sourceElementId": twin["id"]}
                              for c in system["connections"] if c["sourceElementId"] == el_id]


def _shares(system: dict, pct: float) -> None:
    for e in system["elements"]:
        if e["id"] in WHEELS:
            e["parameterOverrides"]["vehicle_load_share_pct"] = pct


def _drop_vehicle(d: dict, system: dict) -> None:
    system["elements"] = [e for e in system["elements"] if e["id"] != "el-vehicle"]
    d["dataBusConnections"] = [c for c in d["dataBusConnections"]
                               if "el-vehicle" not in (c["element1Id"], c["element2Id"])]


@pytest.mark.parametrize("edit, starts, parts", [
    (lambda d, s: _twin(s, "el-vehicle"), "Only one Vehicle element",
     {"el-vehicle", "el-vehicle-2"}),
    (lambda d, s: _twin(s, "el-battery"), "Bus has two batteries",
     {"el-battery", "el-battery-2"}),
    (lambda d, s: _shares(s, 40), "Wheel load shares add up to 160 %", WHEELS),
    (lambda d, s: _shares(s, 0), "Wheel load shares add up to 0 %", WHEELS),
    (_drop_vehicle, "Wheels present but no Vehicle", WHEELS),
    (lambda d, s: d.update(cases=[]), "Project has no simulation case", set()),
], ids=["two Vehicles", "two batteries", "shares 160 %", "shares 0 %", "no Vehicle", "no case"])
def test_global_checks_name_every_part(edit, starts, parts):
    """Checks about the model as a whole select every part involved (a
    Problems row then frames them all); only project-level ones name none."""
    found = [c for c in _bev(edit) if c.text.startswith(starts)]
    assert len(found) == 1, [c.text for c in _bev(edit)]
    check = found[0]
    assert set(check.elementIds) == parts and len(check.elementIds) == len(parts)
    assert check.elementId == (check.elementIds[0] if parts else None)
    assert check.fix or ADVICE.search(check.text)


def test_a_wire_the_diagram_cannot_show_goes_with_its_part():
    """A wire to a part or port that is gone is not drawn, so it cannot be
    clicked: the fix line names the part to delete with it."""
    def edit(d, s):
        s["connections"] += [
            {"id": "c-gone", "sourceElementId": "el-battery", "sourcePortId": "pos",
             "targetElementId": "el-nowhere", "targetPortId": "t1"},
            {"id": "c-port", "sourceElementId": "el-battery", "sourcePortId": "no_such_port",
             "targetElementId": "el-hvbus", "targetPortId": "t1"},
        ]
    fixes = {c.text.split("'")[1]: (c.elementIds, c.fix) for c in _bev(edit) if "references missing" in c.text}
    delete = "delete 'HV Battery Pack' (the wire goes with it) and add it again."
    assert fixes == {"c-gone": (["el-battery"], "The diagram cannot show this wire: " + delete),
                     "c-port": (["el-battery"], "The diagram cannot show this wire: " + delete)}


def test_a_check_about_one_parameter_names_its_key():
    """The Problems list opens the part's window at the parameter: a value out of
    its range and an unreadable table carry the key; a wiring check, none."""
    proj = load_example("bev-car")
    bat = next(e for e in proj.systems[0].elements if e.id == "el-battery")
    bat.parameterOverrides.update(coulombic_efficiency_pct=0, ocv_table="not a table")
    keys = {c.paramKey: c.text for c in validate_project(proj) if c.level == "error"}
    assert set(keys) == {"coulombic_efficiency_pct", "ocv_table"}, keys
    assert "Coulombic Efficiency" in keys["coulombic_efficiency_pct"]
    unwired = [c for c in _bev(lambda d, s: d.update(dataBusConnections=[
        x for x in d["dataBusConnections"] if x["id"] != "db-2"]))
        if "no Traction Command" in c.text]
    assert unwired and all(c.paramKey is None for c in unwired)


def test_a_shaft_with_no_inertia_at_all_is_refused_naming_its_parts():
    """A shaft whose parts together have no inertia: the run cannot work out
    how fast it turns (the new engine refuses it, SINGULAR-LOOP), so Data
    Checks refuse it first, naming the parts; one part with an inertia is
    enough: a brake with none on a wheel with one is a valid model."""
    from app.validation import validate_project

    proj = bev_axle()
    proj.systems[0].elements += [el("brl", "mech.brake", "Brake L", inertia_kgm2=0)]
    proj.systems[0].connections += [conn(40, "whl", "shaft", "brl", "flange")]
    assert not [c for c in validate_project(proj) if "no inertia" in c.text]
    for e in proj.systems[0].elements:
        if e.id == "whl":
            e.parameterOverrides["inertia_kgm2"] = 0
    errors = [c for c in validate_project(proj) if c.level == "error" and "no inertia" in c.text]
    assert [c.text for c in errors] == [
        "The shaft of 'Brake L' and 'Wheel L' has no inertia: every part on it has an inertia of 0, "
        "so the run cannot work out how fast it turns."]
    assert "Give one of them an inertia" in errors[0].fix
    # as a case's own value too, for that case
    proj = bev_axle()
    proj.cases[0].parameterOverrides = {"whl": {"inertia_kgm2": 0}}
    [c] = [c for c in validate_project(proj) if "no inertia" in c.text]
    assert c.caseId == proj.cases[0].id and "in case" in c.text


@pytest.mark.parametrize("kind, cdef, wire", [
    ("Power Consumer", "electric.constant_drive", None),
    ("Battery", "battery.generic", None),
    ("DC-DC", "controller.dcdc", None),
    ("DC-DC on one side", "controller.dcdc", "a_pos"),  # its input on the bus, its output on nothing
    ("Electric Node", "electric.node", None),
    ("Ground", "boundary.ground", None),
])
def test_a_part_data_checks_leave_out_is_left_out_by_the_engine(kind, cdef, wire):
    """A part with nothing connected (app pass #1: a Power Consumer dropped
    in and not wired stopped every run, the engine refusing the model): the
    engine leaves out what Data Checks say the simulation leaves out, by
    the same rule (validation.left_out), in a full run and in quick mode;
    the run succeeds and has no channels of it."""
    from app.solver import simulate
    from app.validation import run_blockers, validate_project

    proj = load_example("bev-car")
    proj.systems[0].elements.append(el("x", cdef, "Extra"))
    if wire:
        proj.systems[0].connections.append(conn(990, "el-hvbus", "t5", "x", wire))
    checks = validate_project(proj)
    assert not run_blockers(checks, "case-city")
    said = [c.text for c in checks if c.elementId == "x" and c.level == "warning"]
    assert cdef == "boundary.ground" or (said and "leaves it out" in said[0]), said
    for mode in ("full", "quick"):
        next(c for c in proj.cases if c.id == "case-city").mode = mode
        result = simulate(proj, "case-city")
        assert result.status in ("success", "warning"), [m.text for m in result.messages]
        assert not [c for c in result.channels if c.elementId == "x"]


def test_an_unwired_e_motor_is_refused_by_data_checks_before_the_run():
    """An E-Motor with nothing connected is not left out: Data Checks refuse
    the run, naming it (it has no supply, drives nothing, has no command)."""
    from app.validation import run_blockers, validate_project

    proj = load_example("bev-car")
    proj.systems[0].elements.append(el("x", "motor.emotor", "Extra"))
    blockers = [c.text for c in run_blockers(validate_project(proj), "case-city")]
    assert any("E-Motor 'Extra' has no live electrical connection" in t for t in blockers), blockers



def test_an_empty_diagram_is_refused_before_the_run():
    """A project with no parts ran as a success with no channels (app pass
    #4): Data Checks refuse it, and so every run of it, in plain words."""
    from app.validation import run_blockers, validate_project

    proj = Project(id="empty", name="Empty", systems=[], cases=[SimCase(id="case", name="Case 1")])
    blockers = [c.text for c in run_blockers(validate_project(proj), "case")]
    assert blockers == ["The diagram is empty: add parts first."], blockers
