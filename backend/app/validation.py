"""Data Checks — pre-run model validation.

Structural solvability is delegated to the solver's model extraction
(build_model): anything it cannot reduce becomes an error check here,
and its advisory notes become warnings. On top of that this module
checks reference integrity, parameter sanity (ranges, table data,
script compilation), signal wiring, whether the model can do its job
(an energy source for every motor, a mechanical path from the motors
and engines to the wheels, a speed demand that reaches them) and the
plausibility of key vehicle parameters.
"""
from __future__ import annotations

import math
import re
from collections import defaultdict
from typing import Callable, Iterable

from . import cycles
from .fmu.block import COMPONENT_ID as FMU_COMPONENT
from .fmu.block import problems as fmu_problems
from .library import library_by_id
from .schemas import (
    TABLE_TYPES,
    ComponentDef,
    DataCheck,
    ElementInstance,
    ParameterDef,
    Project,
    SimCase,
)
from .solver import (
    Model,
    ModelError,
    ScriptError,
    TableError,
    build_model,
    check_script,
    interp1,
    lapsim,
    motor_max_rpm,
    parse_table1d,
    parse_table2d,
    profile_problems,
)
from .solver.battery import CELLS
from .solver.maps import MAP_BLOCK, empty_cells, empty_text, inner_range, map_problems, parse_grid
from .solver.network import (
    AXLE_GEAR_TYPES,
    JUNCTIONS,
    NO_DRIVER,
    NO_VEHICLE,
    NO_WHEELS,
    ROAD_LOAD_ABC,
    SIGNAL_BLOCK_TYPES,
    ports_of,
    resolve_params,
)
from .solver.profiles import distance_axis, parse_profile
from .solver.runtime import AMBIENT_C, AMBIENT_KPA, GRAVITY, RPM, air_density, ocv_mean
from .solver.scaling import VALID_RANGE, max_speed_rpm, scale_keys, scaled
from .tyre import parse_tyre_code

# Propulsion sources: type → (label, demand input, its name, what happens unwired)
PROPULSION = {
    "motor.emotor": ("E-Motor", "sig_demand_in", "Traction Command",
                     "it will never produce torque"),
    "engine.combustion": ("Engine", "sig_throttle_in", "Throttle", "it will only idle"),
}
# Blocks that turn the signals they receive into commands (traced when asking
# whether the Driver or a Driving Task reaches the powertrain).
CONTROLLER_TYPES = {"driver.driver", *SIGNAL_BLOCK_TYPES}
LOAD_TYPES = {"propulsion.wheel", "propulsion.propeller"}
SPLIT_TYPES = {"mech.differential", "mech.transfer_case"}

# Plausibility bounds (warnings only), generous enough for e-bikes to trucks.
VEHICLE_MASS_KG = (30.0, 60_000.0)
BATTERY_KWH = (0.1, 2_000.0)
AUX_LOAD_MAX_KW = 50.0  # a constant load beyond this is not an auxiliary
FINAL_DRIVE_MAX_RATIO = 25.0
WHEEL_SHARE_TOL_PCT = 1.0  # wheel load shares within 100 ± this are left unremarked

Add = Callable[..., None]

# Script / PID / Lookup blocks may run less often than every 10 ms; above
# this their sampling starts to shape the results (real vehicle controllers
# run every 10-100 ms).
COARSE_SAMPLE_TIME_S = 0.1


def _as_number(value) -> float | None:
    try:
        return float(value)
    except (TypeError, ValueError, OverflowError):
        return None


def _name(pdef: ParameterDef) -> str:
    """A parameter's label without its note: 'Charge Capacity (0 = …)'."""
    return pdef.label.split(" (")[0]


def _number_problem(pdef: ParameterDef, value) -> str | None:
    """What is wrong with a number parameter's value, in words, or None."""
    v = _as_number(value)
    if v is None:
        return "is not a number"
    problem = pdef.range_problem(v) if math.isfinite(v) else "must be a finite number"
    return f"{problem} — got {v:g}" if problem else None


def _hidden(pdef: ParameterDef, cdef, values: dict) -> bool:
    """Whether the part shows, and a run reads, ``pdef`` only with another
    setting (showIf) than the one in ``values`` (the part's default if not
    there): the Vehicle's Cd with road load from coefficients. A value no
    run reads breaks no limit; tests/test_hidden_values.py holds that a run
    does not read one."""
    if pdef.showIf is None:
        return False
    setting = values.get(pdef.showIf.key, next(
        (q.default for q in cdef.parameters if q.key == pdef.showIf.key), None))
    return setting not in pdef.showIf.values


def value_problems(project: Project, case_id: str) -> list[str]:
    """The numbers a run of case ``case_id`` reads (each part's own value,
    the case's own over it) that break their parameters' limits, in Data
    Checks' words: what a single run is refused for, and what a study's
    point, whose values Data Checks never see, can still hold."""
    defs = library_by_id()
    case = next((c for c in project.cases if c.id == case_id), None)
    over = case.parameterOverrides if case else {}
    out = []
    for system in project.systems:
        for el in system.elements:
            cdef = defs.get(el.componentDefId)
            for pdef in cdef.parameters if cdef else ():
                own = pdef.key in over.get(el.id, {})
                value = over[el.id][pdef.key] if own else el.parameterOverrides.get(pdef.key, pdef.default)
                if _hidden(pdef, cdef, {**el.parameterOverrides, **over.get(el.id, {})}):
                    continue
                if pdef.type == "number" and (problem := _number_problem(pdef, value)):
                    where = f" in case '{case.name}'" if own else ""
                    out.append(f"{_name(pdef)} of '{el.label}'{where} {problem}")
    return out


JOINT_KINDS = ("mech.differential", "mech.transfer_case", "mech.clutch")


def run_blockers(checks: Iterable, case_id: str | None) -> list:
    """The errors among ``checks`` that stop a run of case ``case_id``:
    those about the model, and those about that case only (an error about
    another case's own values or kind does not stop it). ``case_id`` None:
    the model's errors only."""
    return [c for c in checks if c.level == "error"
            and (getattr(c, "caseId", None) is None or c.caseId == case_id)]


CASE_KINDS = {"cycle": "Cycle", "performance": "Performance", "acceleration": "Acceleration",
              "lap": "Lap"}


def validate_project(project: Project) -> list[DataCheck]:
    checks: list[DataCheck] = []
    defs = library_by_id()

    def add(level: str, text: str, el: ElementInstance | None = None, *,
            ids: Iterable[str | None] = (), fix: str | None = None,
            case: SimCase | None = None, param: str | None = None,
            port: str | None = None) -> None:
        # every part it is about, `el` first; `case`: the case it is about
        # (it stops only that case's runs); `param`: the key of the one
        # parameter of `el` it is about (the Problems list opens its window there);
        # `port`: the signal input of `el` with no source (it opens Data Bus
        # Connections there)
        about = list(dict.fromkeys(i for i in (el.id if el else None, *ids) if i in all_elements))
        first = el or (all_elements[about[0]] if about else None)
        checks.append(DataCheck(
            level=level,  # type: ignore[arg-type]
            text=text,
            elementId=first.id if first else None,
            elementLabel=first.label if first else None,
            elementIds=about,
            fix=fix,
            caseId=case.id if case is not None else None,
            paramKey=param,
            portId=port,
        ))

    all_elements = {el.id: el for s in project.systems for el in s.elements}

    # -- reference integrity ---------------------------------------------------
    def port_of(el_id: str, port_id: str):
        el = all_elements.get(el_id)
        cdef = defs.get(el.componentDefId) if el else None
        if cdef is None:
            return None
        return next((p for p in ports_of(el, cdef) if p.id == port_id), None)

    for el in all_elements.values():
        cdef = defs.get(el.componentDefId)
        if cdef is None:
            add("error", f"Element references unknown component type '{el.componentDefId}'.", el)
            continue
        if el.terminals is not None:
            prefix = cdef.ports[0].id[0] if cdef.id in JUNCTIONS else ""
            if not prefix:
                add("error", f"'{el.label}' lists terminals of its own, which only an Electric Node "
                             "or a Mechanical Node can.", el)
            elif (len(el.terminals) < 2 or len(set(el.terminals)) != len(el.terminals)
                  or not all(re.fullmatch(prefix + r"[1-9]\d*", t) for t in el.terminals)):
                add("error", f"'{el.label}' needs at least two terminals, each named once "
                             f"({prefix}1, {prefix}2, …).", el)
        if el.dynamicPorts:
            if not cdef.allowDynamicPorts:
                add("error", f"'{el.label}' has custom ports but '{cdef.name}' does not allow them.", el)
            seen_ids = set(p.id for p in cdef.ports)
            for p in el.dynamicPorts:
                if p.kind != "signal":
                    add("error", f"Custom port '{p.name}' of '{el.label}' must be a signal port.", el)
                if p.id in seen_ids:
                    add("error", f"Duplicate port id '{p.id}' on '{el.label}'.", el)
                seen_ids.add(p.id)

    for system in project.systems:
        for conn in system.connections:
            # the diagram cannot draw such a wire, so it goes with a part at its end
            ends = [all_elements[i] for i in (conn.sourceElementId, conn.targetElementId)
                    if i in all_elements]
            for el_id, port_id in ((conn.sourceElementId, conn.sourcePortId),
                                   (conn.targetElementId, conn.targetPortId)):
                if el_id not in all_elements:
                    add("error", f"Connection '{conn.id}' references missing element '{el_id}'.",
                        ids=(conn.sourceElementId, conn.targetElementId),
                        fix=f"The diagram cannot show this wire: delete '{ends[0].label}' (the "
                            "wire goes with it) and add it again." if ends else None)
                elif port_of(el_id, port_id) is None:
                    add("error",
                        f"Connection '{conn.id}' references missing port '{port_id}' "
                        f"on '{all_elements[el_id].label}'.", all_elements[el_id],
                        fix=f"The diagram cannot show this wire: delete '{all_elements[el_id].label}' "
                            "(the wire goes with it) and add it again.")
            pa = port_of(conn.sourceElementId, conn.sourcePortId)
            pb = port_of(conn.targetElementId, conn.targetPortId)
            if pa and pb and pa.kind != pb.kind and "signal" not in (pa.kind, pb.kind):
                add("error",
                    f"Connection between '{all_elements[conn.sourceElementId].label}' and "
                    f"'{all_elements[conn.targetElementId].label}' mixes incompatible port "
                    f"kinds ({pa.kind} ↔ {pb.kind}).",
                    ids=(conn.sourceElementId, conn.targetElementId))
            elif pa and pb and pa.kind == pb.kind and pa.kind in ("thermal", "fluid"):
                add("warning",
                    f"Connection between '{all_elements[conn.sourceElementId].label}' and "
                    f"'{all_elements[conn.targetElementId].label}' is a {pa.kind} connection — "
                    f"this version has no {pa.kind} solver, so it is ignored during simulation.",
                    ids=(conn.sourceElementId, conn.targetElementId))

    for dbc in project.dataBusConnections:
        p1 = port_of(dbc.element1Id, dbc.port1Id)
        p2 = port_of(dbc.element2Id, dbc.port2Id)
        if p1 is None or p2 is None:
            add("error", "Data bus connection references a missing element or port.",
                ids=(dbc.element1Id, dbc.element2Id),
                fix="Remove it in Data Bus Connections and link the signal again.")
            continue
        if p1.direction == p2.direction and p1.direction in ("input", "output"):
            add("warning",
                f"Data bus connection links two {p1.direction}s "
                f"('{all_elements[dbc.element1Id].label}.{p1.name}' ↔ "
                f"'{all_elements[dbc.element2Id].label}.{p2.name}') — no data will flow.",
                ids=(dbc.element1Id, dbc.element2Id),
                fix="Remove it in Data Bus Connections: a link runs from an output to an input.")

    # -- signal fan-in: an input takes one source; the solver keeps the last ----
    sources_of: dict[tuple[str, str], list[tuple[str, str]]] = {}

    def note_signal(a: tuple[str, str], b: tuple[str, str]) -> None:
        pa, pb = port_of(*a), port_of(*b)
        if pa is None or pb is None or "signal" not in (pa.kind, pb.kind):
            return
        if pa.direction == "output" and pb.direction != "output":
            src, dst = a, b
        elif pb.direction == "output" and pa.direction != "output":
            src, dst = b, a
        else:
            return
        srcs = sources_of.setdefault(dst, [])
        if src not in srcs:
            srcs.append(src)

    # same order as the solver's model extraction: canvas wires, then data bus
    for system in project.systems:
        for conn in system.connections:
            note_signal((conn.sourceElementId, conn.sourcePortId),
                        (conn.targetElementId, conn.targetPortId))
    for dbc in project.dataBusConnections:
        note_signal((dbc.element1Id, dbc.port1Id), (dbc.element2Id, dbc.port2Id))

    def signal_name(el_id: str, port_id: str) -> str:
        return f"'{all_elements[el_id].label}.{port_of(el_id, port_id).name}'"

    for (el_id, port_id), srcs in sources_of.items():
        if len(srcs) > 1:
            names = ", ".join(signal_name(*s) for s in srcs[:-1]) + f" and {signal_name(*srcs[-1])}"
            add("error",
                f"{signal_name(el_id, port_id)} has {len(srcs)} sources: {names} — an input "
                f"takes one signal and the run would silently use only the last link. "
                f"Remove all but one of them.",
                all_elements[el_id])

    # -- signal units (VAL-17): a wire that changes nothing about the number ----
    _unit_checks(sources_of, all_elements, port_of, defs, add)

    # -- parameter sanity --------------------------------------------------------
    for el in all_elements.values():
        cdef = defs.get(el.componentDefId)
        if cdef is None:
            continue
        params = {p.key: p.default for p in cdef.parameters}
        params.update(el.parameterOverrides)
        for pdef in cdef.parameters:  # number limits, from the catalogue
            if pdef.type == "number" and not _hidden(pdef, cdef, params) \
                    and (problem := _number_problem(pdef, params[pdef.key])):
                add("error", f"{_name(pdef)} of '{el.label}' {problem}.", el,
                    param=pdef.key)

        for pdef in cdef.parameters:
            value = params.get(pdef.key)
            if pdef.type in TABLE_TYPES:  # by its number of axes (docs/spec/tables.md)
                axes = pdef.axes or []
                try:
                    if len(axes) == 1:
                        parse_table1d(value)
                    elif len(axes) == 2:
                        parse_table2d(value)
                        # a two-axis table may leave a point out (tables.md), but in
                        # the editor that is an empty cell: each column is then read
                        # only across its own points, and may stop the run there
                        if holes := empty_cells(value, 2, [a.name for a in axes],
                                                [a.unit for a in axes]):
                            add("warning",
                                f"'{el.label}.{pdef.label}': {empty_text(holes)}. Each "
                                f"{axes[0].name} column is read only across the "
                                f"{axes[1].name} values it has, so a run can stop there as "
                                f"outside the table's data.", el, param=pdef.key,
                                fix="Fill the empty cells in, or delete their row or column.")
                    else:
                        parse_grid(value, len(axes), [a.name for a in axes])
                except TableError as e:
                    add("error", f"'{el.label}.{pdef.label}': {e}", el, param=pdef.key)
            elif pdef.type == "code":
                try:  # compile only: Data Checks never run script code
                    check_script(str(value or ""), el.label)
                except ScriptError as e:
                    add("error", str(e), el, param=pdef.key)

        if cdef.id == MAP_BLOCK:
            for text in map_problems(el.label, el.dynamicPorts, params.get("maps")):
                add("error", text, el, param="maps")

        if cdef.id == FMU_COMPONENT:  # reads the FMU file; never runs it
            for level, text, fix in fmu_problems(el.label, params, el.dynamicPorts):
                add(level, text, el, fix=fix)

        # a Driving Task or Road Profile on a drive cycle follows the cycle,
        # not its typed profile; an unknown cycle is build_model's error (below)
        if cdef.id in ("signal.road_profile", "signal.driving_task") and not params.get("cycle"):
            for level, text in profile_problems(str(params.get("profile", ""))):
                add(level, f"'{el.label}' profile: {text}.", el, param="profile")
        ts = _as_number(params.get("sample_time_s", 0))  # a wrong one is an error above
        if ts is not None and COARSE_SAMPLE_TIME_S < ts < math.inf:
            add("warning",
                f"'{el.label}' runs only every {ts:g} s (its Sample Time); real vehicle "
                f"controllers run every 10-100 ms, so results may depend on this "
                f"setting.", el, param="sample_time_s")

    # a case's own values (Cases & Parameters) keep to the same limits
    for case in project.cases:
        for el_id, values in case.parameterOverrides.items():
            el = all_elements.get(el_id)
            cdef = defs.get(el.componentDefId) if el else None
            for pdef in cdef.parameters if cdef else ():
                if pdef.type == "number" and pdef.key in values \
                        and not _hidden(pdef, cdef, {**el.parameterOverrides, **values}) \
                        and (problem := _number_problem(pdef, values[pdef.key])):
                    add("error", f"{_name(pdef)} of '{el.label}' in case '{case.name}' {problem}.",
                        el, fix="Change or remove the override in Cases & Parameters.",
                        case=case, param=pdef.key)

    # -- structural solvability (delegated to model extraction) ------------------
    model = None
    try:
        model = build_model(project)
    except ModelError as e:
        for text in e.errors:
            add("error", text, ids=e.involved.get(text, ()), fix=_model_fix(text))
    if model is not None:
        case_models = _case_models(project, model, add)
        replaced = _drive_checks(project, model, case_models, add)
        for text in model.warnings:
            if text not in replaced:
                add("warning", text, ids=model.involved.get(text, ()), fix=_model_fix(text))

        # a part the simulation leaves out returns no current at all: saying it
        # returns through ground beside "leaves it out" contradicted it
        gone = left_out(project, model)
        for el_id in model.floating_returns:
            el = all_elements.get(el_id)
            if el is not None and el_id not in gone:
                add("info",
                    f"'{el.label}' has nothing on its negative (−) terminal: its current "
                    f"returns through ground, as if wired to Ground. Wire it to Ground to "
                    f"show that path.",
                    el)

        _plausibility_checks(model, add)
        _map_checks(model, add)
        _inertia_checks(project, model, case_models, add)
        _lap_checks(project, case_models, add)
        _distance_checks(project, model, add)

        coasting = any(m is not None and _moves_unpowered(m)
                       for m in (model, *case_models.values()))  # (a coast-down is something)
        if not model.drivelines and not any(b.consumers for b in model.buses) and not coasting:
            add("info", "Model has no driveline and no electrical loads — nothing will happen.")

    if not any(s.elements for s in project.systems):
        add("error", "The diagram is empty: add parts first.",
            fix="Drag parts from the library onto the diagram, or open an example.")
    if not project.cases:
        add("warning", "Project has no simulation case defined.",
            fix="On the Simulations tab, click + (Add case).")

    if not checks:
        total, at_default = value_provenance(project, defs)
        share = (f" {at_default} of the model's {total} values are still at their library "
                 f"default, with no source given (see Value sources in a part's "
                 f"parameters)." if total else "")
        add("info", "All data checks passed: wiring, power supply, drive path, command "
                    "signals and key parameter ranges were checked. Data Checks cannot tell "
                    "whether the results will be plausible — review them after the run."
                    + share)
    return checks


def value_provenance(project: Project, defs: dict) -> tuple[int, int]:
    """CON-13: how many number and table values the model's parts have, and
    how many of them still hold the library default with no source recorded
    (a part's parameterSources, which the UI keeps per parameter key)."""
    total = at_default = 0
    for system in project.systems:
        for el in system.elements:
            cdef = defs.get(el.componentDefId)
            if cdef is None:
                continue
            sources = getattr(el, "parameterSources", None) or {}
            for pdef in cdef.parameters:
                if pdef.type != "number" and pdef.type not in TABLE_TYPES:
                    continue
                if _hidden(pdef, cdef, el.parameterOverrides):  # (MOD-08's cell values)
                    continue
                total += 1
                if pdef.key not in el.parameterOverrides and pdef.key not in sources:
                    at_default += 1
    return total, at_default
# Inputs whose unit a block declares in a parameter (VAL-17): PID and Lookup
# ports have no unit of their own, so the user says what they were written
# for. "Not set" (or a missing value) means no check.
DECLARED_UNIT = {
    ("control.pid", "sig_setpoint_in"): "signal_unit",
    ("control.pid", "sig_feedback_in"): "signal_unit",
    ("signal.lookup", "sig_x_in"): "x_unit",
    ("signal.lookup", "sig_y_in"): "y_unit",
}
UNDECLARED = ("No Unit", "Not set", "", None)


def _unit_checks(sources_of, all_elements, port_of, defs, add: Add) -> None:
    """Warn where a signal wire joins two different units (VAL-17): a SOC in
    % into an input that expects 0-1, a speed into a rotational speed. A port
    with no unit (No Unit, or a PID or Lookup unit left Not set) is not
    judged. Nothing is converted; the warning says what arrives."""
    def unit_of(el_id: str, port_id: str):
        el = all_elements[el_id]
        key = DECLARED_UNIT.get((el.componentDefId, port_id))
        if key is not None:
            cdef = defs.get(el.componentDefId)
            pdef = next((p for p in cdef.parameters if p.key == key), None) if cdef else None
            value = el.parameterOverrides.get(key, pdef.default if pdef else None)
            return None if value in UNDECLARED else str(value)
        port = port_of(el_id, port_id)
        return None if port is None or port.unitGroup in UNDECLARED else port.unitGroup

    for (dst_el, dst_port), srcs in sources_of.items():
        dst_unit = unit_of(dst_el, dst_port)
        for src_el, src_port in srcs:
            src_unit = unit_of(src_el, src_port)
            if dst_unit is None or src_unit is None or dst_unit == src_unit:
                continue
            src = f"'{all_elements[src_el].label}.{port_of(src_el, src_port).name}'"
            dst = f"'{all_elements[dst_el].label}.{port_of(dst_el, dst_port).name}'"
            if {src_unit, dst_unit} == {"Percent", "Fraction"}:
                text = (f"{src} gives a value in {'% (0-100)' if src_unit == 'Percent' else '0-1'}"
                        f" but {dst} expects {'0-1' if dst_unit == 'Fraction' else '% (0-100)'}: "
                        f"the block gets a number {'100 times too large' if src_unit == 'Percent' else '100 times too small'}"
                        f", and the run gives no message.")
                fix = ("Divide by 100 in a Script between them (or multiply, the other way), "
                       "or rescale the block's table or gains; then set its unit to match.")
            else:
                text = (f"{src} is a {src_unit} signal but {dst} expects {dst_unit}: the number "
                        f"is passed on as it is, without converting it.")
                fix = ("Check that this is the signal you meant; put a Script between them to "
                       "convert it, or correct the input's unit.")
            add("warning", text, all_elements[dst_el], ids=(src_el,), fix=fix)


# what to do about build_model's (and lapsim.problems') messages, by words they contain
# ponytail: word match; codes on the messages replace it with VAL-10
MODEL_FIXES = {
    "needs both outputs connected": "Connect a shaft or wheel to each of its outputs.",
    "needs both flanges connected": "Connect both of its flanges to the driveline.",
    "without a Fuel Tank": "Add a Fuel Tank from the library (Engine & fuel cell).",
    "without a Hydrogen Tank": "Add a Hydrogen Tank from the library (Engine & fuel cell).",
    "element per model is supported": "Delete the extra ones.",
    "Bus has two": "Keep one source per bus, or split the bus with a DC-DC Converter.",
    "more than one primary source": "Keep one source per bus, or split the bus with a DC-DC "
                                    "Converter.",
    "which this version of LightSim does not include": "In Properties, choose a Drive Cycle "
                                                       "from the list, or Custom profile.",
    "which is not among this project's own cycles": "In Properties, choose a Drive Cycle from "
                                                    "the list, or import the cycle again.",
    "which cannot be driven": "Import the cycle again from its file (Drive Cycle → Import a "
                              "cycle from a file…), or choose another.",
    "which has a grade but no speed": "Choose a cycle with a speed for the Driving Task, and "
                                      "this one for a Road Profile's Grade From Cycle.",
    "A lap case needs a Vehicle": "Add a Vehicle from the library (Vehicle & road).",
    "A lap case needs a Driver": "Add a Driver from the library (Vehicle & road).",
    "A lap case needs an E-Motor": "Connect an E-Motor to the wheels' driveline.",
    "drives E-Motors only": "Set the case's Kind to Cycle, or drive the wheels with E-Motors "
                            "only.",
    "does not run drivelines without wheels": "Set the case's Kind to Cycle, or remove the "
                                              "parts that drive no wheels.",
    "does not shift gears": "Set its Default Gear to the gear the lap should be driven in.",
    "has no layout": "Choose a Layout from the list in Properties.",
    "form a loop": "If a tick's delay matters, break the loop: feed one of the blocks from a "
                   "signal outside it, or merge the blocks into one Script.",
}


def _model_fix(text: str) -> str | None:
    return next((fix for words, fix in MODEL_FIXES.items() if words in text), None)


def _slope_can_pull(model: Model, src: str) -> bool:
    """Can the signal block ``src``, wired to the Vehicle's Grade input, ever
    be a downhill slope (a negative grade)? A Constant and a typed Road
    Profile say; a Script, Lookup Table or FMU might, so it is assumed to."""
    kind, p = model.cdef_of[src].id, model.params_of[src]
    if kind == "signal.constant":
        value = _as_number(p.get("value"))
        return value is not None and value < 0
    if kind == "signal.road_profile":
        return any(grade < 0 for _, grade in parse_profile(str(p.get("profile", ""))))
    return True


def _moves_unpowered(model: Model) -> bool:
    """Can the Vehicle move with nothing driving it? It does when it starts
    with speed to coast down from (its Initial Speed) or when a slope that
    can run downhill is wired to its Grade input. A vehicle at rest on the
    level, or uphill, stays where it is."""
    veh = model.vehicle
    if veh is None:
        return False
    speed = _as_number(model.params_of[veh].get("initial_speed_kmh", 0))
    if speed is not None and speed > 0:
        return True
    src = model.signal_route.get((veh, "sig_grade_in"))
    return src is not None and _slope_can_pull(model, src[0])


def left_out(project: Project, model: Model) -> dict[str, tuple[str, str]]:
    """The parts the simulation leaves out because nothing is connected to
    them (part id: the Data Checks' words and fix): a part with a mechanical
    port on no driveline, one with an electrical + terminal left unwired, an
    Electric Node wired to nothing. The one rule: Data Checks say it, and the
    hand-over of a project to the engine (a full run, quick mode, a lap)
    ships it without them (new_engine.engine_project). An E-Motor or Engine
    is not left out (Data Checks refuse an unwired one), nor is a Ground."""
    cdef_of, elements = model.cdef_of, model.elements
    dl_of = {e for dl in model.drivelines for e in dl.element_group}
    wired: set[tuple[str, str]] = set()
    for system in project.systems:
        for c in system.connections:
            a, b = (c.sourceElementId, c.sourcePortId), (c.targetElementId, c.targetPortId)
            if a[0] in cdef_of and b[0] in cdef_of and a[0] != b[0]:
                wired |= {a, b}
    out: dict[str, tuple[str, str]] = {}
    for el_id, cdef in cdef_of.items():
        if cdef.id in PROPULSION or cdef.id == "boundary.ground":
            continue  # motors/engines are checked in _drive_checks; an idle ground is harmless
        label = elements[el_id].label
        mech = any(p.kind == "mechanical" for p in cdef.ports)
        plus = [p for p in cdef.ports if p.kind == "electrical" and p.polarity == "positive"]
        if mech and el_id not in dl_of:
            note = (" — it carries none of the vehicle's weight or rolling resistance"
                    if cdef.id == "propulsion.wheel" else "")
            out[el_id] = (f"'{label}' is not connected to anything, so the simulation leaves "
                          f"it out{note}.", "Wire it into the model, or delete it.")
        elif plus:
            loose = [p.name for p in plus if (el_id, p.id) not in wired]
            if loose:
                out[el_id] = (f"'{label}' has nothing connected to its {' or '.join(loose)}, so "
                              f"the simulation leaves it out.",
                              "Wire it to the electrical bus (a battery's + terminal or an "
                              "Electric Node).")
        elif cdef.id == "electric.node" and not any(e == el_id for e, _ in wired):
            out[el_id] = (f"'{label}' is not connected to anything, so the simulation leaves "
                          f"it out.", "Wire it into the bus, or delete it.")
    return out


def _drive_checks(project: Project, model: Model, case_models: dict[str, Model | None],
                  add: Add) -> set[str]:
    """Can this model do its job? Checks that a run would otherwise "pass"
    while the vehicle never moves or parts silently do nothing: unconnected
    parts, motors without an energy source, motors and engines that reach no
    wheel, open differentials with a free output, missing command signals,
    and a speed demand that reaches no motor or engine. Returns the model
    advisories (build_model warnings) it reports as errors, or that do not
    apply to the model, instead.

    A vehicle with no motor or engine, or no wheels, is an error only where
    nothing can move it (a coast-down starts with speed, a hill pulls); a
    Driving Task that feeds another part (a gear schedule) needs no Driver."""
    elements, cdef_of, route = model.elements, model.cdef_of, model.signal_route
    replaced: set[str] = set()

    def typ(el_id: str) -> str:
        return cdef_of[el_id].id

    def of_type(*types: str) -> list[str]:
        return [e for e, c in cdef_of.items() if c.id in types]

    def err(el_id: str, text: str, fix: str | None = None, port: str | None = None) -> None:
        add("error", text, elements[el_id], fix=fix, port=port)

    def warn(el_id: str, text: str, fix: str | None = None, port: str | None = None) -> None:
        add("warning", text, elements[el_id], fix=fix, port=port)

    vehicle_model = model.vehicle is not None
    sources = of_type(*PROPULSION)
    dl_of = {e: dl for dl in model.drivelines for e in dl.element_group}

    def reaches_load(dl) -> bool:
        return any(seg.wheels or seg.props for seg in dl.segments)

    wired: set[tuple[str, str]] = set()
    mech_peers: dict[tuple[str, str], list[str]] = defaultdict(list)
    mech_nbrs: dict[str, set[str]] = defaultdict(set)
    for system in project.systems:
        for c in system.connections:
            a, b = (c.sourceElementId, c.sourcePortId), (c.targetElementId, c.targetPortId)
            if a[0] not in cdef_of or b[0] not in cdef_of or a[0] == b[0]:
                continue
            wired |= {a, b}
            kinds = {p.kind for e, pid in (a, b) for p in cdef_of[e].ports if p.id == pid}
            if kinds == {"mechanical"}:
                mech_peers[a].append(b[0])
                mech_peers[b].append(a[0])
                mech_nbrs[a[0]].add(b[0])
                mech_nbrs[b[0]].add(a[0])

    # -- parts the solver leaves out because nothing is connected to them ------
    for el_id, (text, fix) in left_out(project, model).items():
        warn(el_id, text, fix=fix)

    # -- energy: every E-Motor needs a source on its bus -------------------------
    fed_from = {d: bus for bus in model.buses for d in bus.dcdc_in}

    def supplied(bus, seen: tuple = ()) -> bool:
        if bus.battery or bus.vsource or bus.fuelcell:
            return True
        return any(d in fed_from and fed_from[d] not in seen
                   and supplied(fed_from[d], (*seen, bus)) for d in bus.dcdc_out)

    motor_on_bus = {m for bus in model.buses for m in bus.motors}
    for m in of_type("motor.emotor"):
        if m not in motor_on_bus:
            err(m, f"E-Motor '{elements[m].label}' has no live electrical connection.",
                fix="Wire its + terminal to a bus that has a battery, fuel cell or voltage source.")
    for bus in model.buses:
        primary = bus.battery or bus.vsource or bus.fuelcell
        if primary and not (bus.motors or bus.consumers or bus.dcdc_in):
            warn(primary, f"'{elements[primary].label}' supplies nothing: no E-Motor, load or "
                          f"DC-DC converter is connected to its bus.",
                 fix="Wire an E-Motor, a Power Consumer or a DC-DC Converter to its bus, or "
                     "delete it.")
        if supplied(bus):
            continue
        for m in bus.motors:
            err(m, f"E-Motor '{elements[m].label}' has no power source: nothing on its "
                   f"electrical bus is a battery, fuel cell or voltage source, so it "
                   f"produces no torque.",
                fix="Add a battery, fuel cell or voltage source to its bus, or feed the bus "
                    "from one through a DC-DC Converter.")
        for c in bus.consumers:
            warn(c, f"'{elements[c].label}' is on an electrical bus with no power source — "
                    f"its demand is not met.",
                 fix="Add a battery, fuel cell or voltage source to its bus.")

    # -- a vehicle nothing drives: a coast-down, or one that cannot move ---------
    # (per case: a case can start the vehicle at speed, or on a slope, with its
    # own values; a case whose values do not build is reported already)
    runs = [(c, case_models.get(c.id)) for c in project.cases] or [(None, model)]
    runs = [(c, m) for c, m in runs if m is not None]
    at_rest = [c for c, m in runs if not _moves_unpowered(m)]
    coasts = len(at_rest) < len(runs)

    def stays_put(text: str, ids: Iterable[str | None], fix: str) -> None:
        """``text`` as an error for the model when the vehicle cannot move in
        any case, else for the cases it cannot move in."""
        if runs and len(at_rest) == len(runs):
            add("error", text, ids=ids, fix=fix)
            return
        for c in at_rest:
            add("error", f"Case '{c.name}': {text.rstrip('.')}, as the vehicle starts at rest "
                         f"with no slope to pull it.", ids=ids, fix=fix, case=c)

    def coast_note(why: str) -> None:
        """What the run will be, when the vehicle only coasts."""
        veh = model.vehicle
        label = elements[veh].label
        if model.params_of[veh].get("road_load_mode") == ROAD_LOAD_ABC:
            add("info", f"Vehicle '{label}' {why}: it coasts down from its Initial Speed or runs "
                        f"down a slope against its road load. That is right for a coast-down "
                        f"test.", elements[veh])
        else:
            add("warning",
                f"Vehicle '{label}' {why}: it coasts down from its Initial Speed or runs down a "
                f"slope, but the wheels carry the rolling resistance, so only the air drag "
                f"slows it.", elements[veh],
                fix="Set the Vehicle's Road Load From to Coefficients A/B/C (the measured road "
                    "load stands in for the wheels), or connect wheels.")

    # -- drive path: motors and engines must reach the wheels ---------------------
    for text in model.warnings:
        if text == NO_VEHICLE:
            add("error", text, ids=model.involved.get(text, ()),
                fix="Add a Vehicle from the library (Vehicle group); it carries the wheels.")
            replaced.add(text)
        elif text == NO_WHEELS:
            stays_put(text, model.involved.get(text, ()), "Connect the wheels to the driveline.")
            if coasts:
                coast_note("has no connected wheels, so nothing drives or brakes it")
            replaced.add(text)  # (it does not apply where the vehicle can coast)
    path_errors = False
    for src in sources:
        kind, label = PROPULSION[typ(src)][0], elements[src].label
        dl = dl_of.get(src)
        if dl is None:
            err(src, f"{kind} '{label}' is not mechanically connected — it cannot drive "
                     f"anything.",
                fix="Wire its shaft into the driveline that leads to the wheels.")
            path_errors = True
        elif (vehicle_model and not reaches_load(dl)
              and sum(1 for e in dl.element_group if typ(e) in PROPULSION) < 2):
            # (two sources on a wheel-less shaft are a generator set, which is fine)
            err(src, f"{kind} '{label}' is not connected to any wheel — it cannot move the "
                     f"vehicle.",
                fix="Connect its driveline to the wheels (through a Final Drive and "
                    "Differential).")
            path_errors = True
    any_wheels = any(seg.wheels for dl in model.drivelines for seg in dl.segments)
    driven = any(reaches_load(dl) and any(typ(e) in PROPULSION for e in dl.element_group)
                 for dl in model.drivelines)
    if vehicle_model and any_wheels and not driven and not path_errors:
        if sources:
            add("error", "No E-Motor or Engine is connected to the wheels — the vehicle cannot "
                         "move.", ids=sources,
                fix="Connect a motor or engine shaft through the driveline to the wheels.")
        else:
            stays_put("The model has no E-Motor or Engine — nothing drives the wheels.",
                      [model.vehicle],
                      "Add an E-Motor or Engine from the library and connect it to the wheels.")
            if coasts:
                add("info", f"The model has no E-Motor or Engine, so nothing drives the wheels: "
                            f"Vehicle '{elements[model.vehicle].label}' coasts down from its "
                            f"Initial Speed or runs down a slope. That is right for a "
                            f"coast-down test.", elements[model.vehicle])

    def side_reaches_load(joint: str, port: str) -> bool:
        seen, stack = {joint}, list(mech_peers.get((joint, port), []))
        while stack:
            e = stack.pop()
            if e in seen:
                continue
            seen.add(e)
            if typ(e) in LOAD_TYPES:
                return True
            stack.extend(mech_nbrs[e] - seen)
        return False

    for j in of_type(*SPLIT_TYPES):
        if j not in dl_of or bool(model.params_of[j].get("locked", False)):
            continue
        outs = [p for p in cdef_of[j].ports if p.id in ("flange_out_a", "flange_out_b")]
        free = [p.name for p in outs if not side_reaches_load(j, p.id)]
        if len(free) == 1:
            err(j, f"'{elements[j].label}': {free[0]} reaches no wheel — an open "
                   f"{cdef_of[j].name.lower()} then passes no drive torque to its other "
                   f"output either. Connect a wheel there or lock it.")

    # -- brakes ---------------------------------------------------------------------
    wheels = [(w.el_id, bool(seg.brakes))
              for dl in model.drivelines for seg in dl.segments for w in seg.wheels]
    n_braked = sum(1 for _, braked in wheels if braked)
    if vehicle_model and 0 < n_braked < len(wheels):
        for w, braked in wheels:
            if not braked:
                warn(w, f"'{elements[w].label}' has no brake ({n_braked} of {len(wheels)} "
                        f"wheels have one) — the Driver's brake command cannot slow it.",
                     fix="Add a Brake on this wheel's shaft.")
    for b in of_type("mech.brake"):
        if (b, "sig_demand_in") not in route:
            warn(b, f"Brake '{elements[b].label}' has no Brake Command signal — it will "
                    f"never apply.",
                 fix=f"In Data Bus Connections, pick the Driver's Brake Command as the source "
                     f"of {elements[b].label} · Brake Command.", port="sig_demand_in")

    # -- commands: a speed demand must reach the motors and engines ----------------
    fed_by: dict[str, list[tuple[str, str]]] = defaultdict(list)  # element → inputs it feeds
    for dst, src_port in route.items():
        fed_by[src_port[0]].append(dst)

    def commanded(start: str) -> set[tuple[str, str]]:
        """Inputs `start` feeds, directly or through controllers."""
        seen, stack, hit = {start}, [start], set()
        while stack:
            for dst in fed_by.get(stack.pop(), ()):
                hit.add(dst)
                if dst[0] not in seen and typ(dst[0]) in CONTROLLER_TYPES:
                    seen.add(dst[0])
                    stack.append(dst[0])
        return hit

    demands = {(s, PROPULSION[typ(s)][1]) for s in sources}
    for src in sources:
        kind, port, name, effect = PROPULSION[typ(src)]
        if (src, port) not in route:
            err(src, f"{kind} '{elements[src].label}' has no {name} signal — {effect}.",
                fix=f"In Data Bus Connections, pick a source for {elements[src].label} · {name} "
                    f"(usually the Driver's Traction Command, or a controller's output).", port=port)
    tasks = of_type("signal.driving_task")
    drv = model.driver
    if drv is not None:
        label = elements[drv].label
        # an acceleration test holds full throttle and a lap case follows its
        # Race Track: neither reads a target, so the error stops only the
        # cases that do (one for the model when every case reads it)
        readers = [c for c in project.cases if c.kind not in ("acceleration", "lap")]
        if (drv, "sig_target_in") not in route and readers:
            fix = (f"In Data Bus Connections, pick a Driving Task's Target Speed as the source "
                   f"of {label} · Target Speed.")
            if len(readers) == len(project.cases):
                err(drv, f"Driver '{label}' has no Target Speed signal — it will hold 0 km/h, "
                         f"so the vehicle will not move.", fix=fix, port="sig_target_in")
            for c in readers if len(readers) < len(project.cases) else ():
                add("error", f"Driver '{label}' has no Target Speed signal, which case "
                             f"'{c.name}' ({CASE_KINDS.get(c.kind, c.kind)}) reads — it will "
                             f"hold 0 km/h, so the vehicle will not move.",
                    elements[drv], fix=fix, case=c, port="sig_target_in")
        if demands & route.keys() and not commanded(drv) & demands:
            err(drv, f"Driver '{label}' does not command any E-Motor or Engine — wire its "
                     f"Traction Command to them, directly or through a controller.")
        for t in tasks:
            if not fed_by.get(t):
                warn(t, f"Driving Task '{elements[t].label}' is not wired to anything — its "
                        f"speed profile is not used.",
                     fix=f"In Data Bus Connections, pick it as the source of {label} · "
                         f"Target Speed.")
    elif vehicle_model and tasks and sources and not any(commanded(t) & demands for t in tasks):
        # a task that feeds a part other than a controller (a Gearbox's Gear Select, a
        # Clutch's Engagement) is a schedule that needs no Driver; one that feeds
        # nothing, or only controllers that go nowhere, is a speed profile that waits
        # for one
        idle = [t for t in tasks if all(typ(e) in CONTROLLER_TYPES for e, _ in commanded(t))]
        if idle:
            err(idle[0], f"No Driver follows the Driving Task '{elements[idle[0]].label}' — add "
                         f"a Driver, wire the task to its Target Speed and its Traction Command "
                         f"to the powertrain.")
            replaced.add(NO_DRIVER)
    if demands <= route.keys():
        # (no Driver is needed where nothing is to be commanded or the demands are wired)
        replaced.add(NO_DRIVER)

    # -- actuator and block inputs that silently fall back to a fixed value --------
    for g in of_type("mech.gearbox"):
        if g in dl_of and (g, "sig_gear_in") not in route:
            gear = model.params_of[g].get("default_gear", 1)
            warn(g, f"Gearbox '{elements[g].label}' has no Gear Select signal — it stays in "
                    f"gear {gear} for the whole run.",
                 fix=f"In Data Bus Connections, pick a source for {elements[g].label} · Gear "
                     f"Select (a Script, Lookup Table or Constant).", port="sig_gear_in")
    for c in of_type("mech.clutch"):
        if c in dl_of and (c, "sig_engage_in") not in route:
            warn(c, f"Clutch '{elements[c].label}' has no Engagement signal — it stays fully "
                    f"engaged for the whole run.",
                 fix=f"In Data Bus Connections, pick a source for {elements[c].label} · "
                     f"Engagement, or leave it engaged.", port="sig_engage_in")
    for blk in model.signal_blocks:
        t = typ(blk)
        if t == "signal.road_profile":
            continue  # reads the vehicle's distance when unwired
        ins = [p for p in ports_of(elements[blk], cdef_of[blk])
               if p.kind == "signal" and p.direction == "input"]
        if t == "signal.lookup" and str(model.params_of[blk].get("mode", "1D")) != "2D":
            ins = [p for p in ins if p.id != "sig_y_in"]
        loose = [p.name for p in ins if (blk, p.id) not in route]
        if loose:
            first = next(p.id for p in ins if (blk, p.id) not in route)
            names = ", ".join(f"'{n}'" for n in loose)
            warn(blk, f"'{elements[blk].label}' input{'s' if len(loose) > 1 else ''} {names} "
                      f"{'are' if len(loose) > 1 else 'is'} not connected — it reads 0 there.",
                 fix=f"In Data Bus Connections, pick a source for each (search the list for "
                     f"{elements[blk].label}).", port=first)
    return replaced


# what to do about a case's own values that the model cannot be built with
CASE_MODEL_FIXES = {
    "which this version of LightSim does not include": "In Cases & Parameters, choose a Drive "
                                                       "Cycle from the list for this case, or "
                                                       "remove its own cycle.",
    "which is not among this project's own cycles": "In Cases & Parameters, choose a Drive "
                                                    "Cycle from the list for this case, or "
                                                    "remove its own cycle.",
}


def _case_models(project: Project, model: Model, add: Add) -> dict[str, Model | None]:
    """Each case's model, with its own values (Cases & Parameters) on top of
    the parts' (``model`` when it has none); None for a case whose values
    the model cannot be built with, reported as an error of that case (a
    drive cycle this version does not have, a value the model refuses)."""
    found: dict[str, Model | None] = {}
    for case in project.cases:
        if not case.parameterOverrides:
            found[case.id] = model
            continue
        try:
            found[case.id] = build_model(project, {}, case.parameterOverrides)
        except ModelError as e:
            found[case.id] = None
            for text in e.errors:
                fix = next((f for words, f in CASE_MODEL_FIXES.items() if words in text),
                           None) or _model_fix(text)
                add("error", f"Case '{case.name}': {text}", ids=e.involved.get(text, ()),
                    fix=fix, case=case)
    return found


def _lap_checks(project: Project, case_models: dict[str, Model | None], add: Add) -> None:
    """What a lap case refuses or does differently (lapsim.problems), for
    the Race Track, layout and laps that case sets; each stops only that
    case."""
    for case in project.cases:
        model = case_models.get(case.id)
        if case.kind != "lap" or model is None:
            continue  # (a model that does not build is reported already)
        track = model.elements.get(model.track) if model.track else None
        for level, text, parts in lapsim.problems(model, case.outputEvery):
            add(level, f"Case '{case.name}': {text}", None if parts else track, ids=parts,
                fix=_model_fix(text), case=case)


def _distance_checks(project: Project, model: Model, add: Add) -> None:
    """A Driving Task whose Profile Axis is Distance (ENG-34), as the model
    sets it and as each case's own values change it: it cannot drive a
    standard (time-based) cycle, a 0 km/h point before its end stops the car
    for good, and a case that ends after a number of laps needs one."""
    tasks = [e for e, c in model.cdef_of.items() if c.id == "signal.driving_task"]
    seen: set[str] = set()
    catalogue = cycles.Catalogue.of(project)

    def task_params(t: str, ov: dict | None) -> dict:
        """A task's values as a run with the case's own values ``ov`` takes
        them: from the part's own (not the model's, where its cycle has
        replaced the profile), the case's profile beating the part's cycle,
        and a cycle of the project's own against distance read against
        distance, whatever the Profile Axis says (CON-11)."""
        p = {**resolve_params(model.elements[t], model.cdef_of[t]), **(ov or {})}
        if ov and "profile" in ov and "cycle" not in ov:  # a case's own profile wins
            p["cycle"] = ""
        cid = str(p.get("cycle") or "")
        if cid and catalogue.is_own(cid) and catalogue.axis(cid) == "distance" \
                and catalogue.has_speed(cid) and not catalogue.problems(cid):
            return {**p, "cycle": "", "mode": "distance",
                    "profile": catalogue.profile_text(cid)}
        return p

    def once(level: str, text: str, el_id: str, fix: str, case: SimCase | None,
             param: str | None = None) -> None:
        if text not in seen:
            seen.add(text)  # (the part's window shows a case's own value too)
            add(level, text, model.elements[el_id], fix=fix, case=case, param=param)

    variants = [(None, {})] + [(c, c.parameterOverrides) for c in project.cases]
    for t in tasks:
        label = model.elements[t].label
        for case, overrides in variants:
            ov = overrides.get(t)
            if case is not None and not ov:
                continue
            p = task_params(t, ov)
            if not distance_axis(p):
                continue
            where = f" in case '{case.name}'" if case is not None else ""
            if p.get("cycle"):
                name = catalogue.name(str(p["cycle"])) if catalogue.is_own(str(p["cycle"])) \
                    else p["cycle"]
                once("error", f"Driving Task '{label}'{where} drives the drive cycle "
                              f"'{name}', a speed against time, but its Profile Axis is "
                              f"Distance.", t,
                     "Set its Profile Axis to Time, or pick Custom profile and type a speed "
                     "against distance.", case)
                continue
            pts = parse_profile(str(p.get("profile", "")))
            stops = [x for x, v in (pts if p.get("repeat") else pts[:-1]) if v <= 0]
            if stops:
                once("warning", f"Driving Task '{label}'{where} asks for 0 km/h at "
                                f"{stops[0]:g} m: over distance the car stops there and does "
                                f"not drive on (a stop with a waiting time is not modelled "
                                f"yet).", t,
                     "Give that point a small speed (for example 5 km/h); at a profile's "
                     "start, the speed the car sets off towards.", case, "profile")
    route = model.signal_route
    src = route.get((model.driver, "sig_target_in")) if model.driver else None
    for case in project.cases:
        if not case.endLaps or case.endLaps <= 0 or case.endDistance \
                or case.kind not in ("cycle", "performance"):
            continue
        p = task_params(src[0], case.parameterOverrides.get(src[0])) \
            if src and src[0] in tasks else {}
        if not distance_axis(p):
            add("warning", f"Case '{case.name}' ends after {case.endLaps:g} laps, but the Driver "
                           f"does not follow a Driving Task whose Profile Axis is Distance, so "
                           f"the run lasts its duration.", case=case,
                fix="Set the Driving Task's Profile Axis to Distance, or clear the case's Laps.")
        elif case.endLaps > 1 and not p.get("repeat"):
            add("warning", f"Case '{case.name}' ends after {case.endLaps:g} laps, but the Driving "
                           f"Task '{model.elements[src[0]].label}' does not repeat its profile: "
                           f"after the first lap the car holds the profile's last speed.",
                el=model.elements[src[0]], case=case,
                fix="Tick the Driving Task's Repeat Profile, or set the case's Laps to 1.")


def _plausibility_checks(model: Model, add: Add) -> None:
    """Warnings for vehicle parameters far outside what real vehicles use."""
    def num(params: dict, key: str) -> float | None:
        try:
            return float(params[key])
        except (KeyError, TypeError, ValueError):
            return None

    for el_id, cdef in model.cdef_of.items():
        p, el = model.params_of[el_id], model.elements[el_id]
        if cdef.id == "vehicle.body":
            h, wheelbase = num(p, "cg_height_m"), num(p, "wheelbase_m")
            if h is not None and wheelbase is not None and 0 < wheelbase < h:
                add("warning", f"Vehicle '{el.label}' has a Centre of Gravity Height of {h:g} m, "
                               f"above its Wheelbase of {wheelbase:g} m — check the value and "
                               f"its unit (a car's is about a fifth to a quarter of its "
                               f"wheelbase).", el)
            mass = num(p, "mass_kg")
            lo, hi = VEHICLE_MASS_KG
            if mass is not None and mass > 0 and not lo <= mass <= hi:
                add("warning", f"Vehicle '{el.label}' has a mass of {mass:g} kg, outside the "
                               f"range of road vehicles ({lo:g} kg to {hi / 1000:g} t) — check "
                               f"the value and its unit.", el, param="mass_kg")
            pushing = [f"{name} of {v:g} {unit}" for name, key, unit in (
                ("A", "road_load_a_N", "N"), ("C", "road_load_c_N_per_kmh2", "N/(km/h)²"))
                if (v := num(p, key)) is not None and v < 0]
            if p.get("road_load_mode") == ROAD_LOAD_ABC and pushing:
                add("warning", f"Vehicle '{el.label}' has a road-load {' and '.join(pushing)} "
                               f"— a negative A or C pushes the car along, so it speeds up "
                               f"when it coasts. Check the sign.", el)
            if (p.get("road_load_mode") == ROAD_LOAD_ABC
                    and not p.get("abc_include_driveline_losses", True)):
                gears = [(g, num(model.params_of[g], "efficiency_pct"))
                         for g, c in model.cdef_of.items() if c.id in AXLE_GEAR_TYPES]
                lossy = [f"'{model.elements[g].label}' {eff:g} %"
                         for g, eff in gears if eff is not None and eff < 100]
                if lossy:
                    add("warning", f"Vehicle '{el.label}' takes its road load from coefficients "
                                   f"A/B/C, which a coast-down measures with the axle's drag in "
                                   f"them, and the axle's gears lose it again: "
                                   f"{', '.join(lossy)}. Tick 'Coefficients Include Driveline "
                                   f"Losses' unless these are dyno-set coefficients.", el)
        elif cdef.id == "boundary.ambient" and el_id == model.ambient:  # the others are unused
            t_c, p_kpa = num(p, "temperature_C"), num(p, "pressure_kPa")
            if t_c is not None and p_kpa is not None and t_c > -273.15 and p_kpa > 0:
                out = []
                if not AMBIENT_C[0] <= t_c <= AMBIENT_C[1]:
                    out.append(f"a temperature of {t_c:g} °C ({AMBIENT_C[0]:g} to {AMBIENT_C[1]:g} "
                               f"°C is usual)")
                if not AMBIENT_KPA[0] <= p_kpa <= AMBIENT_KPA[1]:
                    out.append(f"a pressure of {p_kpa:g} kPa ({AMBIENT_KPA[0]:g} to "
                               f"{AMBIENT_KPA[1]:g} kPa is usual; 1 bar = 100 kPa)")
                if out:
                    add("warning", f"'{el.label}' has {' and '.join(out)}, which gives the "
                                   f"Vehicle's drag an air density of "
                                   f"{air_density(t_c, p_kpa):.3g} kg/m³ — check the value "
                                   f"and its unit.", el)
        elif cdef.id == "battery.generic":
            cap = num(p, "capacity_kWh")
            lo, hi = BATTERY_KWH
            if cap is not None and 0 < cap < lo:
                add("warning", f"'{el.label}' has a capacity of {cap:g} kWh, too small for a "
                               f"traction battery (below {lo:g} kWh) — it would be empty "
                               f"within seconds.", el, param="capacity_kWh")
            elif cap is not None and cap > hi:
                add("warning", f"'{el.label}' has a capacity of {cap:g} kWh, far above any "
                               f"vehicle battery ({hi:g} kWh) — check the value and its "
                               f"unit.", el, param="capacity_kWh")
            soc0, soc_min = num(p, "initial_soc_pct"), num(p, "min_soc_pct")
            if soc0 is not None and soc_min is not None and soc0 <= soc_min:
                add("warning", f"'{el.label}' starts at {soc0:g} % SOC, at or below its "
                               f"minimum of {soc_min:g} % — it can deliver no energy.", el)
            cells = p.get("pack_model") == CELLS
            n_s = max(1, round(num(p, "series_cells") or 96)) if cells else 1
            table = "cell_ocv_table" if cells else "ocv_table"
            if cells:
                _cell_pack_checks(p, el, add)
            band = num(p, "soc_derate_band_pct") or 0.0
            if (not cells and band > 0 and not num(p, "max_discharge_current_A")
                    and not num(p, "min_voltage_V")):
                try:  # the most current the pack gives where the band starts
                    v = interp1(parse_table1d(p.get("ocv_table")), (soc_min or 0.0) + band)
                    r0 = max(1e-6, num(p, "internal_resistance_ohm") or 0.08)
                    amps = f" (about {v / (2.0 * r0):,.0f} A where the band starts)"
                except TableError:
                    amps = ""  # reported with the other parameters
                add("info", f"'{el.label}' has a SOC Derating Band but no Max Discharge Current "
                            f"or Minimum Pack Voltage: the band lowers the current at the pack's "
                            f"maximum-power point{amps}, far more than most loads draw, so it "
                            f"holds the motors back only close to the Minimum SOC. Set a Max "
                            f"Discharge Current for a battery management system's taper.", el)
            v_class = num(p, "voltage_class_V")
            if v_class is not None and v_class > 0:
                try:  # read at 100 % as the run reads it
                    ocv = parse_table1d(p.get(table))
                except TableError:
                    ocv = []  # reported with the other parameters
                linear = (el.tableOutside.get(table) or [""])[0] == "linear"
                v_full = n_s * interp1(ocv, 100.0, linear) if ocv else 0.0
                if v_full > v_class:
                    add("warning", f"'{el.label}' reaches {v_full:g} V open-circuit at 100 % "
                                   f"SOC, above its Voltage Class of {v_class:g} V — fewer cells "
                                   f"in series, or check the class.", el)
        elif cdef.id == "electric.constant_drive" and model.vehicle is not None:
            kw = num(p, "power_kW")
            if kw is not None and kw > AUX_LOAD_MAX_KW:
                add("warning", f"'{el.label}' draws a constant {kw:g} kW — vehicle "
                               f"auxiliaries use about 0.3–5 kW (up to about 30 kW for a "
                               f"bus's heating and air conditioning). Check the value and "
                               f"its unit.", el, param="power_kW")
        elif cdef.id in ("motor.emotor", "engine.combustion") and any(
                (num(p, k) or 100.0) != 100.0 for k in scale_keys(cdef.id)):
            _scale_checks(cdef, p, el, add)
        elif cdef.id == "electric.climate" and model.ambient is None:
            add("info", f"'{el.label}' takes the outside temperature from an Ambient, and the "
                        f"model has none: it runs at 20 °C, where it neither heats nor cools. "
                        f"Add an Ambient (Vehicle & road) and set its Temperature.", el)
        elif cdef.id == "mech.final_drive":
            ratio = num(p, "ratio")
            if ratio is not None and ratio > FINAL_DRIVE_MAX_RATIO:
                add("warning", f"'{el.label}' has a ratio of {ratio:g}, far above road "
                               f"vehicles' final drives (about 2–15) — check the value.", el, param="ratio")

    wheels = [w for dl in model.drivelines for seg in dl.segments for w in seg.wheels]
    total = sum(w.load_share for w in wheels) * 100.0
    if model.vehicle is not None and wheels and total <= 0:
        add("error", "Wheel load shares add up to 0 % — no wheel carries the vehicle's "
                     "weight, so it has no grip and cannot move. Give the wheels their share "
                     "of the weight (together 100 %).", ids=[w.el_id for w in wheels])
    elif model.vehicle is not None and wheels and abs(total - 100.0) > WHEEL_SHARE_TOL_PCT:
        split = ", ".join(f"'{model.elements[w.el_id].label}' {w.load_share * 1e4 / total:.3g} %"
                          for w in wheels)
        add("warning", f"Wheel load shares add up to {total:g} %, not 100 % — the solver scales "
                       f"them so the wheels carry the vehicle's whole weight: {split}. Set "
                       f"them to add up to 100 % to choose the split yourself.",
            ids=[w.el_id for w in wheels])
    _tyre_checks(model, wheels, add)
    h = num(model.params_of[model.vehicle], "cg_height_m") if model.vehicle is not None else None
    if wheels and h is not None and h > 0 and len({w.axle for w in wheels}) < 2:
        veh, on = model.elements[model.vehicle], wheels[0].axle
        fix = "Front on the front" if on == "Rear" else "Rear on the rear"
        add("error", f"Vehicle '{veh.label}' has a Centre of Gravity Height of {h:g} m, but all "
                     f"its wheels are on the {on} axle, so no load can shift between "
                     f"axles. Set Axle to {fix} wheels.", veh, ids=[w.el_id for w in wheels])


def _tyre_checks(model: Model, wheels: list, add: Add) -> None:
    """Wheels with a Tyre Code (MOD-48): a code that is not one, a radius
    far from the code's, and a wheel carrying more than its load index."""
    total = sum(w.load_share for w in wheels)
    mass = None
    if model.vehicle is not None:
        try:
            mass = float(model.params_of[model.vehicle].get("mass_kg", 1800))
        except (TypeError, ValueError):
            mass = None
    for w in wheels:
        p, el = model.params_of[w.el_id], model.elements[w.el_id]
        code = str(p.get("tyre_code", "") or "").strip()
        if not code:
            continue
        spec = parse_tyre_code(code)
        if spec is None:
            add("warning", f"'{el.label}' has a Tyre Code '{code}' LightSim cannot read: write it "
                           f"as on the sidewall, e.g. 205/55 R16 91V or 20.5x7.0-13.", el, param="tyre_code")
            continue
        try:
            factor = float(p.get("rolling_radius_factor", 0.97))
        except (TypeError, ValueError):
            factor = 0.97
        expected = spec.unloaded_radius_m * factor
        if abs(w.radius - expected) > 0.03 * expected:
            add("info", f"'{el.label}' has a Wheel Radius of {w.radius:g} m, but its tyre "
                        f"{spec.code} rolls on about {expected:.3f} m — retype the code to fill "
                        f"it in, or check the radius.", el)
        max_load = spec.max_load_n
        if max_load and mass and total > 0:
            load = mass * GRAVITY * w.load_share / total
            if load > max_load:
                add("warning", f"'{el.label}' carries {load / GRAVITY:,.0f} kg standing still, more "
                               f"than its tyre's load index {spec.load_index} allows "
                               f"({max_load / GRAVITY:,.0f} kg): fit a tyre with a higher load "
                               f"index, or check the Vehicle Mass and the load shares.", el)


def _scale_checks(cdef: ComponentDef, p: dict, el, add: Add) -> None:
    """A resized motor or engine (MOD-47): the scaled machine next to the
    original (info), and scales outside the range the rules hold for."""
    part = cdef.id
    limits = {d.key: d for d in cdef.parameters}
    for key in scale_keys(part):
        # a scale its limits refuse (Torque Scale -50 %) is an error with the
        # other parameters, and the machine is not resized by it: no note
        try:
            v = float(p.get(key, 100))
        except (TypeError, ValueError):
            return
        if key in limits and limits[key].range_problem(v):
            return
    lo, hi = VALID_RANGE
    for key in scale_keys(part):
        try:
            k = float(p.get(key, 100)) / 100.0
        except (TypeError, ValueError):
            continue
        if k > 0 and not lo <= k <= hi:
            add("warning", f"'{el.label}' is scaled to {k * 100:g} % ({key.replace('_pct', '')}), "
                           f"outside the {lo * 100:g}–{hi * 100:g} % the scaling rules are meant "
                           f"for: a machine this much smaller or larger is built differently. "
                           f"Use its own maps instead.", el, param=key)
    try:
        if part == "motor.emotor":
            raw = parse_table2d(p.get("full_load_torque"))
            new = scaled(part, "full_load_torque", raw, p)
            peak = (max(t for _, row in raw for _, t in row), max(t for _, row in new for _, t in row))
            power = tuple(max(t * n / RPM for _, row in fl for n, t in row) / 1000.0
                          for fl in (raw, new))
            n_top = (motor_max_rpm(raw, p.get("max_speed_rpm", 0)), motor_max_rpm(new, max_speed_rpm(p)))
            add("info", f"'{el.label}' is resized: peak torque {peak[1]:,.0f} N·m (was "
                        f"{peak[0]:,.0f}), maximum speed {n_top[1]:,.0f} 1/min (was "
                        f"{n_top[0]:,.0f}), peak power {power[1]:,.0f} kW (was {power[0]:,.0f}); "
                        f"its loss map, drag and inertia are scaled with it.", el)
        else:
            raw = parse_table1d(p.get("full_load_torque"))
            new = scaled(part, "full_load_torque", raw, p)
            power = tuple(max(t * n / RPM for n, t in fl) / 1000.0 for fl in (raw, new))
            add("info", f"'{el.label}' is resized: peak torque {max(t for _, t in new):,.0f} N·m "
                        f"(was {max(t for _, t in raw):,.0f}), peak power {power[1]:,.0f} kW "
                        f"(was {power[0]:,.0f}); its fuel map, drag and inertia are scaled with "
                        f"it, at the same fuel use per kWh.", el)
    except (TableError, ValueError):
        pass  # reported with the other parameters


def _cell_pack_checks(p: dict, el, add: Add) -> None:
    """A battery built from cells (MOD-08): what its layout gives (info),
    and cell limits that leave the cells no room (warnings)."""
    def num(key: str, default: float) -> float:
        try:
            return float(p.get(key, default))
        except (TypeError, ValueError):
            return default

    n_s, n_p = max(1, round(num("series_cells", 96))), max(1, round(num("parallel_cells", 30)))
    try:
        ocv = parse_table1d(p.get("cell_ocv_table"))
    except TableError:
        return  # reported with the other parameters
    cap = num("cell_capacity_Ah", 5.0)
    r_pack = (n_s * num("cell_resistance_ohm", 0.02) / n_p + n_s * num("interconnect_resistance_ohm", 0.0002)
              + num("contactor_resistance_ohm", 0.0005))
    v_lo, v_hi = n_s * ocv[0][1], n_s * ocv[-1][1]
    kwh = n_p * cap * n_s * ocv_mean(ocv) / 1000.0
    mass = n_s * n_p * num("cell_mass_kg", 0.07) * max(1.0, num("packaging_factor", 1.4))
    add("info", f"'{el.label}' is built from cells: {n_s}s{n_p}p of {cap:g} Ah gives "
                f"{n_p * cap:g} Ah, {kwh:.1f} kWh, {v_lo:.0f}–{v_hi:.0f} V open-circuit, "
                f"{r_pack * 1000:.1f} mΩ for a 10 s pulse at 25 °C and 50 % SOC, and about "
                f"{mass:.0f} kg (an estimate; the Vehicle Mass is not changed).", el)
    v_min, v_max = num("cell_min_voltage_V", 2.5), num("cell_max_voltage_V", 4.2)
    if v_min > 0 and v_min >= ocv[-1][1]:
        add("warning", f"'{el.label}' has a Cell Minimum Voltage of {v_min:g} V, at or above "
                       f"the cell's open-circuit voltage when full ({ocv[-1][1]:g} V): it can "
                       f"give no current. Check the value.", el, param="cell_min_voltage_V")
    if v_max > 0 and v_max <= ocv[0][1]:
        add("warning", f"'{el.label}' has a Cell Maximum Voltage of {v_max:g} V, at or below "
                       f"the cell's open-circuit voltage when empty ({ocv[0][1]:g} V): it can "
                       f"take no charge. Check the value.", el, param="cell_max_voltage_V")


def _inertia_checks(project: Project, model: Model, case_models: dict, add: Add) -> None:
    """A shaft whose parts together have no inertia: the run cannot work out
    how fast it turns (the new engine refuses the model, SINGULAR-LOOP).
    A shaft is a rigid stretch of a driveline, between its differentials,
    transfer cases and clutches (a locked differential or transfer case joins
    its sides); one part with an inertia is enough. Checked with the parts'
    own values and with each case's values over them."""
    said: set[tuple[str, ...]] = set()
    cases = {c.id: c for c in project.cases}
    for case_id, m in ((None, model), *case_models.items()):
        if m is None:
            continue
        for dl in m.drivelines:
            group = list(range(len(dl.segments)))

            def root(i: int) -> int:
                while group[i] != i:
                    i = group[i]
                return i
            for j in dl.joints:
                if j.kind == "split" and j.locked:
                    for c in (j.child_a, j.child_b):
                        if j.parent_seg >= 0 and c >= 0:
                            group[root(c)] = root(j.parent_seg)
            shafts: dict[int, list] = {}
            for i, seg in enumerate(dl.segments):
                shafts.setdefault(root(i), []).append(seg)
            for segs in shafts.values():
                parts = sorted({el for seg in segs for el in seg.element_ms
                                if el in m.elements and m.cdef_of[el].id not in JOINT_KINDS})
                if not parts or any(j > 0 for seg in segs for _, j, _ in seg.lumps):
                    continue
                key = tuple(parts)
                if key in said:
                    continue
                said.add(key)
                names = [m.elements[el].label for el in parts]
                joined = (f"'{names[0]}'" if len(names) == 1 else
                          ", ".join(f"'{n}'" for n in names[:-1]) + f" and '{names[-1]}'")
                case = cases.get(case_id) if case_id else None
                where = f" in case '{case.name}'" if case else ""
                add("error", (f"The shaft of {joined} has no inertia{where}: every part on it has an "
                              f"inertia of 0, so the run cannot work out how fast it turns."),
                    ids=parts, case=case,
                    fix="Give one of them an inertia (a wheel's or a brake disc's is typically "
                        "0.5 to 1.5 kg·m², a motor rotor's 0.02 to 0.1 kg·m²).")


def _map_checks(model: Model, add: Add) -> None:
    """Do the maps fit each other and the parts around them? A run stops where
    it reads a table outside the data of an axis set to Error (the library's
    setting for motor and engine speed and torque), so these say before the
    run where the data does not reach: a motor's maximum speed and loss map
    against its full-load map, each bus's voltage against its motors' voltage
    axis, an engine's fuel map against its full-load curve and a fuel cell's
    Maximum Current against its curve. They also name outside-the-data
    settings that do not fit their table (error) and tables set not to stop
    where the library stops (info). Tables that do not parse are reported
    with the other parameters."""
    elements, params = model.elements, model.params_of

    def table(el_id: str, key: str, two_d: bool) -> list | None:
        try:  # as the run reads it: a resized machine's maps scaled (MOD-47)
            pts = (parse_table2d if two_d else parse_table1d)(params[el_id][key])
        except (KeyError, TableError):
            return None
        return scaled(model.cdef_of[el_id].id, key, pts, params[el_id])

    def num(el_id: str, key: str, default: float) -> float:
        try:
            return float(params[el_id].get(key, default))
        except (TypeError, ValueError):
            return default

    def fmt(x: float) -> str:
        return f"{x:,.0f}" if abs(x) >= 1000 else f"{x:g}"

    def span(lo: float, hi: float) -> str:
        return fmt(lo) if lo == hi else f"{fmt(lo)}–{fmt(hi)}"

    for el_id, cdef in model.cdef_of.items():
        el, label = elements[el_id], elements[el_id].label
        for key, own in el.tableOutside.items():
            if cdef.id == MAP_BLOCK and key == "maps":
                # a Map block's rules are one per input (docs/spec/tables.md)
                inputs = sum(p.direction == "input" for p in el.dynamicPorts or [])
                if len(own) != inputs:
                    add("error", f"'{label}' has {len(own)} outside-the-data settings for its "
                                 f"{inputs} inputs (one per input) — the run ignores them.", el, param="maps")
                continue
            pdef = next((p for p in cdef.parameters
                         if p.key == key and p.axes and p.axes[0].outside), None)
            if pdef is None or len(own) != len(pdef.axes or []):
                add("error", f"'{label}' has an outside-the-data setting for '{key}' that does "
                             f"not fit its tables (one setting per axis of a table) — the run "
                             f"ignores it.", el)
                continue
            relaxed = [f"{a.name} ({pol.capitalize()})" for a, pol in zip(pdef.axes, own)
                       if a.outside == "error" and pol != "error"]
            if relaxed:
                add("info", f"'{label}.{pdef.label}' does not stop the run outside its "
                            f"{' and '.join(relaxed)} data, as the library does — the run "
                            f"summary says how long and how far it went outside.", el, param=pdef.key)

        if cdef.id == "motor.emotor":
            fl, loss = table(el_id, "full_load_torque", True), table(el_id, "power_loss", True)
            if not fl or not loss:
                continue
            n_curve = motor_max_rpm(fl, 0)
            n_max = motor_max_rpm(fl, max_speed_rpm(params[el_id]))
            if n_max > n_curve:
                add("warning", f"E-Motor '{label}': its Maximum Speed ({fmt(n_max)} 1/min) is "
                               f"beyond its full-load data, which ends at {fmt(n_curve)} 1/min — "
                               f"lower it or extend the map.", el, param="max_speed_rpm")
            rng = inner_range(fl)
            if rng and rng[0] > 0:
                add("warning", f"E-Motor '{label}': its full-load data starts at "
                               f"{fmt(rng[0])} 1/min but the motor starts from 0 — extend the "
                               f"map down to 0 1/min.", el, param="full_load_torque")
            if len(loss) > 1 and math.isfinite(n_max) and (loss[0][0] > 0 or loss[-1][0] < n_max):
                add("warning", f"E-Motor '{label}': its loss map covers {span(loss[0][0], loss[-1][0])} "
                               f"1/min but the motor runs from 0 to its maximum speed of "
                               f"{fmt(n_max)} 1/min — extend the map.", el, param="power_loss")
            rng = inner_range(loss)
            need = max(v for _, p in fl for _, v in p) * max(
                1.0, num(el_id, "q4_torque_scale_pct", 100.0) / 100.0)
            if rng and (rng[0] > 0 or rng[1] < need):
                add("warning", f"E-Motor '{label}': its loss map covers {span(*rng)} N·m but the "
                               f"motor gives up to {fmt(need)} N·m (full-load peak × generator "
                               f"torque scale) — extend the map.", el, param="power_loss")
        elif cdef.id == "engine.combustion":
            efl, fm = table(el_id, "full_load_torque", False), table(el_id, "fuel_map", True)
            if not efl or not fm:
                continue
            if len(fm) > 1 and (fm[0][0] > efl[0][0] or fm[-1][0] < efl[-1][0]):
                add("warning", f"Engine '{label}': its fuel map covers {span(fm[0][0], fm[-1][0])} "
                               f"1/min but its full-load curve runs "
                               f"{span(efl[0][0], efl[-1][0])} 1/min — extend the map.", el,
                    param="fuel_map")
            rng, peak = inner_range(fm), max(v for _, v in efl)
            if rng and (rng[0] > 0 or rng[1] < peak):
                add("warning", f"Engine '{label}': its fuel map covers {span(*rng)} N·m but the "
                               f"engine gives up to {fmt(peak)} N·m — extend the map.", el, param="fuel_map")
        elif cdef.id == "fuelcell.stack":
            pol, i_max = table(el_id, "polarization", False), num(el_id, "max_current_A", 400.0)
            if pol and len(pol) > 1 and pol[0][0] > 0:
                add("warning", f"Fuel cell '{label}': its polarization curve starts at "
                               f"{fmt(pol[0][0])} A but the stack starts from 0 A — extend the "
                               f"curve down to 0 A.", el, param="polarization")
            if pol and len(pol) > 1 and pol[-1][0] < i_max:
                add("warning", f"Fuel cell '{label}': its polarization curve covers "
                               f"{span(pol[0][0], pol[-1][0])} A but its Maximum Current is "
                               f"{fmt(i_max)} A — extend the curve or lower the Maximum Current.", el)

    # the voltage each bus's source holds against its motors' voltage axis
    for bus in model.buses:
        src = bus.battery or bus.vsource or bus.fuelcell or (bus.dcdc_out or [None])[0]
        if src is None or not bus.motors:
            continue
        if bus.battery:
            cells = params[src].get("pack_model") == CELLS
            ocv = table(src, "cell_ocv_table" if cells else "ocv_table", False)
            if not ocv:
                continue
            n_s = max(1, round(num(src, "series_cells", 96))) if cells else 1
            volts = (n_s * min(v for _, v in ocv), n_s * max(v for _, v in ocv))
        elif bus.fuelcell:
            pol = table(src, "polarization", False)
            if not pol:
                continue
            volts = (interp1(pol, num(src, "max_current_A", 400.0)), interp1(pol, 0.0))
        else:
            v = num(src, "voltage_V" if bus.vsource else "output_voltage_V", 0.0)
            volts = (v, v)
        for m in bus.motors:
            fl = table(m, "full_load_torque", True)
            if fl and len(fl) > 1 and (volts[0] < fl[0][0] or volts[1] > fl[-1][0]):
                add("warning", f"E-Motor '{elements[m].label}' is fed {span(*volts)} V by "
                               f"'{elements[src].label}', outside the "
                               f"{span(fl[0][0], fl[-1][0])} V of its full-load data.",
                    elements[m])
