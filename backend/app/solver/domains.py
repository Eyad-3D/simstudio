"""Wholesale-wrapped domain slaves (Phase 1.4).

The former monolithic step loop is decomposed into six slaves, all stepped
by the co-simulation master at every solver step (≤ MAX_SUBSTEP) in this
order:

    control → gear → limits → driver → mechanical+vehicle → electrical

"limits" and the start of the mechanical step form the source-limit
handshake: each electrical bus states what its source can deliver and
absorb over the step before any motor torque is applied, so motors never
draw power a source does not have and never feed back more than it takes.

The pass bodies are moved verbatim; shared physics state lives in a single
:class:`RunContext` that every slave reads and writes — the honest wrap
stage. True decoupling (declared variables exchanged through the master's
pool, per-component model extraction, tanks as their own slaves) is the
next phase; until then the physics slaves integrate with ``ctx.dt`` (the
current solver step, equal to their ``h``) and the control slave uses its
``do_step(t, h)`` arguments.
"""
from __future__ import annotations

import math
from collections import defaultdict
from dataclasses import dataclass
from typing import Optional

from .. import script_trust
from ..fmu import FmuError, FmuFileError
from .battery import CELLS, PACK, CellPack, rc_horizon
from .climate import ClimateState, climate_power
from .energy import FUEL_LHV_MJ, H2_LHV_J_PER_KG, ROAD_TERMS, EnergyBook, book_linear
from .maps import Map, MapUse, TableError, interp1, parse_table1d, parse_table2d, past_value
from .network import ROAD_LOAD_ABC, BrakeRef, Driveline, Joint, Model, Segment, SourceRef
from .profiles import distance_axis, interp_profile, parse_profile
from .runtime import (
    AIR_DENSITY,
    AMBIENT_C,
    AMBIENT_KPA,
    GRAVITY,
    RPM,
    SPEED_LIMIT_BAND,
    V_EPS,
    W_EPS,
    BatteryState,
    DrivelineState,
    DrivePlan,
    EngineCache,
    FuelCellCache,
    MotorCache,
    Runtime,
    SingularMatrixError,
    TankState,
    TerminalCheck,
    _sign,
    air_density,
    axle_load_shift,
    make_plan,
    motor_max_rpm,
    ocv_mean,
    output_power_cap_w,
    power_limit_margin,
    solve_linear,
    tyre_mu,
)
from .sandbox import STRICT, ScriptSandbox, ScriptSpec, why_no_strict_sandbox
from .scaling import max_speed_rpm, scaled
from .scripting import ScriptError
from .slave import ParamResult, Slave, StepResult, VarDef, split_var

FMU_COMPONENT = "signal.fmu"  # app/fmu/block.COMPONENT_ID


class ModelInitError(Exception):
    """Element caches could not be built (bad tables / scripts)."""

    def __init__(self, messages: list[str]):
        super().__init__("; ".join(messages))
        self.messages = messages


@dataclass
class DrivelineLayout:
    """What the solver step needs from a driveline's plan that changes only
    when the plan is rebuilt (gear shift, lock toggle), worked out once per
    plan instead of every solver step."""

    # per segment: (i, k, J·g_i·g_k) for i ≤ k with g_i ≠ 0 — its inertia in
    # the mass matrix
    inertia: list[list[tuple[int, int, float]]]
    # per segment: (i, k, g_i, g_k) for i ≤ k with g_i ≠ 0 — for tire damping
    pairs: list[list[tuple[int, int, float, float]]]
    # per segment: the coordinate a static brake hold acts on, if any
    hold_coord: list[int | None]
    # per coordinate: a segment with brakes moves with it
    braked: list[bool]
    # clutches: (joint, g of side a, g of side b, (i, k, r_i, r_k) of a − b)
    clutches: list[tuple[Joint, list[float], list[float], list[tuple[int, int, float, float]]]]
    # per segment: the clutch torques acting on it, for its gear losses —
    # (clutch index, clutch torque → torque at the reference axis, region)
    clutch_arms: list[list[tuple[int, float, int]]]
    has_wheels: bool
    # motors for the driver's recuperation estimate: (segment, motor, ratio)
    motors: list[tuple[int, SourceRef, float]]


def through_gears(seg: Segment, t_at: list[float], omega: float) -> float:
    """The net torque that reaches a segment's output from the torques
    entering its regions (``t_at``, at the reference axis, which it uses
    up), after the losses of the gear stages on the way. Each stage passes
    on ``eff`` × the net torque through it when that power flows towards
    the output, and asks 1/``eff`` × when it flows back (regeneration, a
    dragged engine), so the losses do not depend on the axis the segment
    was walked from."""
    stages = seg.stages
    for r in reversed(seg.stage_order):  # the outermost regions first
        t = t_at[r]
        if t:
            stage = stages[r]
            t_at[stage.parent] += t * stage.eff if t * omega >= 0 else t / stage.eff
    return t_at[seg.out_region]


def full_torque(mc: MotorCache, volts: float, rpm: float, drive: bool = True) -> float:
    """An E-Motor's full-load torque at the bus voltage and its speed (at or
    below its maximum speed); driving (``drive``), it falls to zero over the
    last 2 % below the maximum speed."""
    t_full = mc.full_load.at(volts, rpm)
    if drive and rpm > mc.max_rpm * (1.0 - SPEED_LIMIT_BAND):
        t_full *= max(0.0, mc.max_rpm - rpm) / (SPEED_LIMIT_BAND * mc.max_rpm)
    return t_full


class RunContext:
    """All shared solver state for one run — the former closure variables of
    simulate(), promoted to attributes so the domain slaves can share them.

    With ``workers`` False it starts no Script or FMU worker: the new
    engine's path (new_engine.py) builds one, never steps it, and reads the
    project's parts from it as today's engine does (each battery's capacity
    and checks, each motor's maximum speed, each driveline's parts, each
    table's axes), filling in their totals from its own run."""

    def __init__(
        self,
        project,
        model: Model,
        rt: Runtime,
        gear_of: dict[str, float],
        case_overrides: dict,
        workers: bool = True,
    ):
        self.project = project
        self.model = model
        self.rt = rt
        self.gear_of = gear_of
        self.case_overrides = case_overrides
        self.dt = 0.0  # current solver step (set by simulate before stepping)
        self.t = 0.0  # its start time (set by simulate before stepping)
        # How far the run went past its data, the one place to read it: a
        # maps.MapUse per axis of every table the run reads (table()) and one
        # per E-Motor and Engine for its maximum speed (what = "maximum
        # speed": a motor's Maximum Speed, an engine's full-load curve's last
        # speed). The run summary lists the records with outside_s > 0.
        self.map_use: list[MapUse] = []
        self.maps: dict[tuple[str, str], Map] = {}  # each table read, by (element, key)
        self.amb_id = model.ambient  # sets the air density (None: 20 °C, 101.325 kPa)

        # ---- element caches --------------------------------------------------
        self.batteries: dict[str, BatteryState] = {}
        self.motors: dict[str, MotorCache] = {}
        self.engines: dict[str, EngineCache] = {}
        self.fuelcells: dict[str, FuelCellCache] = {}
        self.tanks: dict[str, TankState] = {}
        self.lookup_cache: dict[str, tuple[Map, Map]] = {}
        # Climate Control parts: their demand table and what they did last step
        self.climate: dict[str, tuple[Map, ClimateState]] = {}
        self.profile_cache: dict[str, list[tuple[float, float]]] = {}
        self.sources = [(el_id, cdef.id) for el_id, cdef in model.cdef_of.items()
                        if cdef.id in ("signal.constant", "signal.driving_task")]
        self.pid_state: dict[str, dict[str, float]] = {}
        table_errors: list[str] = []
        for el_id, cdef in model.cdef_of.items():
            p = self.params(el_id)
            label = model.elements[el_id].label
            try:
                if cdef.id == "battery.generic":
                    cells = self.cell_pack(el_id, p)
                    if cells is not None and cells.cells:  # built from cells (MOD-08)
                        ocv_map = self.table(el_id, "cell_ocv_table")
                        cells.cell_ocv = Map(ocv_map.pts, ocv_map.name, ocv_map.policy,
                                             ocv_map.uses)
                        ocv_map = Map([(x, v * cells.ns) for x, v in ocv_map.pts],
                                      f"{ocv_map.name} × {cells.ns} in series",
                                      ocv_map.policy, ocv_map.uses)
                        q_ah = cells.np * cells.cell_ah
                    else:
                        ocv_map = self.table(el_id, "ocv_table")
                        # Usable Capacity is the open-circuit energy from full to
                        # empty; without a Charge Capacity (old projects have none)
                        # the amp-hours come from it at the OCV table's mean voltage
                        q_ah = max(0.0, float(p.get("capacity_Ah", 0) or 0)) or (
                            max(1e-3, float(p.get("capacity_kWh", 60))) * 1000.0
                            / max(1e-6, ocv_mean(ocv_map.pts, ocv_map.linear[0])))
                    b = BatteryState(
                        el_id=el_id,
                        soc=float(p.get("initial_soc_pct", 90)) / 100.0,
                        q_ah=q_ah,
                        min_soc=float(p.get("min_soc_pct", 10)) / 100.0,
                        r0=max(1e-6, float(p.get("internal_resistance_ohm", 0.08))),
                        r1=max(0.0, float(p.get("rc_resistance_ohm", 0))),
                        tau=max(0.0, float(p.get("rc_time_constant_s", 0))),
                        max_charge_w=max(0.0, float(p.get("max_charge_power_kW", 120))) * 1000.0,
                        ocv_map=ocv_map,
                        eta_charge=min(1.0, max(1e-3, float(
                            p.get("coulombic_efficiency_pct", 100)) / 100.0)),
                    )
                    b.cells = cells
                    if cells is not None:
                        cells.soc_weak = b.soc
                        if cells.cells:  # the resistance of a pulse starting now
                            cells.r_cell_now = cells.r_cell(b.soc_pct(), self.ambient_c(), 0.0)
                            if cells.weak:
                                cells.r_weak_now = cells.r_weak(self.ambient_c(), 0.0)
                            b.r0 = cells.r_pack(cells.r_cell_now, cells.r_weak_now)
                            cells.v_cell = (min(cells.ocv_cells(b.soc)), max(cells.ocv_cells(b.soc)))
                    # read without the Error check: the first step stops the
                    # run, with its time, if the SOC is outside an Error axis
                    b.v_term = interp1(ocv_map.pts, b.soc_pct(), ocv_map.linear[0])
                    b.p_cap_w = output_power_cap_w(p)
                    limit_kw = float(p.get("output_power_limit_kW", 0) or 0)
                    v_class = float(p.get("voltage_class_V", 0) or 0)
                    if limit_kw > 0 or v_class > 0:
                        b.check = TerminalCheck(
                            limit_w=max(0.0, limit_kw) * 1000.0,
                            window_s=max(0.0, float(p.get("power_limit_window_s", 0) or 0)),
                            v_class=max(0.0, v_class),
                            v_full=interp1(ocv_map.pts, 100.0, ocv_map.linear[0]),
                            enforced=bool(p.get("power_limit_enforced", True)),
                            margin_pct=power_limit_margin(p) if b.p_cap_w < math.inf else 0.0,
                            v_peak=b.v_term, v_min=b.v_term)
                    self.batteries[el_id] = b
                elif cdef.id == "motor.emotor":
                    full_load = self.table(el_id, "full_load_torque")
                    max_rpm = motor_max_rpm(full_load.pts, max_speed_rpm(p))
                    self.motors[el_id] = MotorCache(
                        el_id=el_id,
                        full_load=full_load,
                        loss=self.table(el_id, "power_loss"),
                        drag=self.table(el_id, "drag_torque"),
                        q4_scale=max(0.0, float(p.get("q4_torque_scale_pct", 100)) / 100.0),
                        max_rpm=max_rpm,
                        speed_use=self.speed_use(el_id, max_rpm),
                    )
                elif cdef.id == "engine.combustion":
                    full_load = self.table(el_id, "full_load_torque")
                    self.engines[el_id] = EngineCache(
                        el_id=el_id,
                        full_load=full_load,
                        drag=self.table(el_id, "drag_torque"),
                        fuel_map=self.table(el_id, "fuel_map"),
                        idle_rpm=max(1.0, float(p.get("idle_speed_rpm", 800))),
                        reentry_rpm=float(p.get("fuel_cut_reentry_rpm", 1100)),
                        speed_use=self.speed_use(el_id, full_load.pts[-1][0]),
                    )
                elif cdef.id == "fuelcell.stack":
                    self.fuelcells[el_id] = FuelCellCache(
                        el_id=el_id,
                        pol=self.table(el_id, "polarization"),
                        i_max=max(1.0, float(p.get("max_current_A", 400))),
                        h2_g_per_kwh=max(0.0, float(p.get("h2_per_kwh_g", 55))),
                    )
                elif cdef.id in ("fuel.tank", "fuel.h2_tank"):
                    cap = max(1e-3, float(p.get("capacity_kg", 45)))
                    self.tanks[el_id] = TankState(
                        el_id=el_id, capacity_kg=cap,
                        mass_kg=cap * max(0.0, min(1.0, float(p.get("initial_fill_pct", 90)) / 100.0)),
                    )
                elif cdef.id == "electric.climate":
                    self.climate[el_id] = (self.table(el_id, "demand_table"), ClimateState())
                elif cdef.id == "signal.lookup":
                    self.lookup_cache[el_id] = (self.table(el_id, "table_1d"),
                                                self.table(el_id, "table_2d"))
                elif cdef.id == "control.pid":
                    self.pid_state[el_id] = {"integral": 0.0, "prev_err": 0.0}
                elif cdef.id == "control.traction":
                    # the limit's integral part, and when the launch began (None:
                    # not launching)
                    self.pid_state[el_id] = {"integral": 1.0, "launch_t": None}
            except TableError as e:
                table_errors.append(f"'{label}': {e}")
        if table_errors:
            raise ModelInitError(table_errors)

        # Script blocks run in a locked-down worker process (app/solver/
        # sandbox.py): one worker for the whole run, reused every step, with the
        # block's state kept in the worker. Only built when the model has Script
        # blocks, so a model without them starts no worker.
        # A strict run (an AI agent's, app/ai) must run Script blocks and FMUs
        # OS-confined, and is refused when that cannot be set up — never a
        # silent fall-back to the weaker worker (PLT-35). A person's run in the
        # app leaves STRICT False and keeps today's best-effort isolation.
        strict = STRICT.get()
        self.sandbox: ScriptSandbox | None = None
        script_specs: list[ScriptSpec] = []
        for el_id in model.signal_blocks:
            if model.cdef_of[el_id].id != "signal.script":
                continue
            el = model.elements[el_id]
            script_specs.append(ScriptSpec(
                el_id=el_id,
                label=el.label,
                code=str(self.params(el_id).get("code", "")),
                input_keys=[p.id for p in (el.dynamicPorts or [])
                            if p.direction == "input"],
                params=dict(self.params(el_id)),
            ))
        if script_specs and workers:
            if strict:
                # A strict agent run is made safe by the OS sandbox, not by a
                # per-user approval: the run is refused when the sandbox cannot
                # be set up, so the agent never waits on a person (the owner's
                # hands-off decision, 1 November 2026). script_trust is for a
                # person's run in the app, which leaves STRICT False.
                if why := why_no_strict_sandbox():
                    raise ModelInitError([why])
            else:
                # Only code this user has approved runs (app/script_trust.py).
                try:
                    script_trust.check([(sp.label, sp.code) for sp in script_specs])
                except script_trust.ScriptsNotApproved as e:
                    raise ModelInitError([str(e)])
            try:
                self.sandbox = ScriptSandbox(script_specs, strict=strict)
            except ScriptError as e:
                raise ModelInitError([str(e)])

        # FMU blocks (STD-01): one locked-down worker process per block, so
        # the FMU's compiled code never runs in the engine. Only built when
        # the model has FMU blocks.
        self.fmus: dict = {}  # element id -> fmu.sandbox.FmuSandbox
        fmu_ids = [el_id for el_id in model.signal_blocks
                   if model.cdef_of[el_id].id == FMU_COMPONENT]
        if fmu_ids and workers:
            if strict and (why := why_no_strict_sandbox()):
                raise ModelInitError([why])
            # imported here: the FMU worker process imports this package, and
            # the FMU modules import the worker
            from ..fmu.block import spec_for as fmu_spec_for
            from ..fmu.sandbox import FmuSandbox
            self.fmu_ports: dict[str, tuple[list[str], list[str]]] = {}
            try:
                for el_id in fmu_ids:
                    el = model.elements[el_id]
                    ports = list(el.dynamicPorts or [])
                    spec = fmu_spec_for(el_id, el.label, self.params(el_id), ports)
                    self.fmu_ports[el_id] = (
                        [p.id for p in ports if p.direction == "input"],
                        [p.id for p in ports if p.direction == "output"])
                    self.fmus[el_id] = FmuSandbox(spec, strict=strict)
            except (FmuError, FmuFileError) as e:
                self.close_sandboxes()
                raise ModelInitError([str(e)])
            except Exception as e:  # noqa: BLE001 — a plain message, never a 500
                self.close_sandboxes()
                raise ModelInitError([f"FMU '{model.elements[el_id].label}' could not be set "
                                      f"up: {e}"]) from e

        # ---- driveline & vehicle states --------------------------------------
        self.veh_id = model.vehicle
        veh_p = self.params(self.veh_id) if self.veh_id else {}
        self.veh_mass = max(1.0, float(veh_p.get("mass_kg", 1800))) if self.veh_id else 0.0
        self.v = max(0.0, float(veh_p.get("initial_speed_kmh", 0)) / 3.6) if self.veh_id else 0.0
        self.distance = 0.0
        # the case ends when the vehicle has driven this far, m (None: at its duration)
        self.end_distance: float | None = None
        amb_p = self.params(self.amb_id) if self.amb_id else {}
        self.rho = air_density(max(-273.0, float(amb_p.get("temperature_C", 20))),
                               max(0.0, float(amb_p.get("pressure_kPa", 101.325))))
        # the road's slope this step (set from the grade at the start of the
        # mechanical step): the weight's share along and normal to the road
        self.slope_sin, self.slope_cos = 0.0, 1.0
        # the vehicle's acceleration over the last solver step (0 while held
        # at rest), which sets this step's load transfer
        self.accel = 0.0
        self.driver_integral = 0.0
        self.performance = False  # a performance-test case (set by simulate)
        self.full_throttle = False  # an acceleration test (set by simulate)
        # solver time with a driven wheel at the tyres' grip limit (counted in
        # acceleration tests only)
        self.grip_limited_s = 0.0
        self.lap = None  # a lap case's lap run (lapsim.LapRun, set by simulate)

        self.dls = [DrivelineState(dl=dl) for dl in model.drivelines]
        # the gear each gearbox's driveline was built in (its default gear
        # unless the caller chose one); a first control sample asking for it
        # changes nothing
        for dl in model.drivelines:
            for seg in dl.segments:
                for gb in seg.gearboxes:
                    gear_of.setdefault(gb.el_id, float(
                        self.params(gb.el_id).get("default_gear", 1) or 1))
        self.gears_checked = False  # the first gear check is initialisation
        self.normalize_wheel_loads()
        # bumped whenever a driveline or its plan changes (gear shift, lock
        # toggle), so cached views of them (routed state getters) refresh
        self.layout_version = 0
        for st in self.dls:
            self.rebuild_plan(st, initial=True)

        # bus lookups
        self.motor_bus: dict[str, object] = {}
        for bus in model.buses:
            for m_id in bus.motors:
                self.motor_bus[m_id] = bus
        self.bus_motors = {bus.id: [self.motors[m] for m in bus.motors if m in self.motors]
                           for bus in model.buses}
        self.bus_voltage: dict[int, float] = {}
        for bus in model.buses:
            if bus.battery:
                self.bus_voltage[bus.id] = self.batteries[bus.battery].v_term
            elif bus.vsource:
                self.bus_voltage[bus.id] = float(self.params(bus.vsource).get("voltage_V", 400))
            elif bus.fuelcell:
                pol = self.fuelcells[bus.fuelcell].pol
                self.bus_voltage[bus.id] = interp1(pol.pts, 0.0, pol.linear[0])
            elif bus.dcdc_out:
                self.bus_voltage[bus.id] = float(
                    self.params(bus.dcdc_out[0]).get("output_voltage_V", 400))
            else:
                self.bus_voltage[bus.id] = 0.0

        self.vsource_energy_wh: dict[str, float] = defaultdict(float)
        self.dcdc_flows: dict[str, tuple[float, float]] = {}
        self.bus_loads: dict[int, float] = {}
        self.last_forces: dict[str, float] = {}

        # source trees: a bus with its own source (or none) plus the buses
        # DC-DC converters feed from it, as [(bus, feeding DC-DC, parent bus)]
        self.dcdc_in_bus = {d: bus for bus in model.buses for d in bus.dcdc_in}
        # converters feeding a battery bus run at their power setpoint
        self.setpoint_dcdcs = {d for bus in model.buses if bus.battery for d in bus.dcdc_out}
        parent_of: dict[int, tuple[str, object]] = {}
        for bus in model.buses:
            if not (bus.battery or bus.vsource or bus.fuelcell) and bus.dcdc_out:
                up = self.dcdc_in_bus.get(bus.dcdc_out[0])
                if up is not None and up is not bus:
                    parent_of[bus.id] = (bus.dcdc_out[0], up)
        self.bus_tree: dict[int, list[tuple[object, str | None, object]]] = {}
        for root in model.buses:
            if root.id in parent_of:
                continue
            nodes = [(root, None, None)]
            for node, _, _ in nodes:  # grows while iterating: breadth-first
                nodes.extend((b, parent_of[b.id][0], node) for b in model.buses
                             if b.id in parent_of and parent_of[b.id][1] is node)
            self.bus_tree[root.id] = nodes
        # handshake results for the current solver step (update_source_limits)
        self.source_window: dict[int, tuple[float, float]] = {}  # root → (deliver, absorb) W
        self.motor_room: dict[int, tuple[float, float]] = {}  # root → motor (lo, hi) W
        self.regen_room_w: dict[int, float] = {}  # bus → power its motors may feed back
        self.fixed_served_w: dict[int, float] = {}  # bus → served consumers + setpoints
        self.consumer_w: dict[str, float] = {}  # served consumer power
        self.dcdc_setpoint_w: dict[str, float] = {}  # setpoint DC-DC output allowed
        # per-step electrical energy balance: what no source supplied or took
        self.residual_wh = 0.0
        self.throughput_wh = 0.0
        # every part's energy in, out, lost and stored (MOD-10)
        self.book = EnergyBook()
        self.vsource_w: dict[str, float] = {}  # each voltage source's power this step
        self.wheel_end_force: dict[str, float] = {}  # tyre force at the step's end speeds, N
        # the tyre force the axle felt over the step (its implicit part
        # included), N
        self.wheel_axle_force: dict[str, float] = {}
        self.v_mid = 0.0  # the vehicle's mean speed over the last solver step, m/s
        # the road-load powers of the last solver step, W (Vehicle channels),
        # and their energies over the run, J, in ROAD_TERMS' order
        self.road_w = [0.0] * 4
        self.road_j = [0.0] * 4
        self.veh_j = [0.0] * 7  # the Vehicle's running totals (book_vehicle)
        self.elec_book: tuple | None = None  # see electrical_book
        # each driveline's rotating parts: kinetic energy gained, J, their
        # inertias per segment, and the speeds its plan opened with
        self.rot_ke_j = [0.0] * len(self.dls)
        # ... and lost at engagements no part took (RunContext.carry_over), J
        self.rot_loss_j = [0.0] * len(self.dls)
        self.rot_inertia: list[list[float]] = [[] for _ in self.dls]
        self.rot_first: list[list[float] | None] = [None] * len(self.dls)
        self.mech_key: int | None = None  # see mech_book
        self.gear_powers_n = -1  # see gear_powers
        self.mech_cache: tuple = ((), {})
        tank_p = self.params(model.fuel_tank) if model.fuel_tank else {}
        self.fuel_lhv = max(1e-3, float(tank_p.get("lhv_MJ_per_kg", FUEL_LHV_MJ))) * 1e6  # J/kg
        # the parts that book themselves where they work out their power
        for cache in (*self.batteries.values(), *self.motors.values(), *self.engines.values()):
            cache.flow = self.flow(cache.el_id)
        self.consumer_flow = {c_id: self.flow(c_id) for bus in model.buses
                              for c_id in bus.consumers}
        # parts booked by book_electrical (rare: it runs only when there are any)
        self.rare_flows = bool(self.fuelcells or any(
            bus.vsource or bus.dcdc_in or bus.dcdc_out for bus in model.buses))

    # ---- shared helpers ---------------------------------------------------------

    def close_sandboxes(self) -> None:
        """Stop the run's worker processes (Script blocks and FMUs)."""
        if getattr(self, "sandbox", None) is not None:
            self.sandbox.close()
        for fmu in getattr(self, "fmus", {}).values():
            fmu.close()

    def params(self, el_id: str) -> dict:
        return self.model.params_of[el_id]

    def ambient_c(self) -> float:
        """The outside air temperature, °C: the first Ambient's (read each
        time, so case values, sweeps and live edits apply), 20 °C without
        one. Never at or below absolute zero."""
        if not self.amb_id:
            return 20.0
        return max(-273.0, float(self.params(self.amb_id).get("temperature_C", 20)))

    def read_ambient(self, t: float, rho: float | None = None, ap: dict | None = None) -> None:
        """The air density the Vehicle's drag sees, from the Ambient (read
        every step: live edits, case values and sweeps apply), and a warning
        once when the air is outside the usual: Data Checks refuse air at or
        below absolute zero or 0 kPa and warn outside the usual air, but
        never see a study's point, a sweep or a live edit, which must not
        crash and is warned about here. ``rho``: the density another engine's
        run used, said instead of today's (the new engine's path asks this
        once at the run's start, and at each live edit of the Ambient with
        ``ap``, its values from then on)."""
        if not self.amb_id:
            return
        ap = self.params(self.amb_id) if ap is None else ap
        t_c = float(ap.get("temperature_C", 20))
        p_kpa = float(ap.get("pressure_kPa", 101.325))
        self.rho = air_density(max(-273.0, t_c), max(0.0, p_kpa)) if rho is None else rho
        if not (AMBIENT_C[0] <= t_c <= AMBIENT_C[1] and AMBIENT_KPA[0] <= p_kpa <= AMBIENT_KPA[1]):
            self.rt.warn_once(
                f"ambient:{self.amb_id}",
                f"'{self.model.elements[self.amb_id].label}' is at {t_c:g} °C and "
                f"{p_kpa:g} kPa at t = {t:.2f} s, outside the usual {AMBIENT_C[0]:g} to "
                f"{AMBIENT_C[1]:g} °C and {AMBIENT_KPA[0]:g} to {AMBIENT_KPA[1]:g} kPa "
                f"(1 bar = 100 kPa), which gives the Vehicle's drag an air density "
                f"of {self.rho:.3g} kg/m³ — check the value and its unit.")

    def wheels_lift(self, lifted: str, t: float) -> None:
        """Say once that the Vehicle's wheels on an axle ("Front", "Rear")
        or all of them ("Both") lift off the road at ``t``."""
        which, rest = (("All the", "") if lifted == "Both" else
                       (f"The {lifted.lower()}", " and the other wheels carry it all"))
        self.rt.warn_once(
            f"lift:{self.veh_id}",
            f"{which} wheels of Vehicle '{self.model.elements[self.veh_id].label}' lift "
            f"off the road at t = {t:.2f} s: they carry no load{rest} (LightSim does "
            f"not model the car pitching or tipping over). Check the Centre of Gravity "
            f"Height, the Wheelbase and the Downforce Area.")

    def no_supply(self, el_id: str) -> None:
        """Say once that an E-Motor has no live electrical supply (its bus
        at 1 V or less)."""
        self.rt.warn_once(f"deadbus:{el_id}",
                          f"E-Motor '{self.model.elements[el_id].label}' has no live electrical "
                          f"supply — it produces no torque.")

    def cell_pack(self, el_id: str, p: dict) -> CellPack | None:
        """A battery's cells (Defined By: Cells), or its pack-level limits
        (Pack values with a current or voltage limit or a derating band), or
        None (a pack with no limits: as before 0.3)."""
        def num(key: str, default: float) -> float:
            return float(p.get(key, default) or 0)

        band = max(0.0, num("soc_derate_band_pct", 0)) / 100.0
        if str(p.get("pack_model", PACK)) == CELLS:
            ns = max(1, int(round(num("series_cells", 96))))
            n_par = max(1, int(round(num("parallel_cells", 30))))
            return CellPack(
                ns=ns, np=n_par, cells=True,
                cell_ah=max(1e-6, num("cell_capacity_Ah", 5.0)),
                v_min=max(0.0, num("cell_min_voltage_V", 2.5)),
                v_max=max(0.0, num("cell_max_voltage_V", 4.2)),
                dcr=max(1e-9, num("cell_resistance_ohm", 0.02)),
                r_factor=self.table(el_id, "cell_resistance_factor"),
                t_factor=self.table(el_id, "cell_temperature_factor"),
                i_dis=max(0.0, num("cell_max_discharge_A", 15)),
                i_dis_peak=max(0.0, num("cell_peak_discharge_A", 30)),
                i_ch=max(0.0, num("cell_max_charge_A", 5)),
                i_ch_peak=max(0.0, num("cell_peak_charge_A", 10)),
                peak_s=max(0.0, num("cell_peak_duration_s", 10)),
                r_ic=max(0.0, num("interconnect_resistance_ohm", 0.0002)),
                r_contactor=max(0.0, num("contactor_resistance_ohm", 0.0005)),
                weak_cap=min(1.0, max(1e-3, num("weak_cell_capacity_pct", 100) / 100.0)),
                weak_res=max(0.5, num("weak_cell_resistance_pct", 100) / 100.0),
                mass_kg=ns * n_par * max(0.0, num("cell_mass_kg", 0.07))
                * max(1.0, num("packaging_factor", 1.4)),
                band=band)
        limits = [max(0.0, num(k, 0)) for k in ("max_discharge_current_A", "max_charge_current_A",
                                                "min_voltage_V", "max_voltage_V")]
        if not any(limits) and not band:
            return None
        return CellPack(i_dis=limits[0], i_ch=limits[1], v_min=limits[2], v_max=limits[3],
                        band=band)

    def consumer_demand_w(self, c_id: str) -> float:
        """The power an electrical consumer asks for this solver step, W: a
        Power Consumer's demand input or Constant Power Draw; a Climate
        Control's heating or cooling at the outside temperature."""
        rt = self.rt
        if c_id in self.climate:
            demand, st = self.climate[c_id]
            on = rt.read_signal(c_id, "sig_on_in")
            t_out = self.ambient_c()
            q_kw = demand.at(t_out) if on is None or on >= 0.5 else 0.0
            if q_kw:
                self.used(demand, t_out)
            p_kw, st.cop = climate_power(q_kw, t_out, self.params(c_id))
            st.heat_w, st.asked_w = q_kw * 1000.0, p_kw * 1000.0
            return st.asked_w
        p_kw = rt.read_signal(c_id, "sig_demand_in")
        if p_kw is None:
            p_kw = float(self.params(c_id).get("power_kW", 0))
        return max(0.0, p_kw) * 1000.0

    def table(self, el_id: str, key: str) -> Map:
        """A table parameter as a Map. Its "outside the data" setting per
        axis is the element's own (tableOutside) when that names one per
        axis, else the library's (Clamp where the library names none)."""
        el, cdef = self.model.elements[el_id], self.model.cdef_of[el_id]
        pdef = next(pp for pp in cdef.parameters if pp.key == key)
        axes = pdef.axes or []
        policy = [a.outside or "clamp" for a in axes]
        own = (el.tableOutside or {}).get(key)
        if own and len(own) == len(axes):
            policy = list(own)
        raw = self.params(el_id).get(key)
        pts = parse_table2d(raw) if pdef.type == "table2d" else parse_table1d(raw)
        pts = scaled(cdef.id, key, pts, self.params(el_id))  # a resized machine (MOD-47)
        uses = [MapUse(el_id, f"'{pdef.label}' table", a.name, a.unit, 0.0, table=key)
                for a in axes]
        self.map_use += uses
        m = self.maps[(el_id, key)] = Map(pts, f"{cdef.name} '{el.label}' {pdef.label}", policy, uses)
        return m

    def speed_use(self, el_id: str, n_max: float) -> MapUse:
        use = MapUse(el_id, "maximum speed", "Speed", "1/min", n_max)
        self.map_use.append(use)
        return use

    def over_speed(self, m: MotorCache | EngineCache, rpm: float, n_max: float) -> bool:
        """Book a solver step a motor or engine spent above its maximum speed;
        True the first time. Its limiter acts from the step after the one
        that took it past, so a step of its own drive can overshoot the
        limit: while it falls back from there it is held at its limiter, not
        driven above it, and that is not counted. Anything that drives it
        higher is, until it is back below."""
        if rpm <= n_max * (1.0 + 1e-9):  # (float noise at the limit)
            m.overshoot_rpm = 0.0
        elif m.p_mech_w > 0.0:  # the last step's own drive took it here
            m.overshoot_rpm = rpm
        elif rpm > m.overshoot_rpm:
            m.overshoot_rpm = 0.0
            return m.speed_use.count(rpm, n_max, self.t, self.dt)
        return False

    def used(self, m: Map, *point: float) -> None:
        """Book the point this solver step's result read a table at (not the
        trial lookups before it); the first time an axis set to Clamp or
        Linear is left, say so (info: the summary says for how long)."""
        for use in m.count(self.t, self.dt, *point):
            how = ("its edge slope is extended" if m.linear[m.uses.index(use)]
                   else "its edge value is held")
            self.rt.message(
                "info",
                f"{m.name}: {use.axis} "
                f"{past_value(use.value, use.edge, use.unit, use.value > use.edge)} "
                f"is past the edge of its data "
                f"({use.edge:g} {use.unit}) at t = {use.t:.2f} s — {how} there. The run "
                f"summary says for how long and how far.")

    def normalize_wheel_loads(self) -> None:
        """Rest the vehicle's whole weight on its wheels: each connected
        wheel carries its Vehicle Load Share of the sum over all of them.
        Shares that already add up to 100 % are used as they are."""
        wheels = [w for st in self.dls for seg in st.dl.segments for w in seg.wheels]
        raw = [max(0.0, float(self.params(w.el_id).get("vehicle_load_share_pct", 25)) / 100.0)
               for w in wheels]
        total = sum(raw)
        scale = total > 0 and abs(total - 1.0) > 1e-9
        for w, share in zip(wheels, raw):
            w.load_share = share / total if scale else share
            w.fz_static = w.load_share * self.veh_mass * GRAVITY
        self.wheels = wheels
        self.axle_wheels = ([w for w in wheels if w.axle != "Rear"],
                            [w for w in wheels if w.axle == "Rear"])
        self.update_wheel_loads()

    def load_shift(self) -> tuple[float, float]:
        """The Vehicle's Centre of Gravity Height (never below 0) and its
        Downforce Area: with neither, no load moves between its axles and
        no wheel is checked for lifting off the road."""
        vp = self.params(self.veh_id)
        return max(0.0, float(vp.get("cg_height_m", 0))), float(vp.get("downforce_cza_m2", 0))

    def update_wheel_loads(self) -> None:
        """Each wheel's normal load for this solver step: its share of the
        weight normal to the road, plus, with a CG height or a downforce area
        set, its part of its axle's load transfer and downforce, split within
        the axle by the wheels' shares. The transfer follows the vehicle's
        acceleration over the previous step (one step behind: the loads are
        set before the step is solved)."""
        if not self.veh_id:
            return
        for w in self.wheels:
            w.n_load = w.load_share * self.veh_mass * GRAVITY * self.slope_cos
        vp = self.params(self.veh_id)
        h, cza = self.load_shift()
        if not (h or cza):
            return
        front, rear = self.axle_wheels
        if front and rear:
            wheelbase = float(vp.get("wheelbase_m", 2.7))
            if h and wheelbase <= 0:  # a case value or a live edit: Data Checks cannot see it
                self.rt.warn_once(
                    f"wheelbase:{self.veh_id}",
                    f"Vehicle '{self.model.elements[self.veh_id].label}' has a Wheelbase of "
                    f"{wheelbase:g} m, so no load shifts between its axles. Set the Wheelbase "
                    f"to the distance between the axles.")
            d_front, d_rear, lifted = axle_load_shift(
                self.veh_mass, h, wheelbase, self.accel, self.slope_sin,
                cza, min(1.0, max(0.0, float(vp.get("aero_balance_front_pct", 50)) / 100.0)),
                self.rho, self.v, sum(w.n_load for w in front), sum(w.n_load for w in rear))
            groups = ((front, d_front), (rear, d_rear))
        else:  # one axle: nothing to shift the load to, only the downforce
            if h:
                fix = "Rear on the rear" if front else "Front on the front"
                self.rt.warn_once(
                    f"one-axle:{self.veh_id}",
                    f"Vehicle '{self.model.elements[self.veh_id].label}' has a Centre of "
                    f"Gravity Height of {h:g} m, but all its wheels are on one axle, so no load "
                    f"shifts between axles. Set Axle to {fix} wheels.")
            ws, down = front or rear, 0.5 * self.rho * cza * self.v * self.v
            lifted = "Both" if sum(w.n_load for w in ws) + down < 0 else None
            groups = ((ws, down),)
        if lifted:
            self.wheels_lift(lifted, self.t)
        for ws, delta in groups:
            s_axle = sum(w.load_share for w in ws)
            for w in ws:
                part = w.load_share / s_axle if s_axle > 0 else 1.0 / len(ws)
                w.n_load = max(0.0, w.n_load + part * delta)

    def profile_points(self, el_id: str) -> list[tuple[float, float]]:
        """A Driving Task / Road Profile's points — parsed on first use and
        again only after a live edit of its profile, not on every step."""
        pts = self.profile_cache.get(el_id)
        if pts is None:
            pts = parse_profile(str(self.params(el_id).get("profile", "")))
            self.profile_cache[el_id] = pts
        return pts

    def rebuild_plan(self, st: DrivelineState, initial: bool = False) -> None:
        """Work out a driveline's plan again, at the start of the run (its
        speeds then follow the vehicle's) or after a gear shift or a lock
        toggle (closing its books under the old plan first: the caller then
        sets its speeds with carry_over)."""
        if not initial and st.book_key is not None:  # the old plan's books are done
            self.derive_gears(st)
            self.close_rotating(self.dls.index(st))
        st.plan = make_plan(st.dl, self.model.params_of, self.gear_of)
        st.layout = None
        self.layout_version += 1
        if st.plan.over_constrained:
            self.rt.warn_once("overconstrained",
                              "Driveline became kinematically over-constrained — "
                              "its motion is frozen.")
        elif initial:
            self.start_at_vehicle_speed(st)

    def gripping_tyres(self, st: DrivelineState, plan: DrivePlan,
                       omega: list[float]) -> list[tuple[int, object, float]]:
        """A driveline's wheels whose tyres grip at the segment speeds
        ``omega`` (under ``plan``) and the vehicle's speed: (segment, wheel,
        its slip velocity, m/s). A tyre at its grip limit slides instead."""
        if not self.veh_id or plan.over_constrained or not plan.n:
            return []
        v = self.v
        v_den = max(abs(v), V_EPS)
        out = []
        for s_idx, seg in enumerate(st.dl.segments):
            for w in seg.wheels:
                if w.n_load <= 0:
                    continue
                mu = tyre_mu(w, w.n_load) if w.dmu_per_n else w.mu
                slip_v = w.m * omega[s_idx] * w.radius - v
                if not abs(w.c_slip * slip_v / v_den) >= mu:  # (as the solver tells it)
                    out.append((s_idx, w, slip_v))
        return out

    def carry_over(self, changes: list[tuple[DrivelineState, Driveline, DrivePlan,
                                             tuple[str, ...]]], term: str) -> None:
        """Set the speeds of drivelines whose plan just changed (``changes``:
        each one's state with its new plan, the driveline and plan it was
        in, and the parts that changed: the gearboxes that shifted, the
        split that locked or opened) as a rigid, instantaneous engagement
        does. An impulse makes every speed meet the new constraints (gear
        ratios, locks) while the angular and linear momentum of everything
        it reaches is kept: the gears and shafts, and through every tyre
        that grips (its slip velocity is kept) the Vehicle and the other
        drivelines on the road. Each segment's momentum is that of its
        rotating masses (Segment.lumps), each at its own speed before the
        change, reflected through its speed factor after it, so the new
        speeds are those of least kinetic energy lost: like a perfectly
        inelastic collision the engagement can only lose kinetic energy, and
        it is booked as the changed parts' loss under ``term``, while the
        rotating parts and the Vehicle hold what their speeds hold. A clutch
        passes no impulse (its torque is limited): an engine behind one
        keeps its speed and the clutch slips, nor does a tyre at its grip
        limit, which slides. A constraint that is only taken away (a lock
        released) keeps every speed."""
        def speeds(st: DrivelineState, plan: DrivePlan) -> list[float]:
            if plan.over_constrained or not plan.n:
                return [0.0] * len(st.dl.segments)  # (its motion is frozen)
            return [sum(g * x for g, x in zip(plan.gvec[s], plan.x))
                    for s in range(len(st.dl.segments))]

        changed = {id(st): (old_dl, old_plan) for st, old_dl, old_plan, _ in changes}
        # the drivelines the impulse reaches: the changed ones, and, when one
        # of them grips the road, the Vehicle and every driveline that does
        rows = []  # (driveline, its old segment speeds, its old segments, gripping tyres)
        for st in self.dls:
            if id(st) in changed:
                old_dl, old_plan = changed[id(st)]
                old_st = DrivelineState(dl=old_dl, plan=old_plan)
                w_old = speeds(old_st, old_plan)
                rows.append((st, w_old, old_dl.segments,
                             self.gripping_tyres(old_st, old_plan, w_old)))
        on_road = any(grip for *_, grip in rows)
        if on_road:
            for st in self.dls:
                if id(st) not in changed:
                    w_old = speeds(st, st.plan)
                    grip = self.gripping_tyres(st, st.plan, w_old)
                    if grip:
                        rows.append((st, w_old, st.dl.segments, grip))
        v_old = self.v

        # the momentum each coordinate carries into its new plan, and its mass matrix
        ke_old = 0.5 * self.veh_mass * v_old * v_old if on_road else 0.0
        blocks = []  # (row, first unknown, n, mass matrix, momentum)
        size = 0
        for row in rows:
            st, w_old, old_segs, _ = row
            u: dict[str, float] = {}  # each rotating mass's speed before, rad/s
            for s, seg in enumerate(old_segs):
                for key, _, m in seg.lumps:
                    u[key] = m * w_old[s]
                ke_old += 0.5 * max(1e-4, seg.inertia) * w_old[s] * w_old[s]
            plan = st.plan
            n = 0 if plan.over_constrained else plan.n
            m_mat = [[0.0] * n for _ in range(n)]
            p_vec = [0.0] * n
            for s, seg in enumerate(st.dl.segments if n else ()):
                g = plan.gvec[s]
                j_seg = max(1e-4, seg.inertia)
                # its masses' angular momentum, reflected to its reference
                # axis; what of its inertia no mass accounts for (the
                # solver's least inertia, a coupling) turns with that axis
                p_seg = (j_seg - sum(j * m * m for _, j, m in seg.lumps)) * (
                    w_old[s] if s < len(w_old) else 0.0)
                for key, j, m in seg.lumps:
                    p_seg += j * m * u.get(key, 0.0)
                for i in range(n):
                    if g[i]:
                        p_vec[i] += g[i] * p_seg
                        for k in range(n):
                            m_mat[i][k] += j_seg * g[i] * g[k]
            blocks.append((row, size, n, m_mat, p_vec))
            size += n
        # each gripping tyre's wheel as the new plan has it (a shift between
        # a segment's reference axis and a wheel changes its speed factor),
        # its slip velocity and its rim speed before
        grips = []
        for blk in blocks if on_road else ():
            if not blk[2]:
                continue
            new_wheels = {w.el_id: (s_idx, w) for s_idx, seg in enumerate(blk[0][0].dl.segments)
                          for w in seg.wheels}
            for s_idx, w, slip_v in blk[0][3]:
                if w.el_id in new_wheels:
                    grips.append((blk, *new_wheels[w.el_id], slip_v,
                                  w.radius * w.m * blk[0][1][s_idx]))
        i_v = size  # the Vehicle's speed
        n_all = size + (1 + len(grips) if grips else 0)

        # the impulse: M x + Σ a_w λ_w = p, m v − Σ λ_w = m v⁻, a_w·x − v = slip_w
        a_mat = [[0.0] * n_all for _ in range(n_all)]
        rhs = [0.0] * n_all
        for _, first, n, m_mat, p_vec in blocks:
            for i in range(n):
                rhs[first + i] = p_vec[i]
                for k in range(n):
                    a_mat[first + i][first + k] = m_mat[i][k]
        if grips:
            a_mat[i_v][i_v] = self.veh_mass
            rhs[i_v] = self.veh_mass * v_old
            for c, ((row, first, n, _, _), s_idx, w, slip_v, _) in enumerate(grips):
                i_l = i_v + 1 + c
                g = row[0].plan.gvec[s_idx]
                for i in range(n):
                    a_w = w.radius * w.m * g[i]
                    a_mat[first + i][i_l] = a_w
                    a_mat[i_l][first + i] = a_w
                a_mat[i_v][i_l] = a_mat[i_l][i_v] = -1.0
                rhs[i_l] = slip_v
        try:
            sol = solve_linear(a_mat, rhs) if n_all else []
        except SingularMatrixError:  # (positive definite with full-rank grips: not in practice)
            sol = [0.0] * n_all
            for (row, first, n, m_mat, p_vec) in blocks:
                try:
                    sol[first:first + n] = solve_linear(m_mat, p_vec) if n else []
                except SingularMatrixError:
                    pass
            grips = []
        if grips:
            self.v = max(0.0, sol[i_v])  # (it was moving forwards: a tyre's slip is kept)

        # the new speeds, and the books
        ke_new = 0.5 * self.veh_mass * self.v * self.v if on_road else 0.0
        for (st, w_old, _, _), first, n, _, _ in blocks:
            if n:
                st.plan.x[:] = sol[first:first + n]
            w_new = speeds(st, st.plan)
            ke_d = sum(0.5 * max(1e-4, seg.inertia) * w * w
                       for seg, w in zip(st.dl.segments, w_new))
            ke_new += ke_d
            k = self.dls.index(st)
            if id(st) in changed:  # (a driveline that keeps its plan books its speeds itself)
                self.rot_ke_j[k] += ke_d - sum(
                    0.5 * max(1e-4, seg.inertia) * w * w
                    for seg, w in zip(changed[id(st)][0].segments, w_old))
            st.omega_end = w_new
            for s, seg in enumerate(st.dl.segments):
                for src in seg.sources:
                    cache = self.motors.get(src.el_id) or self.engines.get(src.el_id)
                    if cache is not None:
                        cache.rpm = abs(src.m * w_new[s]) * RPM
            for j in st.dl.joints:
                if j.kind == "clutch":
                    st.clutch_slip[j.el_id] = (j.child_a_m * w_new[j.child_a]
                                               - j.child_b_m * w_new[j.child_b])
        lost = ke_old - ke_new
        if grips:
            # each gripping tyre passed its impulse from the axle to the Vehicle
            v_bar = 0.5 * (v_old + self.v)
            e_veh = 0.0
            for c, ((row, _, _, _, _), s_idx, w, _, rim_old) in enumerate(grips):
                lam = sol[i_v + 1 + c]  # N·s, forwards on the Vehicle
                rim_bar = 0.5 * (rim_old + w.radius * w.m * row[0].omega_end[s_idx])
                e_a, e_b = lam * rim_bar, lam * v_bar  # J from the axle, to the Vehicle
                f = self.flow(w.el_id)
                if e_a >= 0.0:
                    f.in_j += e_a
                else:
                    f.out_j -= e_a
                if e_b >= 0.0:
                    f.out_j += e_b
                else:
                    f.in_j -= e_b
                    f.in_rev_j -= e_b
                lost -= e_a - e_b  # (its slip's share: the tyre's own loss)
                e_veh += e_b
            dke = 0.5 * self.veh_mass * (self.v * self.v - v_old * v_old)
            tot = self.veh_j  # (as the mechanical step books the Vehicle)
            if e_veh >= 0.0:
                tot[0] += e_veh
            else:
                tot[1] -= e_veh
                tot[3] -= e_veh
            tot[2] += dke
            tot[5] += e_veh
            self.road_j[3] += dke
            self.rt.publish(self.veh_id, "sig_speed", self.v * 3.6)
        parts = [el_id for *_, loss_to in changes for el_id in loss_to]
        if lost and parts:
            share = lost / len(parts)
            for el_id in parts:
                f = self.flow(el_id)
                f.in_j += share
                if term:
                    f.term(term, share)
        elif lost:  # (no part named: kept as the rotating parts' own loss)
            self.rot_loss_j[self.dls.index(changes[0][0])] += lost

    def clutch_closed_at_start(self, j: Joint) -> bool:
        """A clutch closes at t = 0 when unwired, or when a Constant or
        Driving Task engages it; one a block sets (a Script, a PID …) has
        had no say yet, so it counts as open."""
        if float(self.params(j.el_id).get("max_torque_Nm", 0)) <= 0:
            return False
        route = self.model.signal_route.get((j.el_id, "sig_engage_in"))
        if route is None:
            return True
        engage = self.rt.signal_values.get(route)
        kind = dict(self.sources).get(route[0])
        if engage is None and kind is not None:
            engage = self.source_value(route[0], kind, 0.0)
        return (engage or 0.0) > 0

    def start_at_vehicle_speed(self, st: DrivelineState) -> None:
        """Set a driveline's coordinates so that every wheel rolls at the
        vehicle's speed without slip and every clutch closed at the start
        turns both its sides together (least squares over those conditions,
        which agree for any buildable driveline); what none of them moves,
        such as an engine behind an open clutch, starts at rest."""
        plan, n = st.plan, st.plan.n
        rows: list[tuple[list[float], float]] = []  # (a, b): a · x = b, |a| = 1

        def condition(a: list[float], b: float) -> None:
            norm = math.sqrt(sum(v * v for v in a))
            if norm > 0:
                rows.append(([v / norm for v in a], b / norm))

        for s, seg in enumerate(st.dl.segments):
            for w in seg.wheels:
                condition([w.m * g for g in plan.gvec[s]], self.v / w.radius)
        for j in st.dl.joints:
            if j.kind == "clutch" and self.clutch_closed_at_start(j):
                condition([j.child_a_m * ga - j.child_b_m * gb for ga, gb
                           in zip(plan.gvec[j.child_a], plan.gvec[j.child_b])], 0.0)
        ata = [[sum(a[i] * a[k] for a, _ in rows) for k in range(n)] for i in range(n)]
        atb = [sum(a[i] * b for a, b in rows) for i in range(n)]
        # a small ridge keeps an under-determined driveline solvable; a
        # coordinate no condition touches stays at 0
        for i in range(n):
            ata[i][i] += 1e-9 if ata[i][i] > 0 else 1.0
        plan.x[:] = solve_linear(ata, atb)
        # the rotating parts' speeds are right from point 0 on (recorded
        # speeds, a script's first reading)
        for s, seg in enumerate(st.dl.segments):
            omega = self.seg_speed(st, s)
            for src in seg.sources:
                cache = self.motors.get(src.el_id) or self.engines.get(src.el_id)
                if cache is not None:
                    cache.rpm = abs(src.m * omega) * RPM
        for j in st.dl.joints:  # (an open clutch can start with slip)
            if j.kind == "clutch":
                st.clutch_slip[j.el_id] = (j.child_a_m * self.seg_speed(st, j.child_a)
                                           - j.child_b_m * self.seg_speed(st, j.child_b))

    @staticmethod
    def seg_speed(st: DrivelineState, s: int) -> float:
        plan = st.plan
        g, x, n = plan.gvec[s], plan.x, plan.n
        # the same sums, in the same order, as sum() below
        if n == 1:
            return 0.0 + g[0] * x[0]
        if n == 2:
            return 0.0 + g[0] * x[0] + g[1] * x[1]
        if n == 3:
            return 0.0 + g[0] * x[0] + g[1] * x[1] + g[2] * x[2]
        return sum(g[i] * x[i] for i in range(n))

    def layout(self, st: DrivelineState) -> DrivelineLayout:
        """The driveline's layout for its current plan (plan not
        over-constrained, n > 0)."""
        if st.layout is not None:
            return st.layout
        plan = st.plan
        n, segs = plan.n, st.dl.segments
        inertia, pairs, hold = [], [], []
        for s_idx, seg in enumerate(segs):
            g = plan.gvec[s_idx]
            j_seg = max(1e-4, seg.inertia)
            nz = [(i, k, g[i], g[k]) for i in range(n) if g[i] != 0.0 for k in range(i, n)]
            inertia.append([(i, k, j_seg * gi * gk) for i, k, gi, gk in nz])
            pairs.append(nz)
            hold.append(next((kk for kk in range(n)
                              if plan.coord_root[kk] == plan.root_of_seg[s_idx]), None))
        braked = [any(seg.brakes and plan.root_of_seg[s2] == plan.coord_root[i]
                      for s2, seg in enumerate(segs)) for i in range(n)]
        clutches = []
        clutch_arms: list[list[tuple[int, float, int]]] = [[] for _ in segs]
        for j in st.dl.joints:
            if j.kind != "clutch":
                continue
            ga = [j.child_a_m * x for x in plan.gvec[j.child_a]]
            gb = [j.child_b_m * x for x in plan.gvec[j.child_b]]
            rel = [ga[i] - gb[i] for i in range(n)]
            clutch_arms[j.child_a].append((len(clutches), -j.child_a_m, j.child_a_region))
            clutch_arms[j.child_b].append((len(clutches), j.child_b_m, j.child_b_region))
            clutches.append((j, ga, gb, [(i, k, rel[i], rel[k]) for i in range(n)
                                         if rel[i] != 0.0 for k in range(i, n)]))
        ones = [1.0] * n
        motors = [(s_idx, src, abs(src.m * sum(plan.gvec[s_idx][i] * ones[i] for i in range(n))))
                  for s_idx, seg in enumerate(segs) for src in seg.sources
                  if src.kind == "motor" and src.el_id in self.motors]
        st.layout = DrivelineLayout(
            inertia=inertia, pairs=pairs, hold_coord=hold, braked=braked, clutches=clutches,
            clutch_arms=clutch_arms, has_wheels=any(seg.wheels for seg in segs), motors=motors)
        return st.layout

    def source_value(self, el_id: str, kind: str, t: float) -> float:
        """A signal source's output (Constant, Driving Task) at time ``t`` —
        a pure function of time and, for a Driving Task whose Profile Axis is
        Distance, of the distance the Vehicle has driven so far, so it can be
        evaluated at any instant without side effects."""
        p = self.params(el_id)
        if kind == "signal.constant":
            return float(p.get("value", 0))
        scale = float(p.get("scale_pct", 100)) / 100.0
        x = self.distance if distance_axis(p) else t
        return interp_profile(self.profile_points(el_id), x, bool(p.get("repeat", False))) * scale

    def publish_sources(self, t: float) -> None:
        """Publish every signal source's output at time ``t``."""
        rt = self.rt
        for el_id, kind in self.sources:
            rt.publish(el_id, "sig_out" if kind == "signal.constant" else "sig_demand",
                       self.source_value(el_id, kind, t))

    # ---- live parameter updates ---------------------------------------------------

    def apply_set_param(self, el_id: str, key: str, value) -> ParamResult:
        model, rt = self.model, self.rt
        if el_id not in model.params_of:
            return "invalid"
        label = model.elements[el_id].label
        pdef = next(
            (pp for pp in model.cdef_of[el_id].parameters if pp.key == key), None)
        if model.cdef_of[el_id].id == FMU_COMPONENT and key != "sample_time_s":
            # an FMU's start values are set before it initialises
            rt.warn_once(
                f"live-structural:{el_id}:{key}",
                f"'{label}' changed — FMU start values take effect on the next run.",
                level="info",
            )
            return "deferred"
        if pdef is not None and pdef.variability == "fixed":
            # kept out of the live set, so a later gear shift (which re-walks
            # the driveline from it) cannot apply it early either
            rt.warn_once(
                f"live-structural:{el_id}:{key}",
                f"'{label}.{key}' changed — structural parameters take effect on the next run.",
                level="info",
            )
            return "deferred"
        model.params_of[el_id][key] = value
        if key == "profile":
            self.profile_cache.pop(el_id, None)  # re-parse on next use
        if key == "locked":
            for st in self.dls:
                if any(j.el_id == el_id for j in st.dl.joints):
                    old_plan = st.plan
                    self.rebuild_plan(st)
                    self.carry_over([(st, st.dl, old_plan, (el_id,))], "locking")
            return "applied"
        try:
            if el_id in self.motors:
                mc = self.motors[el_id]
                p = self.params(el_id)
                mc.q4_scale = max(0.0, float(p.get("q4_torque_scale_pct", 100)) / 100.0)
                for m, key, parse in ((mc.full_load, "full_load_torque", parse_table2d),
                                      (mc.loss, "power_loss", parse_table2d),
                                      (mc.drag, "drag_torque", parse_table1d)):
                    m.set(scaled("motor.emotor", key, parse(p.get(key, {})), p))
                mc.max_rpm = motor_max_rpm(mc.full_load.pts, max_speed_rpm(p))
            if el_id in self.engines:
                ec = self.engines[el_id]
                p = self.params(el_id)
                ec.idle_rpm = max(1.0, float(p.get("idle_speed_rpm", ec.idle_rpm)))
                ec.reentry_rpm = float(p.get("fuel_cut_reentry_rpm", ec.reentry_rpm))
                for m, key, parse in ((ec.full_load, "full_load_torque", parse_table1d),
                                      (ec.drag, "drag_torque", parse_table1d),
                                      (ec.fuel_map, "fuel_map", parse_table2d)):
                    m.set(scaled("engine.combustion", key, parse(p.get(key, {})), p))
            if el_id in self.fuelcells:
                fc = self.fuelcells[el_id]
                p = self.params(el_id)
                fc.i_max = max(1.0, float(p.get("max_current_A", fc.i_max)))
                fc.h2_g_per_kwh = max(0.0, float(p.get("h2_per_kwh_g", fc.h2_g_per_kwh)))
                fc.pol.set(parse_table1d(p.get("polarization", {})))
            if el_id in self.batteries:
                b = self.batteries[el_id]
                p = self.params(el_id)
                b.min_soc = float(p.get("min_soc_pct", 10)) / 100.0
                b.max_charge_w = max(0.0, float(p.get("max_charge_power_kW", 120))) * 1000.0
                cp = b.cells
                if cp is not None and cp.cells:  # built from cells (MOD-08)
                    if key in ("ocv_table", "internal_resistance_ohm"):
                        rt.warn_once(
                            f"live-cells:{el_id}:{key}",
                            f"'{label}.{key}' is not used by a battery built from cells — "
                            f"the change has no effect (its cells set the voltage and "
                            f"resistance).", level="info")
                    # its voltage curve: the cell's × the cells in series, as
                    # at the start; its resistance follows the cells each step
                    pts = parse_table1d(p.get("cell_ocv_table", {}))
                    cp.cell_ocv.set(pts)
                    b.ocv_map.set([(x, v * cp.ns) for x, v in pts])
                else:
                    b.r0 = max(1e-6, float(p.get("internal_resistance_ohm", b.r0)))
                    b.ocv_map.set(parse_table1d(p.get("ocv_table", {})))
            if el_id in self.climate:  # its demand table (the rest is read every step)
                self.climate[el_id][0].set(parse_table1d(self.params(el_id).get("demand_table", {})))
        except TableError:
            rt.warn_once(f"live-table:{el_id}", f"Live table edit on '{label}' is invalid — ignored.")
        p = self.params(el_id)
        for st in self.dls:
            for seg in st.dl.segments:
                for w in seg.wheels:
                    if w.el_id == el_id:
                        w.mu = max(0.0, float(p.get("mu", w.mu)))
                        w.c_slip = max(0.1, float(p.get("slip_stiffness", w.c_slip)))
                        w.c_rr = max(0.0, float(p.get("rolling_resistance", w.c_rr)))
                        w.mu_y = max(0.0, float(p.get("mu_lateral", w.mu_y)))
                        w.dmu_per_n = float(p.get("mu_load_sensitivity_per_kN",
                                                  w.dmu_per_n * 1000.0)) / 1000.0
                        w.fz0 = max(0.0, float(p.get("mu_nominal_load_N", w.fz0)))
                        w.n_ell = max(1.0, float(p.get("friction_ellipse_exponent", w.n_ell)))
                for br in seg.brakes:
                    if br.el_id == el_id:
                        br.max_torque = max(0.0, float(p.get("max_torque_Nm", br.max_torque)))
        if key == "vehicle_load_share_pct":
            self.normalize_wheel_loads()
        return "applied"

    # ---- behaviors -------------------------------------------------------------

    def motor_volts(self, mc: MotorCache) -> float:
        bus = self.motor_bus.get(mc.el_id)
        return self.bus_voltage.get(bus.id, 0.0) if bus is not None else 0.0

    def motor_command(self, mc: MotorCache, demand: float, omega_m: float) -> tuple[float, bool]:
        """(torque the traction command asks for, inverter on). The inverter
        is off for a command of exactly 0, without a live supply and above
        the motor's maximum speed (no drive, no regeneration); its drive
        torque falls to zero over the last 2 % below that speed."""
        rt, model = self.rt, self.model
        volts = self.motor_volts(mc)
        if volts <= 1.0:
            self.no_supply(mc.el_id)
            return 0.0, False
        rpm = abs(omega_m) * RPM
        if demand == 0.0 or rpm > mc.max_rpm * (1.0 + 1e-9):  # (float noise at the limit)
            return 0.0, False
        demand = max(-1.0, min(1.0, demand))
        t_full = full_torque(mc, volts, rpm, demand > 0)
        if demand > 0 and rpm > mc.max_rpm * (1.0 - SPEED_LIMIT_BAND):
            if f"maxspeed:{mc.el_id}" not in rt.warned:
                note = (", the last speed point of its full-load curve"
                        if mc.max_rpm == motor_max_rpm(mc.full_load.pts, 0) else "")
                rt.warn_once(
                    f"maxspeed:{mc.el_id}",
                    f"E-Motor '{model.elements[mc.el_id].label}' reached its maximum speed "
                    f"({mc.max_rpm:,.0f} 1/min{note}) at t = {self.t:.2f} s — its drive torque "
                    f"falls to zero over the last 2 % below it.",
                    level="info",
                )
        return demand * t_full * (mc.q4_scale if demand < 0 else 1.0), True

    @staticmethod
    def motor_power(mc: MotorCache, torque: float, omega_m: float) -> float:
        """Electrical power of the powered motor: shaft power + map loss."""
        return torque * omega_m + mc.loss.at(abs(omega_m) * RPM, abs(torque)) * 1000.0

    def motor_torque(self, mc: MotorCache, demand: float, omega_m: float,
                     book_shaft: bool = True) -> float:
        """Shaft torque of an E-Motor for a traction command in [-1, 1].

        The loss map (motor + inverter) holds every loss of the powered
        drive, including the spin losses at zero torque, so electrical power
        = torque · speed + map loss. The drag table applies only while the
        inverter is off (a zero command or no live supply): the motor then
        coasts unpowered, draws nothing and brakes the shaft with its drag
        torque. Losses are always electrical minus shaft power.

        The torque is cut back until the electrical power fits the window the
        source-limit handshake gave this motor for the step; when not even the
        spin losses fit, the inverter shuts off. Regeneration cut this way is
        booked as not recovered (the generator power the command asked for
        minus what the bus took), so none of it disappears unreported.

        Its books take in the electrical power and give out the shaft power;
        ``book_shaft`` False leaves the shaft side to the caller (the
        mechanical step books it at the speed the shaft turned at over the
        step, book_shaft_power)."""
        rpm = abs(omega_m) * RPM
        req, mc.request = mc.request, None
        if req is not None and req[0] == demand and req[1] == omega_m:
            t_net, powered, p_elec = req[2:]
        else:
            t_net, powered = self.motor_command(mc, demand, omega_m)
            p_elec = self.motor_power(mc, t_net, omega_m) if powered else 0.0
        p_asked = None  # the command's electrical power, when the window cut it
        if powered:
            if not mc.p_lo_w <= p_elec <= mc.p_hi_w:
                p_asked = p_elec

                def fits(frac: float) -> bool:
                    return mc.p_lo_w <= self.motor_power(mc, frac * t_net, omega_m) <= mc.p_hi_w

                if fits(0.0):  # largest part of the command that fits
                    lo, hi = 0.0, 1.0
                    for _ in range(30):
                        mid = 0.5 * (lo + hi)
                        lo, hi = (mid, hi) if fits(mid) else (lo, mid)
                    t_net *= lo
                    p_elec = self.motor_power(mc, t_net, omega_m)
                else:
                    powered = False
                mc.limited_s += self.dt
        if not powered:  # inverter off: unpowered, drag only
            t_net = -_sign(omega_m) * mc.drag.at(rpm)
            p_elec = 0.0
        # the maps this result was read from, at the point it was read at;
        # past its maximum speed a motor counts as over speed, not as past a
        # drag table that reaches that speed
        if powered:
            self.used(mc.full_load, self.motor_volts(mc), rpm)
            self.used(mc.loss, rpm, abs(t_net))
        else:
            self.used(mc.drag, rpm if mc.drag.pts[-1][0] < mc.max_rpm else min(rpm, mc.max_rpm))
        if self.over_speed(mc, rpm, mc.max_rpm):
            self.rt.message(
                "info",
                f"E-Motor '{self.model.elements[mc.el_id].label}' was driven above its maximum "
                f"speed ({mc.max_rpm:,.0f} 1/min) at t = {self.t:.2f} s; its inverter is off "
                f"above it, so it gives no drive torque and no regeneration. The run summary "
                f"says for how long and how far.")
        if p_asked is not None and p_asked < 0:
            mc.regen_lost_wh += (p_elec - p_asked) * self.dt / 3600.0
        mc.torque = t_net
        mc.p_mech_w = p_mech = t_net * omega_m
        mc.p_elec_w = p_elec
        mc.p_loss_w = p_elec - p_mech
        # its energy book (MOD-10), inline: every solver step
        f, dt = mc.flow, self.dt
        if p_elec >= 0.0:
            f.in_j += p_elec * dt
        else:
            f.out_j -= p_elec * dt
        if book_shaft:
            self.book_shaft_power(mc, p_mech)
        if p_elec:
            if p_elec > f.peak_w or -p_elec > f.peak_w:
                f.peak_w = abs(p_elec)
            f.p_int += p_elec * dt
            f.p2_int += p_elec * p_elec * dt
        return t_net

    # ---- source-limit handshake --------------------------------------------------

    def dcdc_eta(self, d_id: str) -> float:
        return max(1e-3, float(self.params(d_id).get("efficiency_pct", 97)) / 100.0)

    def battery_currents(self, b: BatteryState) -> tuple[float, float, float, float]:
        """(source voltage behind R0, maximum-power-point current, discharge
        current that reaches the minimum SOC within the step, charge current
        that reaches 100 % within it). With a weak group, the pack stops
        where that group reaches them (MOD-08): the same current flows
        through every group in series."""
        soc_per_amp = self.dt / 3600.0 / b.q_ah  # SOC one ampere moves over the step
        a_volt = b.ocv() - b.v_rc
        i_floor = max(0.0, (b.soc - b.min_soc) / soc_per_amp)
        i_full = max(0.0, (1.0 - b.soc) / (soc_per_amp * b.eta_charge))
        cp = b.cells
        if cp is not None and cp.weak:
            w_floor, w_full = cp.weak_currents(b.min_soc, soc_per_amp, b.eta_charge)
            i_floor, i_full = min(i_floor, w_floor), min(i_full, w_full)
        return a_volt, max(0.0, a_volt) / (2.0 * b.r0), i_floor, i_full

    @staticmethod
    def weak_first(b: BatteryState, empty: bool) -> bool:
        """A battery's weak group reaches its minimum SOC (``empty``) or 100 %
        before the rest of the pack."""
        cp = b.cells
        if cp is None or not cp.weak:
            return False
        if empty:
            return (cp.soc_weak - b.min_soc) * cp.weak_cap < b.soc - b.min_soc
        return (1.0 - cp.soc_weak) * cp.weak_cap < 1.0 - b.soc

    def battery_full(self, b: BatteryState) -> bool:
        """Too full to take its max charge power for a whole solver step."""
        a_volt, _, _, i_full = self.battery_currents(b)
        return i_full * (a_volt + i_full * b.r0) < b.max_charge_w

    def battery_window(self, b: BatteryState) -> tuple[float, float]:
        """(deliver, absorb): the most terminal power the battery can give and
        take over the next solver step — its maximum-power point, held to its
        Output Power Limit, and max charge power, and never past its minimum
        SOC or 100 %. Recuperation is not held to the limit. Sets b.capped for
        the step, so call it once per step (not for trial lookups)."""
        cp = b.cells
        if cp is not None:  # its cells' or pack's limits, as its BMS sets them (MOD-08)
            t_c = self.ambient_c()
            pulse_dis = cp.pulse_s if cp.pulse_sign > 0 else 0.0
            pulse_ch = cp.pulse_s if cp.pulse_sign < 0 else 0.0
            if cp.cells:  # the resistance of the pulse going on (of one starting now at rest)
                pulse = cp.pulse_s if cp.pulse_sign else 0.0
                cp.r_cell_now = cp.r_cell(b.soc_pct(), t_c, pulse)
                if cp.weak:
                    cp.r_weak_now = cp.r_weak(t_c, pulse)
                b.r0 = cp.r_pack(cp.r_cell_now, cp.r_weak_now)
            # the voltage limits hold at the step's end, with the RC pair as
            # the step leaves it; with no current limit the derating band
            # lowers the maximum-power-point current and the current at the
            # Max Charge Power
            v_keep, r_rc = rc_horizon(b.v_rc, b.r1, b.tau,
                                      1.0 / (1.0 + self.dt / b.tau) if b.tau > 0 else 1.0)
            a_volt = b.ocv() - b.v_rc
            root = math.sqrt(max(0.0, a_volt * a_volt + 4.0 * b.r0 * b.max_charge_w))
            i_free = (max(0.0, a_volt) / (2.0 * b.r0),
                      2.0 * b.max_charge_w / (a_volt + root) if a_volt + root > 0 else math.inf)
            b.i_dis_lim, cp.bound_dis, b.i_ch_lim, cp.bound_ch = cp.currents(
                b.soc, b.min_soc, t_c, pulse_dis, pulse_ch, b.ocv(), b.r0, v_keep, r_rc, i_free)
        a_volt, i_mpp, i_floor, i_full = self.battery_currents(b)
        i_dis = min(i_mpp, i_floor)
        if cp is not None:
            if b.i_dis_lim >= i_dis:
                cp.bound_dis = None  # (another limit is tighter)
            i_dis = min(i_dis, b.i_dis_lim)
            if b.i_ch_lim >= i_full:
                cp.bound_ch = None
            i_full = min(i_full, b.i_ch_lim)
        deliver = i_dis * (a_volt - i_dis * b.r0)
        b.capped = deliver > b.p_cap_w
        absorb = min(b.max_charge_w, i_full * (a_volt + i_full * b.r0))
        if cp is not None:
            if b.max_charge_w < i_full * (a_volt + i_full * b.r0):
                cp.bound_ch = None
            if b.capped:
                cp.bound_dis = None
            b.deliver_w, b.absorb_w = min(deliver, b.p_cap_w), absorb
        return min(deliver, b.p_cap_w), absorb

    def root_window(self, root) -> tuple[float, float]:
        """(deliver, absorb) of a source tree's own source over the step."""
        model, rt = self.model, self.rt
        if root.battery:
            return self.battery_window(self.batteries[root.battery])
        if root.vsource:
            return math.inf, math.inf
        if root.fuelcell:
            fc = self.fuelcells[root.fuelcell]
            tank = self.tanks.get(model.h2_tank) if model.h2_tank else None
            p_max = fc.pol.at(fc.i_max) * fc.i_max
            if tank is not None:
                if tank.mass_kg <= 0:
                    if not tank.empty_flagged:
                        tank.empty_flagged = True
                        rt.message("warning", "Hydrogen tank empty — fuel cell shut down.")
                    return 0.0, 0.0
                if fc.h2_g_per_kwh > 0:  # no more than the hydrogen left
                    p_max = min(p_max, tank.mass_kg * 3.6e9 / fc.h2_g_per_kwh / self.dt)
            return max(0.0, p_max), 0.0
        return 0.0, 0.0  # no source, or a DC-DC with nothing on its input

    def update_source_limits(self, t: float) -> None:
        """Source-limit handshake, first half — run every solver step before
        the driver and the mechanics. Each source tree (a bus with its
        battery, fuel cell or voltage source, plus the buses DC-DC converters
        feed from it) states what its source can deliver and absorb over the
        step. Consumers and DC-DC setpoints are served first and cut back
        when the source cannot carry them; the motors share what is left
        (allocate_motor_power)."""
        model, rt = self.model, self.rt
        for root in reversed(model.buses):  # suppliers before the buses they feed
            nodes = self.bus_tree.get(root.id)
            if nodes is None:
                continue  # fed by a DC-DC: part of its supplier's tree
            factor: dict[int, float] = {}  # W drawn at the root per W used on a bus
            own: dict[int, float] = {}  # fixed loads on each bus, W at the bus
            demand: dict[str, float] = {}
            setpoint: dict[str, float] = {}
            fixed = 0.0
            for bus, d_id, parent in nodes:
                f = 1.0 if parent is None else factor[parent.id] / self.dcdc_eta(d_id)
                factor[bus.id] = f
                load = 0.0
                for c_id in bus.consumers:
                    if c_id in self.climate:
                        demand[c_id] = self.consumer_demand_w(c_id)
                    else:  # (consumer_demand_w, inline: every solver step)
                        p_kw = rt.read_signal(c_id, "sig_demand_in")
                        if p_kw is None:
                            p_kw = float(self.params(c_id).get("power_kW", 0))
                        demand[c_id] = max(0.0, p_kw) * 1000.0
                    load += demand[c_id]
                for d in bus.dcdc_in:
                    if d in self.setpoint_dcdcs:
                        sp_kw = rt.read_signal(d, "sig_setpoint_in")
                        if sp_kw is None:
                            sp_kw = float(self.params(d).get("power_setpoint_kW", 0))
                        setpoint[d] = max(0.0, sp_kw) * 1000.0
                        load += setpoint[d] / self.dcdc_eta(d)
                own[bus.id] = load
                fixed += f * load
            deliver, absorb = self.root_window(root)
            inflow = 0.0  # setpoint converters feeding this battery (capped upstream)
            if root.battery:
                for d in root.dcdc_out:
                    if d not in self.dcdc_in_bus:
                        rt.warn_once(f"dcdc-noinput:{d}",
                                     f"DC-DC '{model.elements[d].label}' has nothing connected "
                                     f"to its input — it supplies nothing.")
                    inflow += self.dcdc_setpoint_w.get(d, 0.0)
            k = 1.0
            if fixed > 0.0 and fixed > deliver + inflow:  # (no fixed load: nothing to cut)
                k = max(0.0, deliver + inflow) / fixed
                if not (root.battery or root.vsource or root.fuelcell):
                    rt.warn_once(f"nosrc:{root.id}",
                                 "An electrical bus has load but no source — demand is unmet.")
                else:
                    for c_id, p_w in demand.items():
                        if p_w > 0:
                            rt.warn_once(f"shed:{c_id}",
                                         f"Power consumer '{model.elements[c_id].label}' cut back "
                                         f"at t = {t:.0f} s — its source cannot supply it.")
                    if root.battery:
                        self.limit_message(root, True, t)  # say which battery limit
            for c_id, p_w in demand.items():
                self.consumer_w[c_id] = p_w * k
            for d, sp in setpoint.items():
                self.dcdc_setpoint_w[d] = sp * k
            served = fixed * k
            self.source_window[root.id] = (deliver, absorb)
            self.motor_room[root.id] = (-(absorb + served), deliver + inflow - served)
            for bus, _, parent in nodes:
                self.fixed_served_w[bus.id] = own[bus.id] * k
                # what motors here may feed back; a one-way DC-DC passes none up
                self.regen_room_w[bus.id] = absorb + served if parent is None else own[bus.id] * k

    def allocate_motor_power(self, requests: dict[str, tuple[float, float]], t: float) -> None:
        """Source-limit handshake, second half — run by the mechanics before
        any torque is applied. ``requests`` maps each motor in a driveline to
        (traction command, shaft speed). Motors that draw share their tree's
        room left after the fixed loads, in proportion to what they ask for;
        motors that recuperate feed back at most what the source absorbs plus
        the fixed loads, and behind a (one-way) DC-DC only what that bus's
        own loads use. The result is each motor's power window."""
        need: dict[str, float] = {}  # requested electrical power, W
        for m_id, mc in self.motors.items():
            mc.p_lo_w, mc.p_hi_w = -math.inf, math.inf
            req = requests.get(m_id)
            if req is None:  # not in a driveline: never stepped
                mc.request = None
                mc.torque = mc.p_mech_w = mc.p_elec_w = mc.p_loss_w = 0.0
                need[m_id] = 0.0
                continue
            t_cmd, powered = self.motor_command(mc, req[0], req[1])
            need[m_id] = self.motor_power(mc, t_cmd, req[1]) if powered else 0.0
            mc.request = (req[0], req[1], t_cmd, powered, need[m_id])
        for root_id, nodes in self.bus_tree.items():
            lo, hi = self.motor_room.get(root_id, (0.0, 0.0))
            factor: dict[int, float] = {}
            pos = neg_root = neg_fed = 0.0
            for bus, d_id, parent in nodes:
                ms = self.bus_motors[bus.id]
                if parent is None:
                    factor[bus.id] = 1.0
                    for mc in ms:
                        if need[mc.el_id] > 0:
                            pos += need[mc.el_id]
                        else:
                            neg_root += need[mc.el_id]
                    continue
                f = factor[bus.id] = factor[parent.id] / self.dcdc_eta(d_id)
                pos += f * sum(max(0.0, need[mc.el_id]) for mc in ms)
                neg = sum(min(0.0, need[mc.el_id]) for mc in ms)
                room = self.fixed_served_w.get(bus.id, 0.0)
                if neg < -room:  # behind a one-way DC-DC: feed only this bus's loads
                    for mc in ms:
                        if need[mc.el_id] < 0:
                            mc.p_lo_w = need[mc.el_id] * room / -neg
                    self.rt.warn_once(
                        f"dcdc-oneway:{d_id}",
                        f"DC-DC '{self.model.elements[d_id].label}' passes power one way only "
                        f"— regenerative torque on its output bus limited.")
                    neg = -room
                neg_fed += f * neg
            total = pos + neg_root + neg_fed
            if total > hi + 1e-9 * max(1.0, abs(hi)):
                k = max(0.0, (hi - neg_root - neg_fed) / pos)
                for bus, _, _ in nodes:
                    for mc in self.bus_motors[bus.id]:
                        if need[mc.el_id] > 0:
                            mc.p_hi_w = k * need[mc.el_id]
                self.limit_message(nodes[0][0], True, t)
            elif total < lo - 1e-9 * max(1.0, abs(lo)) and neg_root < 0:
                k = min(1.0, max(0.0, (lo - pos - neg_fed) / neg_root))
                for mc in self.bus_motors[root_id]:
                    if need[mc.el_id] < 0:
                        mc.p_lo_w = k * need[mc.el_id]
                self.limit_message(nodes[0][0], False, t)

    def limit_message(self, root, discharge: bool, t: float) -> None:
        """Say once which source limit held the motors back."""
        model, rt = self.model, self.rt
        if root.battery:
            b = self.batteries[root.battery]
            label = model.elements[b.el_id].label
            _, i_mpp, i_floor, _ = self.battery_currents(b)
            cp = b.cells
            bound = (cp.bound_dis if discharge else cp.bound_ch) if cp is not None else None
            if bound is not None:  # its battery management system's limit: info
                which = "discharge" if discharge else "charge"
                amps = b.i_dis_lim if discharge else b.i_ch_lim
                rt.warn_once(f"bms:{which}:{bound}:{b.el_id}",
                             f"Battery '{label}' held at its {which} limit from t = {t:.2f} s "
                             f"({amps:,.0f} A, set by its {bound} limit) — the motors "
                             f"{'get less torque' if discharge else 'regenerate less'}, as a "
                             f"battery management system would. The run summary says for how "
                             f"long.", level="info")
            elif discharge and b.capped:  # a limit the user set: info, not a warning
                margin = b.check.margin_pct if b.check is not None else 0.0
                held = (f"its Output Power Limit less its {margin:g} % margin "
                        f"({b.p_cap_w / 1000.0:g} of {b.check.limit_w / 1000.0:g} kW at the "
                        f"terminals)" if margin > 0 else
                        f"its Output Power Limit ({b.p_cap_w / 1000.0:g} kW at the terminals)")
                rt.warn_once(f"cap:{b.el_id}",
                             f"Battery '{label}' held at {held} from t = {t:.2f} s — the motors "
                             f"get what is left after the other loads. The run summary says for "
                             f"how long.", level="info")
            elif discharge and i_floor < i_mpp:
                if not b.depleted_flagged:
                    b.depleted_flagged = True
                    if self.weak_first(b, empty=True):
                        rt.message("warning",
                                   f"Battery '{label}': its weakest group reached minimum SOC "
                                   f"({b.min_soc * 100:.0f} %) at t = {t:.0f} s, with the pack at "
                                   f"{b.soc * 100:.0f} % — no further discharge, as the same "
                                   f"current flows through every group; the motors get only "
                                   f"what is left.")
                    else:
                        rt.message("warning",
                                   f"Battery '{label}' reached minimum SOC ({b.min_soc * 100:.0f} %) "
                                   f"at t = {t:.0f} s — no further discharge; the motors get only "
                                   f"what is left.")
            elif discharge:
                rt.warn_once(f"maxp:{b.el_id}",
                             f"Battery '{label}' demand exceeds its deliverable power — motor "
                             f"torque limited at the maximum power point.")
            elif self.battery_full(b):
                which = ": its weakest group is" if self.weak_first(b, empty=False) else " is"
                rt.warn_once(f"full:{b.el_id}",
                             f"Battery '{label}'{which} full — regenerative torque limited.")
            else:
                rt.warn_once(f"chg:{b.el_id}",
                             f"Charging exceeds max charge power of '{label}' — regenerative "
                             f"torque limited.")
        elif root.fuelcell:
            label = model.elements[root.fuelcell].label
            tank = self.tanks.get(model.h2_tank) if model.h2_tank else None
            if not discharge:
                rt.warn_once(f"fcback:{root.fuelcell}",
                             f"Fuel cell '{label}' cannot take power back — regenerative "
                             f"torque limited.")
            elif tank is None or tank.mass_kg > 0:
                rt.warn_once(f"fcmax:{root.fuelcell}",
                             f"Fuel cell '{label}' demand exceeds its maximum power — motor "
                             f"torque limited.")
        elif not root.vsource:
            rt.warn_once(f"nosrc:{root.id}",
                         "An electrical bus has load but no source — demand is unmet.")

    def engine_torque(self, ec: EngineCache, omega_e: float, book_shaft: bool = True) -> float:
        """Shaft torque of the combustion engine.

        The full-load curve and fuel map are brake (net, flywheel) maps, as on
        a datasheet: fired, the engine delivers throttle × full-load torque
        and burns map(speed, torque). The drag table applies only while it is
        not fired — switched off, out of fuel, in overrun fuel cut-off (zero
        throttle above the re-entry speed) or above the full-load curve's
        last speed (rev limiter) — and then it burns nothing. At zero
        throttle below the re-entry speed the idle governor holds idle: below
        idle it adds torque, above it trims the fuel down to the drag torque,
        with fuel falling linearly from map(speed, 0) to 0 (a Willans line).
        Below the full-load curve's first speed (starting, stalling) a fired
        engine gives that point's torque and burns that point's fuel: the
        start-up rule, so the curve and the fuel map are read only between
        its first and last speed. Its books give out the shaft power (the
        fuel's energy is added by close_book); ``book_shaft`` False leaves
        that to the caller, as for motor_torque."""
        rt, model = self.rt, self.model
        rpm = abs(omega_e) * RPM
        throttle = rt.read_signal(ec.el_id, "sig_throttle_in")
        throttle = max(0.0, min(1.0, throttle if throttle is not None else 0.0))
        on_sig = rt.read_signal(ec.el_id, "sig_on_in")
        on = (on_sig is None) or (on_sig >= 0.5)  # unwired → always on
        tank = self.tanks.get(model.fuel_tank) if model.fuel_tank else None
        if on and tank is not None and tank.mass_kg <= 0:
            on = False
            if not ec.stalled_flagged:
                ec.stalled_flagged = True
                rt.message("warning",
                           f"Fuel tank empty — engine '{model.elements[ec.el_id].label}' shut off.")
        n_top = ec.full_load.pts[-1][0]
        # the start-up rule, and the rev limiter's 1e-9 1/min allowance
        n_map = min(max(rpm, ec.full_load.pts[0][0]), n_top)
        t_drag = 0.0  # read only where it is used
        t_brake = None  # stays None while the engine is not fired
        if on:
            governor = (ec.idle_rpm - rpm) / (0.25 * ec.idle_rpm)
            if rpm > n_top + 1e-9:
                rt.warn_once(
                    f"revlimit:{ec.el_id}",
                    f"Engine '{model.elements[ec.el_id].label}' reached its maximum speed "
                    f"({n_top:,.0f} 1/min, the full-load curve's last point) — "
                    f"the rev limiter cuts fuel and torque above it.",
                    level="info",
                )
            elif throttle > 0:
                t_brake = max(throttle, min(1.0, governor)) * ec.full_load.at(n_map)
            elif rpm <= ec.reentry_rpm:
                t_full = ec.full_load.at(n_map)
                t_drag = ec.drag.at(rpm)
                t_brake = max(-t_drag, min(t_full, governor * t_full))
        if t_brake is None:
            t_drag = ec.drag.at(rpm)
            t_net = -_sign(omega_e) * t_drag
            fuel = 0.0
        elif t_brake >= 0:
            t_net = t_brake
            fuel = ec.fuel_map.at(n_map, t_brake)
            self.used(ec.fuel_map, n_map, t_brake)
        else:
            t_net = t_brake  # (the idle governor read the drag: t_drag > 0)
            fuel = ec.fuel_map.at(n_map, 0.0) * (1.0 + t_brake / t_drag)
            self.used(ec.fuel_map, n_map, 0.0)
        # the drag table where it set the result (past the rev limit that
        # counts as over speed, when the table reaches it); the full-load
        # curve is read only between its first and last speed, so it is
        # never left
        if t_brake is None or t_brake < 0:
            self.used(ec.drag, rpm if ec.drag.pts[-1][0] < n_top else min(rpm, n_top))
        if self.over_speed(ec, rpm, n_top):
            rt.message(
                "info",
                f"Engine '{model.elements[ec.el_id].label}' was driven above its "
                f"maximum speed ({n_top:,.0f} 1/min, the full-load curve's last point) at "
                f"t = {self.t:.2f} s; it is not fired above it. The run summary says for how "
                f"long and how far.")
        if tank is not None and fuel > 0:
            burn = fuel / 3600.0 * self.dt
            tank.mass_kg = max(0.0, tank.mass_kg - burn)
            ec.fuel_used_kg += burn
        elif tank is None and fuel > 0:
            ec.fuel_used_kg += fuel / 3600.0 * self.dt
        ec.torque = t_net
        ec.fuel_kgh = fuel
        ec.p_mech_w = p_mech = t_net * omega_e
        if book_shaft:
            self.book_shaft_power(ec, p_mech)
        return t_net

    def book_shaft_power(self, cache: MotorCache | EngineCache, p_mech: float) -> None:
        """Book an E-Motor's or Engine's shaft power ``p_mech`` (W, + driving)
        over this solver step (MOD-10): out of its books (into them when the
        shaft drives it), into the running totals its gears are booked from
        (LINEAR_KEYS), and for an engine its duty and, while it burns fuel,
        the work the fuel gave (for a charge-corrected fuel figure, CON-05).
        The mechanical step books it at the step's mean shaft speed: the
        torque acted over the whole step while the speed moved from its
        start to its end value, so that is the work the solver's step did
        on the driveline (½ J (ω₁² − ω₀²) = T (ω₀ + ω₁)/2 · dt)."""
        f, dt = cache.flow, self.dt
        acc = cache.mech  # (LINEAR_KEYS)
        if p_mech >= 0.0:
            f.out_j += p_mech * dt
            acc[0] += p_mech * dt
            acc[2] += p_mech * p_mech * dt
            if p_mech > acc[4]:
                acc[4] = p_mech
        else:
            f.in_j -= p_mech * dt
            f.in_rev_j -= p_mech * dt
            acc[1] -= p_mech * dt
            acc[3] += p_mech * p_mech * dt
            if -p_mech > acc[5]:
                acc[5] = -p_mech
        if isinstance(cache, EngineCache):
            if cache.fuel_kgh > 0:
                cache.work_wh += max(0.0, p_mech) * dt / 3600.0
            if p_mech:
                if p_mech > f.peak_w or -p_mech > f.peak_w:
                    f.peak_w = abs(p_mech)
                f.p_int += p_mech * dt
                f.p2_int += p_mech * p_mech * dt

    def wheel_force(self, w, omega_ref: float,
                    damping: bool = True) -> tuple[float, float, float]:
        """(tire force, its torque at the reference axis, slip damping for
        the implicit solve — 0 when not asked for)."""
        n_load = w.n_load
        if n_load <= 0:
            return 0.0, 0.0, 0.0
        v = self.v
        v_den = max(abs(v), V_EPS)
        slip = (w.m * omega_ref * w.radius - v) / v_den
        mu = tyre_mu(w, n_load) if w.dmu_per_n else w.mu  # (the same without load sensitivity)
        k_slip = w.c_slip * slip
        force = n_load * max(-mu, min(mu, k_slip))
        if not damping or abs(k_slip) >= mu:  # saturated: no damping
            return force, -force * w.radius * w.m, 0.0
        return (force, -force * w.radius * w.m,
                n_load * w.c_slip * w.radius ** 2 * w.m ** 2 / v_den)

    def road_load(self, v: float, f_roll: float, cos_t: float) -> tuple[float, float]:
        """(air drag, rolling resistance) at speed v, N, on a slope whose
        angle has the cosine ``cos_t``: the drag from the drag coefficient
        and frontal area with the wheels' rolling resistance ``f_roll``
        (Σ c_rr·normal load), or the Vehicle's coefficients A/B/C."""
        vp = self.params(self.veh_id)
        if vp.get("road_load_mode") == ROAD_LOAD_ABC:
            # a coast-down's A + B·v + C·v² in km/h, as test labs publish
            # them; A and B stand in for the wheels' rolling resistance, and
            # C, measured in air of AIR_DENSITY, follows the air density
            v_kmh = v * 3.6
            f_roll = (float(vp.get("road_load_a_N", 0))
                      + float(vp.get("road_load_b_N_per_kmh", 0)) * v_kmh) * cos_t
            f_aero = float(vp.get("road_load_c_N_per_kmh2", 0)) * v_kmh * v_kmh * self.rho / AIR_DENSITY
        else:
            cda = max(0.0, float(vp.get("cd", 0.28))) * max(0.0, float(vp.get("frontal_area_m2", 2.2)))
            f_aero = 0.5 * self.rho * cda * v * v
        return f_aero, f_roll

    def brake_capacity(self, seg: Segment) -> float:
        cap = 0.0
        for br in seg.brakes:
            cmd = self.rt.read_signal(br.el_id, "sig_demand_in") or 0.0
            cmd = max(0.0, min(1.0, cmd))
            self.rt.publish(br.el_id, "sig_torque", cmd * br.max_torque)
            cap += cmd * br.max_torque * br.m
        return cap

    def prop_torque(self, seg: Segment, omega_ref: float) -> float:
        total = 0.0
        for pr in seg.props:
            omega_p = pr.m * omega_ref
            rpm_p = abs(omega_p) * RPM
            total += -_sign(omega_p) * pr.t_ref * (rpm_p / pr.n_ref) ** 2 * pr.m
        return total

    @staticmethod
    def apply_brake(tau_other: float, omega: float, cap: float, j_over_dt: float) -> float:
        if cap <= 0:
            return 0.0
        if abs(omega) > W_EPS:
            return -_sign(omega) * cap
        return -max(-cap, min(cap, tau_other + j_over_dt * omega))

    # ---- energy book (MOD-10) -----------------------------------------------------

    def flow(self, el_id: str, key: str | None = None):
        cdef = self.model.cdef_of[el_id]
        return self.book.flow(key or el_id, el_id, self.model.elements[el_id].label, cdef.id)

    def book_electrical(self, dt: float) -> None:
        """Book this solver step's fuel cells, voltage sources and DC-DC
        converters (run after the electrical buses, only when the model has
        any: batteries, motors, engines and consumers book themselves)."""
        n = self.book.n
        flows = self.book.flows
        for fc in self.fuelcells.values():
            p_h2 = fc.h2_kgh * H2_LHV_J_PER_KG / 3600.0
            fc.h2_j += p_h2 * dt
            if p_h2 or fc.power_w:
                (flows.get(fc.el_id) or self.flow(fc.el_id)).step(
                    n, dt, p_h2, fc.power_w, 0.0, 0.0, fc.power_w)
        for vs_id, p in self.vsource_w.items():
            (flows.get(vs_id) or self.flow(vs_id)).step(
                n, dt, -p if p < 0 else 0.0, p if p > 0 else 0.0, -p, 0.0, p)
        for d_id, (p_in, p_out) in self.dcdc_flows.items():
            if p_in or p_out:
                (flows.get(d_id) or self.flow(d_id)).step(n, dt, p_in, p_out)

    def driveline_book(self, st: DrivelineState) -> tuple:
        """What book_driveline needs of a driveline that changes only with its
        plan: per segment its sources' (cache, region) and its stages'
        (region, parent, efficiency, flow) from the outermost in; the segment
        order, parents before children, with each segment's split below it;
        the clutches' flows; the brakes' and wheels' flows. Built on first
        use and again after a gear shift or lock toggle."""
        key = self.layout_version
        if st.book_key == key:
            return st.book_cache
        dl = st.dl
        segs = dl.segments
        sources = [[(self.motors.get(src.el_id) or self.engines.get(src.el_id), src.region)
                    for src in seg.sources
                    if src.el_id in self.motors or src.el_id in self.engines] for seg in segs]
        stages = [[(r, seg.stages[r].parent, seg.stages[r].eff, self.flow(seg.stages[r].el_id))
                   for r in reversed(seg.stage_order)] for seg in segs]
        splits = {j.parent_seg: (j, self.flow(j.el_id))
                  for j in dl.joints if j.kind == "split" and j.parent_seg >= 0}
        children = {c for j, _ in splits.values() for c in (j.child_a, j.child_b)}
        order = [s for s in range(len(segs)) if s not in children]
        for s_idx in order:  # grows while iterating: parents before their children
            if s_idx in splits:
                order += [splits[s_idx][0].child_a, splits[s_idx][0].child_b]
        # only the segments with something to pass on: sources, clutches, splits
        fed = {s for s in range(len(segs)) if sources[s]} | set(splits) | {
            c for j in dl.joints if j.kind == "clutch" for c in (j.child_a, j.child_b)}
        changed = True
        while changed:  # and everything below them
            changed = False
            for s_idx, (j, _) in splits.items():
                if s_idx in fed and not {j.child_a, j.child_b} <= fed:
                    fed |= {j.child_a, j.child_b}
                    changed = True
        order = [s for s in order if s in fed]
        clutches = [self.flow(j.el_id) for j in dl.joints if j.kind == "clutch"]
        brakes = [[(br, self.flow(br.el_id)) for br in seg.brakes] for seg in segs]
        props = [(s_idx, pr, self.flow(pr.el_id)) for s_idx, seg in enumerate(segs)
                 for pr in seg.props]
        wheels = [(w.el_id, w.radius * w.m, s_idx, self.flow(w.el_id))
                  for s_idx, seg in enumerate(segs) for w in seg.wheels]
        braked = [s_idx for s_idx, seg in enumerate(segs) if seg.brakes]
        # How its gears are booked. Each region a gear or split takes its
        # power from is fed by sources, clutches, a gear's output or a
        # split's share. Fed by one of them alone, its power is a fixed
        # multiple of that input's in each direction, so its books follow
        # from running totals (LINEAR_KEYS) kept upstream; fed by sources
        # and clutches together, the solver step keeps a running total of
        # their sum (mixed). derive_gears then books everything at the end.
        # Anything else (a gear's output joined by another input, a locked
        # split, whose share changes every step) is walked every step.
        feeds: dict[tuple[int, int], list] = defaultdict(list)
        for s_idx in order:
            for src_cache, region in sources[s_idx]:
                feeds[(s_idx, region)].append(("src", src_cache))
            for r, parent, _, _ in stages[s_idx]:
                feeds[(s_idx, parent)].append(("stage", r))
            if s_idx in splits:
                j = splits[s_idx][0]
                feeds[(j.child_a, j.child_a_region)].append(("split", None))
                feeds[(j.child_b, j.child_b_region)].append(("split", None))
        for j in dl.joints:
            if j.kind == "clutch":
                feeds[(j.child_a, j.child_a_region)].append(("clutch", (j, -1)))
                feeds[(j.child_b, j.child_b_region)].append(("clutch", (j, 1)))
        taken = {(s_idx, r) for s_idx in order for r, _, _, _ in stages[s_idx]}
        taken |= {(s_idx, segs[s_idx].out_region) for s_idx in splits}
        mixed = []  # (region, its sources, its clutches (joint, side)), summed every step
        walk = any(bool(self.params(j.el_id).get("locked", j.locked)) for j, _ in splits.values())
        for key2 in taken:
            kinds = [kind for kind, _ in feeds[key2]]
            if len(kinds) > 1 and any(kind in ("stage", "split") for kind in kinds):
                walk = True
            elif len(kinds) > 1 or kinds == ["clutch"]:
                mixed.append((key2, [c for kind, c in feeds[key2] if kind == "src"],
                              [c for kind, c in feeds[key2] if kind == "clutch"], [0.0] * 6))
        linear = not walk
        k = self.dls.index(st)
        self.rot_inertia[k] = [max(1e-4, seg.inertia) for seg in segs]
        st.book_key = key
        st.book_cache = (sources, stages, splits, order, clutches, brakes, wheels, braked, k,
                         linear, [] if walk else mixed, props)
        return st.book_cache

    def close_rotating(self, k: int) -> None:
        """Add a driveline's rotating parts' kinetic energy gained under its
        current plan (from the speeds it opened with to the last step's)."""
        first, last = self.rot_first[k], self.dls[k].omega_end
        if first is not None:
            self.rot_ke_j[k] += sum(0.5 * j * (w1 * w1 - w0 * w0) for j, w0, w1
                                    in zip(self.rot_inertia[k], first, last))
        self.rot_first[k] = None

    def mech_book(self) -> tuple:
        """What the mechanics book every solver step, for the current plans:
        every wheel's (id, radius × speed factor, driveline, segment, flow),
        and per driveline that has gears to book (by id) its driveline_book.
        Built again after a gear shift or lock toggle."""
        if self.mech_key == self.layout_version:
            return self.mech_cache
        wheels, gears = [], {}
        for st in self.dls:
            if st.plan.over_constrained or not st.plan.n:
                continue
            cache = self.driveline_book(st)
            wheels += [(el_id, rm, st, s_idx, f) for el_id, rm, s_idx, f in cache[6]]
            gears[id(st)] = cache
        self.mech_key, self.mech_cache = self.layout_version, (wheels, gears)
        return self.mech_cache

    def derive_gears(self, st: DrivelineState) -> None:
        """Book a linear driveline's gears and splits (driveline_book) from
        its sources' running totals since its plan was last booked, then
        start those totals again: run when its plan changes and when the
        run ends."""
        cache = st.book_cache
        if cache is None or not cache[9]:
            return
        sources, stages, splits, order = cache[:4]
        acc_at: dict[tuple[int, int], list] = {}
        for key, _, _, acc in cache[10]:  # the regions summed every step
            acc_at[key] = list(acc)
            acc[:] = [0.0] * 6
        for s_idx in order:
            for src_cache, region in sources[s_idx]:
                acc_at.setdefault((s_idx, region), list(src_cache.mech))
                src_cache.mech[:] = [0.0] * 6
            for r, parent, eff, f in stages[s_idx]:
                acc = acc_at.get((s_idx, r))
                if acc is not None:
                    acc_at[(s_idx, parent)] = book_linear(f, acc, eff)
            sp = splits.get(s_idx)
            acc = acc_at.get((s_idx, st.dl.segments[s_idx].out_region)) if sp else None
            if acc is None:
                continue
            j, f = sp
            out = book_linear(f, acc, j.eff)
            for child, region, share in ((j.child_a, j.child_a_region, 1.0 - j.f_b),
                                         (j.child_b, j.child_b_region, j.f_b)):
                acc_at[(child, region)] = [out[0] * share, out[1] * share,
                                           out[2] * share * share, out[3] * share * share,
                                           out[4] * share, out[5] * share]

    def book_mixed(self, st: DrivelineState, omega: list[float], dt: float, cache: tuple) -> None:
        """A derived driveline's solver step: its clutches, and the running
        totals of the regions where sources and clutches meet."""
        n = self.book.n
        torque = st.clutch_torque
        # a clutch's power at the step's mean speeds: the torque it carried
        # acted over the whole step, while its slip closed (or opened)
        end = st.omega_end
        omega = [0.5 * (w0 + w1) for w0, w1 in zip(omega, end)]
        for f, (j, _, _, _) in zip(cache[4], st.layout.clutches):
            t_c = torque.get(j.el_id, 0.0)
            p_a = t_c * j.child_a_m * omega[j.child_a]
            p_b = t_c * j.child_b_m * omega[j.child_b]
            if p_a or p_b:
                f.port2(n, dt, p_a, p_b)
        raw = st.clutch_raw  # (what the solve passed through the gears: see book_gears)
        for _, srcs, clutches, acc in cache[10]:
            p = 0.0
            for src_cache in srcs:
                p += src_cache.p_mech_w
            for j, side in clutches:
                t_c = raw.get(j.el_id, 0.0)
                p += (t_c * j.child_b_m * omega[j.child_b] if side > 0
                      else -t_c * j.child_a_m * omega[j.child_a])
            if p >= 0.0:
                acc[0] += p * dt
                acc[2] += p * p * dt
                if p > acc[4]:
                    acc[4] = p
            else:
                acc[1] -= p * dt
                acc[3] += p * p * dt
                if -p > acc[5]:
                    acc[5] = -p

    def gear_powers(self) -> None:
        """Set the last solver step's powers of the linear drivelines' gears
        (their channels: derive_gears books their energy), once per point
        recorded."""
        if self.gear_powers_n == self.book.n:
            return
        self.gear_powers_n = self.book.n
        for st in self.dls:
            cache = st.book_cache
            if cache is not None and cache[9] and st.book_key == self.layout_version:
                self.book_gears(st, self.layout(st), st.omega_start, 0.0, cache,
                                self.book.n - 1)

    def book_wheels(self, wheels: list, dt: float) -> None:
        """Book every wheel for this solver step: it takes in the tyre force
        its axle felt × the axle's mean speed and gives the vehicle the force
        the vehicle felt × the vehicle's mean speed, each as the step
        integrated it; the difference is its slip loss. (Its channel is
        worked out when a point is recorded: no powers kept here.)"""
        v_mid, end_force, axle_force = self.v_mid, self.wheel_end_force, self.wheel_axle_force
        for el_id, rm, st, s_idx, f in wheels:
            force = end_force[el_id]
            f_axle = axle_force.get(el_id, 0.0)
            if force or f_axle:
                p_a = f_axle * rm * 0.5 * (st.omega_start[s_idx] + st.omega_end[s_idx])
                p_b = force * v_mid
                if p_a >= 0.0:
                    f.in_j += p_a * dt
                else:
                    f.out_j -= p_a * dt
                if p_b >= 0.0:
                    f.out_j += p_b * dt
                else:
                    f.in_j -= p_b * dt
                    f.in_rev_j -= p_b * dt

    def book_gears(self, st: DrivelineState, lay: DrivelineLayout, omega: list[float],
                   dt: float, cache: tuple, n: int | None = None) -> None:
        """Book a driveline's gears, splits and clutches for solver step
        ``n`` (the one being booked when None): the power through each gear
        is the sources' and clutches' power reaching it (each torque the
        step applied at the step's mean speed, from its start speeds
        ``omega`` and st.omega_end), passed on less its loss in the direction
        it flows; a split passes its input power to its outputs in its torque
        split (a locked one in the split it carried). With ``dt`` 0 it only
        sets the parts' last-step powers (their channels)."""
        sources, stages, splits, order, clutch_flows = cache[:5]
        if n is None:
            n = self.book.n
        omega = [0.5 * (w0 + w1) for w0, w1 in zip(omega, st.omega_end)]
        segs = st.dl.segments
        p_at = [[0.0] * len(seg.stages) for seg in segs]
        for s_idx in order:
            for src_cache, region in sources[s_idx]:
                p_at[s_idx][region] += src_cache.p_mech_w
        for (j, _, _, _), f in zip(lay.clutches, clutch_flows):
            # its gears' losses act on the torque the solve passed through them,
            # the clutch's torque at the step's start; the part the solver
            # adds as it locks reaches the shafts without them
            t_raw = st.clutch_raw.get(j.el_id, 0.0)
            p_at[j.child_a][j.child_a_region] -= t_raw * j.child_a_m * omega[j.child_a]
            p_at[j.child_b][j.child_b_region] += t_raw * j.child_b_m * omega[j.child_b]
            t_c = st.clutch_torque.get(j.el_id, 0.0)
            p_a = t_c * j.child_a_m * omega[j.child_a]
            p_b = t_c * j.child_b_m * omega[j.child_b]
            if p_a or p_b:
                f.port2(n, dt, p_a, p_b)
        for s_idx in order:
            pts = p_at[s_idx]
            for r, parent, eff, f in stages[s_idx]:
                p = pts[r]
                if p > 0.0:
                    p_out = p * eff
                    f.in_j += p * dt
                    f.out_j += p_out * dt
                    f.p_in_w, f.p_out_w = p, p_out
                    if p > f.peak_w:
                        f.peak_w = p
                elif p < 0.0:  # flowing back: it asks 1/eff of the road side
                    p_out = p / eff
                    f.in_j -= p_out * dt
                    f.in_rev_j -= p_out * dt
                    f.out_j -= p * dt
                    f.p_in_w, f.p_out_w = -p_out, -p
                    if -p > f.peak_w:
                        f.peak_w = -p
                else:
                    continue
                f.p_w = p
                f.n = n
                f.p_int += p * dt
                f.p2_int += p * p * dt
                pts[parent] += p_out
            sp = splits.get(s_idx)
            if sp is None:
                continue
            j, f = sp
            p = pts[segs[s_idx].out_region]
            if not p:
                continue
            p_out = p * j.eff if p >= 0 else p / j.eff
            share_b = j.f_b
            if dt and bool(self.params(j.el_id).get("locked", j.locked)):
                # the split it carried: each side's torque × speed
                pa = st.joint_torque_a.get(j.el_id, 0.0) * j.child_a_m * omega[j.child_a]
                pb = st.joint_torque_b.get(j.el_id, 0.0) * j.child_b_m * omega[j.child_b]
                if abs(pa + pb) > 1e-9:
                    share_b = min(1.0, max(0.0, pb / (pa + pb)))
            f.port2(n, dt, p, p_out)
            p_at[j.child_a][j.child_a_region] += (1.0 - share_b) * p_out
            p_at[j.child_b][j.child_b_region] += share_b * p_out

    def book_brakes(self, seg_brakes: list, tb: float, omega: float, dt: float) -> None:
        """Book a segment's brakes, which act with the torque ``tb`` at its
        mean speed ``omega``, shared in proportion to what each was asked."""
        n = self.book.n
        p_brake = -tb * omega  # braking power, W
        caps = [br.max_torque * abs(br.m) * max(0.0, min(1.0, self.rt.read_signal(
            br.el_id, "sig_demand_in") or 0.0)) for br, _ in seg_brakes]
        total = sum(caps)
        for (_, f), cap in zip(seg_brakes, caps):
            share = cap / total if total > 0 else 1.0 / len(seg_brakes)
            f.step(n, dt, share * p_brake, 0.0)

    def book_brake_stop(self, st: DrivelineState, lay: DrivelineLayout, seg_brakes: list,
                        clamped: list[tuple[int, float]], x_start: list[float]) -> None:
        """A braked coordinate that would have turned through zero in the
        step stopped at zero instead (a driveline does not turn back through
        its brakes). Its torques were booked at the step's mean speed as the
        solve applied them, but the stop also took the kinetic energy the
        overshoot past zero would have held: (x_c − x_u)·M·x̄ for the
        stopped speeds x_c, the unstopped ones x_u and the step's mean x̄.
        The stopped coordinate's brakes book it when they are applied, else
        the rotating parts do, so the books hold what the speeds hold."""
        plan, n = st.plan, st.plan.n
        m_in = [[0.0] * n for _ in range(n)]
        for terms in lay.inertia:
            for i, k, val in terms:
                m_in[i][k] += val
                if k != i:
                    m_in[k][i] += val
        x_mid = [0.5 * (a + b) for a, b in zip(x_start, plan.x)]
        for i, x_u in clamped:
            mismatch = (0.0 - x_u) * sum(m_in[i][k] * x_mid[k] for k in range(n))
            root = plan.coord_root[i]
            items = [(br, f) for s_idx, seg in enumerate(st.dl.segments)
                     if seg.brakes and plan.root_of_seg[s_idx] == root
                     for br, f in seg_brakes[s_idx]]
            caps = [br.max_torque * abs(br.m) * max(0.0, min(1.0, self.rt.read_signal(
                br.el_id, "sig_demand_in") or 0.0)) for br, _ in items]
            total = sum(caps)
            if total > 0:  # the brakes held it: theirs
                for (_, f), cap in zip(items, caps):
                    f.in_j -= mismatch * cap / total
            else:  # released, it was held at zero all the same (it does not turn back)
                self.rot_loss_j[self.dls.index(st)] -= mismatch

    def book_props(self, props: list, omega0: list[float], omega1: list[float],
                   dt: float) -> None:
        """Book a driveline's propeller-type loads for this solver step: the
        torque each took at the step's start speed (as the solve applied
        it), over the step's mean speed."""
        n = self.book.n
        for s_idx, pr, f in props:
            w_p = pr.m * omega0[s_idx]
            if not w_p:
                continue
            t_p = pr.t_ref * (abs(w_p) * RPM / pr.n_ref) ** 2  # its drag, against its speed
            p = t_p * pr.m * 0.5 * (omega0[s_idx] + omega1[s_idx]) * (1.0 if w_p > 0 else -1.0)
            f.step(n, dt, max(0.0, p), 0.0)

    def close_book(self) -> None:
        """Book what is kept as running totals: the batteries (their energy
        out and in and their losses, as the summary gives them), the engines'
        and fuel cells' fuel and their tanks, the consumers' mean power, the
        Vehicle and its road-load terms, and each driveline's rotating parts
        (their kinetic energy gained, net over the run)."""
        for b in self.batteries.values():
            f = b.flow
            f.in_j, f.out_j = b.energy_in_wh * 3600.0, b.energy_out_wh * 3600.0
            f.in_rev_j = f.in_j
            f.stored_j = f.in_j - f.out_j - b.loss_wh * 3600.0
            f.peak_w = max(b.p_peak_w, -b.p_low_w)
            f.p_int, f.p2_int = f.out_j - f.in_j, b.p2_j
        fuel_j = 0.0
        for ec in self.engines.values():
            fuel = ec.fuel_used_kg * self.fuel_lhv
            ec.flow.in_j += fuel - ec.flow.fuel_j
            ec.flow.fuel_j = fuel  # (close_book may run again: a cancelled run's result)
            fuel_j += fuel
        if self.model.fuel_tank and self.engines:
            tank = self.flow(self.model.fuel_tank)
            tank.out_j, tank.stored_j = fuel_j, -fuel_j
        if self.model.h2_tank and self.fuelcells:
            h2 = sum(fc.h2_j for fc in self.fuelcells.values())
            tank = self.flow(self.model.h2_tank)
            tank.out_j, tank.stored_j = h2, -h2
        for f in self.consumer_flow.values():
            f.p_int = f.in_j
        if self.veh_id and self.book.time_s > 0:
            f = self.flow(self.veh_id)
            (f.in_j, f.out_j, f.stored_j, f.in_rev_j, f.peak_w, f.p_int,
             f.p2_int) = self.veh_j
            f.terms = dict(zip(ROAD_TERMS, self.road_j))
        for k, ke in enumerate(self.rot_ke_j):
            if self.dls[k].book_key is None:
                continue  # never booked
            self.derive_gears(self.dls[k])
            self.close_rotating(k)
            ke = self.rot_ke_j[k]
            given = ke + self.rot_loss_j[k]  # (net in: its kinetic energy and its loss)
            rot = self.book.flow(f"rotating:{k}", None, "Rotating parts" if len(self.dls) < 2
                                 else f"Rotating parts (driveline {k + 1})", "driveline.inertia")
            rot.in_j, rot.out_j, rot.stored_j = max(given, 0.0), max(-given, 0.0), ke

    # ---- gear selection ---------------------------------------------------------

    def check_gear_shifts(self) -> bool:
        """Re-walk every driveline whose gearbox changed gear, in the same
        solver step. Returns True when a driveline shifted (a 'reconfigured'
        event).

        A shift changes the gearbox's speed factors and the inertia and
        efficiency reflected through it, so the driveline is walked again
        from the run's live parameter set: edits made during the run (grip,
        brake torque, locks …) stay in force; edits deferred to the next
        run stay deferred. The speeds jump to the new ratio as a rigid,
        instantaneous engagement makes them (carry_over: the driveline's
        angular momentum is kept and the kinetic energy that loses is the
        gearbox's loss). The first check, at t = 0, only takes the gear
        the controller asks for as the starting gear: when that is the gear
        the model was built in nothing is rebuilt, otherwise the driveline
        is set up in it from the vehicle speed, as at the start of the run."""
        rt = self.rt
        first, self.gears_checked = not self.gears_checked, True
        shifts = []
        for st in self.dls:
            changed: list[str] = []
            for seg in st.dl.segments:
                for gb in seg.gearboxes:
                    sig = rt.read_signal(gb.el_id, "sig_gear_in")
                    gear = round(sig) if sig is not None else float(
                        self.params(gb.el_id).get("default_gear", 1) or 1)
                    if self.gear_of.get(gb.el_id) != gear:
                        changed.append(gb.el_id)
                    self.gear_of[gb.el_id] = gear
            if not changed:
                continue
            new_dl = self.model.rewalk(st.dl, self.gear_of) if self.model.rewalk else None
            if new_dl is None:  # cannot happen for a model that built
                rt.warn_once("regear", "A driveline could not be rebuilt for a gear change "
                                       "— it keeps its previous gear.")
                continue
            old_dl, old_plan = st.dl, st.plan
            st.dl = new_dl
            self.normalize_wheel_loads()  # the new wheels hold their raw shares
            self.rebuild_plan(st, initial=first)
            if not first:
                shifts.append((st, old_dl, old_plan, tuple(changed)))
        if shifts:  # every driveline that shifted in this step, together
            self.carry_over(shifts, "gear shifts")
        return bool(shifts)


class _CtxSlave(Slave):
    """Base for the wholesale-wrapped slaves: no declared variables yet —
    the shared RunContext carries all coupling until per-component models
    are extracted (then VarDefs and master-pool routing take over)."""

    def __init__(self, ctx: RunContext):
        self.ctx = ctx

    def variables(self) -> list[VarDef]:
        return []

    def setup(self, t0: float) -> None:
        pass

    def set_inputs(self, values) -> None:
        pass

    def get_outputs(self) -> dict[str, float]:
        return {}


# blocks that may run slower than the solver step (their Sample Time; an
# FMU's Communication Step)
SAMPLED_BLOCKS = ("signal.script", "control.pid", "signal.lookup", "control.traction",
                  "signal.fmu")


class ControlSlave(_CtxSlave):
    """Signal sources + signal blocks (Script, PID, Lookup, Road Profile),
    evaluated every solver step in the model's topological order. A Script,
    PID or Lookup whose Sample Time is longer than the solver step runs only
    at multiples of it and holds its outputs in between. Also claims live
    parameter writes for the whole context (broadcast)."""

    slave_id = "control"

    def __init__(self, ctx: RunContext):
        super().__init__(ctx)
        self.next_sample: dict[str, float] = {}  # sampled blocks' next run time
        self.lookup_at: dict[str, tuple] = {}  # Lookup → (its table, where it read it)

    def setup(self, t0: float) -> None:
        self.next_sample.clear()
        self.lookup_at.clear()

    def set_parameter(self, name: str, value: object) -> ParamResult:
        el_id, key = split_var(name)
        return self.ctx.apply_set_param(el_id, key, value)

    def do_step(self, t: float, h: float) -> StepResult:
        ctx = self.ctx
        model, rt = ctx.model, ctx.rt

        ctx.publish_sources(t)

        # -- signal blocks (topological order, every solver step) ---------------
        for el_id in model.signal_blocks:
            el = model.elements[el_id]
            kind = model.cdef_of[el_id].id
            p = ctx.params(el_id)
            dt = h  # the block's time step, passed to scripts and the PID
            if kind in SAMPLED_BLOCKS:
                ts = float(p.get("sample_time_s", 0) or 0)
                if ts > h:
                    if t < self.next_sample.get(el_id, t) - 1e-6 * h:
                        held = self.lookup_at.get(el_id)
                        if held:  # a Lookup's output holds, read where it was
                            ctx.used(*held)
                        continue  # between samples: outputs hold
                    self.next_sample[el_id] = (math.floor(t / ts + 1e-6) + 1) * ts
                    dt = ts
            if kind == "signal.script":
                inputs = {}
                for port in (el.dynamicPorts or []):
                    if port.direction == "input":
                        inputs[port.id] = rt.read_signal(el_id, port.id) or 0.0
                try:
                    outs = ctx.sandbox.run(el_id, el.label, t, dt, inputs, dict(p))
                except ScriptError as e:
                    rt.message("error", str(e))
                    return StepResult(status="error", detail=str(e))
                out_ids = {po.id for po in (el.dynamicPorts or []) if po.direction == "output"}
                for key, value in outs.items():
                    if key in out_ids:
                        rt.publish(el_id, key, value)
                    else:
                        rt.warn_once(f"script-out:{el_id}:{key}",
                                     f"Script '{el.label}' returned '{key}' which is not one "
                                     f"of its output ports — value dropped.")
            elif kind == FMU_COMPONENT:
                in_ids, out_ids = ctx.fmu_ports[el_id]
                values = [rt.read_signal(el_id, k) or 0.0 for k in in_ids]
                try:
                    # to the end of this solver step (t + h), never further,
                    # even with a Communication Step: the worker steps the FMU
                    # from its own clock, so at a sample instant it catches up
                    # on the time since the last one, and its outputs are
                    # never ahead of the engine's time
                    outs = ctx.fmus[el_id].step(t, h, values)
                except FmuError as e:
                    rt.message("error", str(e))
                    return StepResult(status="error", detail=str(e))
                for key, value in zip(out_ids, outs):
                    rt.publish(el_id, key, value)
            elif kind == "control.pid":
                sp = rt.read_signal(el_id, "sig_setpoint_in") or 0.0
                fb = rt.read_signal(el_id, "sig_feedback_in") or 0.0
                st_pid = ctx.pid_state[el_id]
                err = sp - fb
                kp = float(p.get("kp", 1.0))
                ki = float(p.get("ki", 0.0))
                kd = float(p.get("kd", 0.0))
                lo = float(p.get("out_min", -1.0))
                hi = float(p.get("out_max", 1.0))
                deriv = (err - st_pid["prev_err"]) / dt
                out_unsat = kp * err + ki * (st_pid["integral"] + err * dt) + kd * deriv
                if lo <= out_unsat <= hi or err * out_unsat < 0:  # anti-windup
                    st_pid["integral"] += err * dt
                out = max(lo, min(hi, kp * err + ki * st_pid["integral"] + kd * deriv))
                st_pid["prev_err"] = err
                rt.publish(el_id, "sig_out", out)
            elif kind == "control.traction":
                rt.publish(el_id, "sig_out", traction_control(
                    ctx.pid_state[el_id], p, t, dt,
                    rt.read_signal(el_id, "sig_demand_in") or 0.0,
                    rt.read_signal(el_id, "sig_slip_in"),
                    rt.read_signal(el_id, "sig_slip2_in"),
                    rt.read_signal(el_id, "sig_speed_in")))
            elif kind == "signal.lookup":
                t1, t2 = ctx.lookup_cache[el_id]
                x_in = rt.read_signal(el_id, "sig_x_in") or 0.0
                if str(p.get("mode", "1D")) == "2D":
                    y_in = rt.read_signal(el_id, "sig_y_in") or 0.0
                    self.lookup_at[el_id] = (t2, x_in, y_in)
                else:
                    self.lookup_at[el_id] = (t1, x_in)
                table, *point = self.lookup_at[el_id]
                rt.publish(el_id, "sig_out", table.at(*point))
                ctx.used(table, *point)
            elif kind == "signal.road_profile":
                pts = ctx.profile_points(el_id)
                mode = str(p.get("mode", "distance"))
                if mode == "distance":
                    x_in = rt.read_signal(el_id, "sig_distance_in")
                    if x_in is None and ctx.veh_id:
                        x_in = rt.signal_values.get((ctx.veh_id, "sig_distance"), 0.0)
                    x_in = x_in or 0.0
                else:
                    x_in = t
                rt.publish(el_id, "sig_grade",
                           interp_profile(pts, x_in, bool(p.get("repeat", False))))
        return StepResult()


def traction_control(st: dict, p: dict, t: float, dt: float, demand: float,
                     slip: Optional[float], slip2: Optional[float],
                     speed_kmh: Optional[float]) -> float:
    """The Traction Control block (MOD-45): the demand, held to a limit
    that keeps the driven wheels' slip at the target. Launch: from rest the
    limit ramps from the Launch Torque share to 1 over the Launch Ramp
    Time, and slip control starts only above the Minimum Speed (below it
    a slip is a ratio over a speed near 0). Then a PI loop on the larger of
    the two slips: limit = clamp(I + Kp·(target − slip)), with
    I += Ki·(target − slip)·dt held to 0..1 (anti-windup). Braking and
    regeneration (a demand of 0 or less) pass through."""
    target = float(p.get("target_slip", 0.1))
    kp = float(p.get("kp", 0.5))
    ki = float(p.get("ki", 10.0))
    ramp = max(0.0, float(p.get("launch_ramp_s", 0.3)))
    start = min(1.0, max(0.0, float(p.get("launch_torque_pct", 60)) / 100.0))
    v_min = max(0.0, float(p.get("min_speed_kmh", 5)))
    if demand <= 0:
        st["integral"], st["launch_t"] = 1.0, None
        return demand
    slow = speed_kmh is not None and abs(speed_kmh) < v_min
    if slow and st["launch_t"] is None:
        st["launch_t"] = t
    limit = 1.0
    if st["launch_t"] is not None and ramp > 0:
        limit = min(1.0, start + (1.0 - start) * (t - st["launch_t"]) / ramp)
    slips = [s for s in (slip, slip2) if s is not None]
    if slips and not slow:
        err = target - max(slips)
        st["integral"] = min(1.0, max(0.0, st["integral"] + ki * err * dt))
        limit = min(limit, max(0.0, min(1.0, st["integral"] + kp * err)))
    elif slow:
        st["integral"] = limit  # the loop takes over from the launch ramp
    if limit >= 1.0:
        st["launch_t"] = None if not slow else st["launch_t"]
    return min(demand, limit)


class GearSlave(_CtxSlave):
    """Gear-selection check every solver step (after signals, before the
    driver) — a driveline rebuild surfaces as a 'reconfigured' event."""

    slave_id = "gear"

    def do_step(self, t: float, h: float) -> StepResult:
        changed = self.ctx.check_gear_shifts()
        return StepResult(events=["reconfigured"] if changed else [])


class SourceLimitSlave(_CtxSlave):
    """Source-limit handshake, first half: before the driver and the
    mechanics, every source tree states what its source can deliver and
    absorb over this solver step and serves its fixed loads."""

    slave_id = "limits"

    def do_step(self, t: float, h: float) -> StepResult:
        self.ctx.update_source_limits(t)
        return StepResult()


class DriverSlave(_CtxSlave):
    """Speed-following PI with capability-aware recuperation blending: when
    braking, the motors recuperate what their supplies can take this step
    (up to the Recuperation Weight) and the friction brakes do the rest."""

    slave_id = "driver"

    def __init__(self, ctx: RunContext):
        super().__init__(ctx)
        self.layout_seen = -1  # ctx.layout_version the list below belongs to
        self.brakes: list[BrakeRef] = []
        self.flat_out = False  # a performance test held full throttle ...
        self.reached = False  # ... and then reached its target

    def regen_share(self, motors: list[tuple[MotorCache, float, object]], want: float) -> float:
        """The share k ≤ ``want`` of full regeneration — a traction command
        of −k to every motor — to ask for: ``want`` itself when each motor's
        bus can absorb its electrical output over this step (the handshake's
        regen room: what the source takes plus the loads it serves),
        otherwise the largest share below it that they can, found on the
        motors' own loss maps. (At low speed more command can mean less
        power fed back, so the command actually sent is what is checked.)"""
        ctx = self.ctx

        def fits(k: float) -> bool:
            fed: dict[int, float] = defaultdict(float)
            for mc, omega, bus in motors:
                torque, powered = ctx.motor_command(mc, -k, omega)
                if powered:
                    fed[bus.id] += ctx.motor_power(mc, torque, omega)
            return all(p >= -ctx.regen_room_w.get(b, 0.0) for b, p in fed.items())

        if want <= 0.0 or fits(want):
            return max(0.0, want)
        lo, hi = 0.0, want  # a command of 0 is always accepted (inverter off)
        for _ in range(20):
            mid = 0.5 * (lo + hi)
            lo, hi = (mid, hi) if fits(mid) else (lo, mid)
        return lo

    def do_step(self, t: float, h: float) -> StepResult:
        ctx = self.ctx
        model, rt, dt = ctx.model, ctx.rt, ctx.dt
        drv_id = model.driver
        if not drv_id:
            return StepResult()
        if ctx.full_throttle:  # an acceleration test: full throttle, no target read
            for port, value in (("sig_traction_cmd", 1.0), ("sig_brake_cmd", 0.0),
                                ("sig_accel_pedal", 1.0), ("sig_brake_pedal", 0.0)):
                rt.publish(drv_id, port, value)
            return StepResult()
        dp = ctx.params(drv_id)
        target_kmh = rt.read_signal(drv_id, "sig_target_in")
        if target_kmh is None:
            rt.warn_once("driver-no-target",
                         "Driver has no Target Speed signal — it holds 0 km/h.",
                         level="info")
            target_kmh = 0.0
        # actual-speed feedback: wired signal, else the vehicle state
        fb_kmh = rt.read_signal(drv_id, "sig_speed_in")
        if fb_kmh is None:
            fb_kmh = ctx.v * 3.6
        kp = float(dp.get("driver_kp", 0.35))
        ki = float(dp.get("driver_ki", 0.08))
        regen_w = max(0.0, min(1.0, float(dp.get("regen_weight_pct", 80)) / 100.0))
        err = target_kmh - fb_kmh
        cmd_unsat = kp * err + ki * ctx.driver_integral
        cmd = max(-1.0, min(1.0, cmd_unsat))
        if ctx.performance and not self.reached:
            if err > 0:
                # a performance test: full throttle up to the target (a PI
                # never quite reaches a step target, so no time could be taken
                # there); set before the anti-windup, so the integral does not
                # wind up
                cmd = 1.0
                self.flat_out = True
            elif self.flat_out:
                # there: the PI holds the target from now on, as in a cycle
                # (full throttle each time the car dipped below it would
                # switch between throttle and brakes, and make up the energy)
                self.reached = True
        if cmd == cmd_unsat or err * cmd_unsat < 0:
            ctx.driver_integral += err * dt

        if cmd >= 0:
            traction_cmd, brake_cmd = cmd, 0.0
        else:
            # full regeneration at the wheels: every live motor's generator
            # torque limit, reflected through its gears — regenerating, the gear
            # losses come off the torque that reaches the motor, as in the
            # mechanics (worked out only when braking: a step's hot path)
            t_motor_cap = 0.0
            regen_motors: list[tuple[MotorCache, float, object]] = []
            for st in ctx.dls:
                if st.plan.over_constrained or not st.plan.n:
                    continue
                lay = ctx.layout(st)
                if not lay.has_wheels:
                    continue
                for s_idx, src, r_eff in lay.motors:
                    mc = ctx.motors[src.el_id]
                    bus = ctx.motor_bus.get(mc.el_id)
                    if ctx.motor_volts(mc) <= 1.0:
                        continue  # no live supply: it cannot regenerate
                    omega_m = src.m * ctx.seg_speed(st, s_idx)
                    t_q4 = -ctx.motor_command(mc, -1.0, omega_m)[0]  # 0 above its maximum speed
                    t_motor_cap += t_q4 * r_eff / max(1e-3, src.eff * st.plan.eff_chain[s_idx])
                    regen_motors.append((mc, omega_m, bus))
            if self.layout_seen != ctx.layout_version:  # brakes of every driveline
                self.layout_seen = ctx.layout_version
                self.brakes = [br for st in ctx.dls for seg in st.dl.segments for br in seg.brakes]
            fr_cap = sum(br.max_torque * br.m for br in self.brakes)
            taper = max(0.0, min(1.0, ctx.v / 3.0))
            if taper >= 1.0:
                for _, _, bus in regen_motors:
                    if bus.battery and ctx.battery_full(ctx.batteries[bus.battery]):
                        rt.warn_once(f"fullbrake:{bus.battery}",
                                     f"Battery '{model.elements[bus.battery].label}' is full — "
                                     f"no recuperation while braking (t = {t:.0f} s).",
                                     level="info")
            regen_avail = t_motor_cap * taper
            d = -cmd
            t_req = d * (fr_cap + regen_w * regen_avail)
            t_rg = min(regen_w * regen_avail, t_req)
            # no more recuperation than the supplies can take this step
            # (source-limit handshake: state of charge, charge limit, one-way
            # DC-DC, fuel cell), checked on the motors' own maps so the
            # handshake never has to cut it; the friction brakes take the rest
            share = (self.regen_share(regen_motors, min(1.0, t_rg / t_motor_cap))
                     if t_motor_cap > 0 else 0.0)
            t_rg = share * t_motor_cap
            t_fr = min(fr_cap, t_req - t_rg)
            traction_cmd = -share
            brake_cmd = t_fr / max(fr_cap, 1e-6) if fr_cap > 0 else 0.0
        rt.publish(drv_id, "sig_traction_cmd", traction_cmd)
        rt.publish(drv_id, "sig_brake_cmd", brake_cmd)
        rt.publish(drv_id, "sig_accel_pedal", max(0.0, cmd))
        rt.publish(drv_id, "sig_brake_pedal", max(0.0, -cmd))
        return StepResult()


class MechanicalSlave(_CtxSlave):
    """Per-driveline Lagrangian solve (M ẋ = Q) plus the longitudinal
    vehicle integration — one slave because tire slip couples them stiffly."""

    slave_id = "mechanical"

    def setup(self, t0: float) -> None:
        # the vehicle's initial state is on the signal bus before the first step
        ctx = self.ctx
        if ctx.veh_id:
            ctx.rt.publish(ctx.veh_id, "sig_speed", ctx.v * 3.6)
            ctx.rt.publish(ctx.veh_id, "sig_distance", ctx.distance)

    def do_step(self, t: float, h: float) -> StepResult:
        ctx = self.ctx
        rt, dt = ctx.rt, ctx.dt
        if ctx.veh_id:  # the road's slope angle, for the tyres and the vehicle alike
            theta = math.atan((rt.read_signal(ctx.veh_id, "sig_grade_in") or 0.0) / 100.0)
            ctx.slope_sin, ctx.slope_cos = math.sin(theta), math.cos(theta)
            ctx.read_ambient(t)
            ctx.update_wheel_loads()  # for this step's tyres, from the last step's acceleration
        active = [st for st in ctx.dls if not st.plan.over_constrained and st.plan.n]

        # segment speeds at the start of the step, and every motor's command
        omegas = [[ctx.seg_speed(st, s) for s in range(len(st.dl.segments))] for st in active]
        requests: dict[str, tuple[float, float]] = {}
        for st, omega_seg in zip(active, omegas):
            for s_idx, seg in enumerate(st.dl.segments):
                for src in seg.sources:
                    if src.kind == "motor" and src.el_id in ctx.motors:
                        requests[src.el_id] = (rt.read_signal(src.el_id, "sig_demand_in") or 0.0,
                                               src.m * omega_seg[s_idx])
        # source-limit handshake: every motor's request against its bus first
        ctx.allocate_motor_power(requests, t)

        # mechanics ------------------------------------------------------------
        wheel_book, gear_book = ctx.mech_book()  # its energy book (MOD-10)
        braking = []  # (brakes, torque, start speed, driveline, segment) to book
        v0 = ctx.v
        v_den0 = max(abs(v0), V_EPS)
        last_forces = ctx.last_forces
        sig_route, sig_values = ctx.model.signal_route, rt.signal_values
        for st, omega_seg in zip(active, omegas):
            omega_seg_start = omega_seg
            plan = st.plan
            lay = ctx.layout(st)
            n = plan.n
            m_mat = [[0.0] * n for _ in range(n)]
            q_vec = [0.0] * n
            x = plan.x
            shafts = []  # (motor or engine, its speed factor, segment): booked after the solve
            axles = []  # (wheel, segment, its tyre force, its implicit part per rad/s)
            # the clutches: dry friction. A clutch that slips passes its whole
            # torque (engagement × capacity) against its slip; one that does
            # not (stuck) passes whatever keeps its two sides together, up to
            # that capacity. Their modes are settled with the solve below;
            # here their torques at the step's start, for the gear losses of
            # the segments they drive (a stuck clutch's from the last step)
            clutch_t: list[float] = []
            clutch_cap: list[float] = []
            clutch_slip: list[float] = []  # each one's slip at the step's start, rad/s
            clutch_mode: list[float | None] = []  # None: stuck, else its torque's sign
            for j, ga, gb, rel_pairs in lay.clutches:
                engage = rt.read_signal(j.el_id, "sig_engage_in")
                engage = max(0.0, min(1.0, engage if engage is not None else 1.0))
                cap_c = engage * max(0.0, float(ctx.params(j.el_id).get("max_torque_Nm", 0)))
                w_a = j.child_a_m * omega_seg[j.child_a]
                w_b = j.child_b_m * omega_seg[j.child_b]
                d_omega = w_a - w_b
                if cap_c <= 0:
                    mode, t_c = 0.0, 0.0  # open
                elif abs(d_omega) <= 1e-9 * (abs(w_a) + abs(w_b) + 1.0):
                    mode = None  # its sides turn together: it holds them, if it can
                    t_c = max(-cap_c, min(cap_c, st.clutch_torque.get(j.el_id, 0.0)))
                else:
                    mode = 1.0 if d_omega > 0 else -1.0
                    t_c = mode * cap_c
                clutch_t.append(t_c)
                clutch_cap.append(cap_c)
                clutch_slip.append(d_omega)
                clutch_mode.append(mode)
            # torque-source bookkeeping for joint channels
            torque_above: dict[int, float] = defaultdict(float)  # root seg → torque at axis
            brake_t = [0.0] * len(st.dl.segments)  # each segment's brake torque
            for s_idx, seg in enumerate(st.dl.segments):
                g = plan.gvec[s_idx]
                for i, k, val in lay.inertia[s_idx]:
                    m_mat[i][k] += val
                omega = omega_seg[s_idx]
                tau = 0.0
                arms = lay.clutch_arms[s_idx]
                if seg.sources or arms:
                    # the sources' and clutches' torques reach the segment's
                    # output through its gears, then the road through the
                    # splits below: each loss acts on the net torque through it
                    t_at = [0.0] * len(seg.stages)
                    for src in seg.sources:
                        omega_src = src.m * omega
                        if src.kind == "motor" and src.el_id in ctx.motors:
                            demand = rt.read_signal(src.el_id, "sig_demand_in") or 0.0
                            cache = ctx.motors[src.el_id]
                            t_net = ctx.motor_torque(cache, demand, omega_src, book_shaft=False)
                        elif src.kind == "engine" and src.el_id in ctx.engines:
                            cache = ctx.engines[src.el_id]
                            t_net = ctx.engine_torque(cache, omega_src, book_shaft=False)
                        else:
                            continue
                        shafts.append((cache, src.m, s_idx))
                        t_at[src.region] += t_net * src.m
                    t_clutch = 0.0
                    for c_idx, arm, region in arms:
                        t_at[region] += clutch_t[c_idx] * arm
                        t_clutch += clutch_t[c_idx] * arm
                    t_out = through_gears(seg, t_at, omega)
                    eff = plan.eff_chain[s_idx]
                    # the clutches' own torques are applied with their implicit part
                    tau += (t_out * eff if t_out * omega >= 0 else t_out / eff) - t_clutch
                    torque_above[plan.root_of_seg[s_idx]] += (
                        t_out / max(1e-9, plan.scale_of_seg[s_idx]))
                for w in seg.wheels:
                    # wheel_force(w, omega), inline (every solver step)
                    n_load = w.n_load
                    if n_load <= 0:
                        last_forces[w.el_id] = 0.0
                        continue
                    mu = tyre_mu(w, n_load) if w.dmu_per_n else w.mu
                    k_slip = w.c_slip * ((w.m * omega * w.radius - v0) / v_den0)
                    f = n_load * (mu if k_slip > mu else -mu if k_slip < -mu else k_slip)
                    tau += -f * w.radius * w.m
                    last_forces[w.el_id] = f
                    if not abs(k_slip) >= mu:  # not saturated: damping, implicit
                        dmp = n_load * w.c_slip * w.radius ** 2 * w.m ** 2 / v_den0
                        if dmp > 0:
                            c = dt * dmp
                            for i, k, gi, gk in lay.pairs[s_idx]:
                                m_mat[i][k] += c * gi * gk
                        axles.append((w, s_idx, f, n_load * w.c_slip * w.radius * w.m / v_den0))
                    else:
                        axles.append((w, s_idx, f, 0.0))
                tau += ctx.prop_torque(seg, omega) if seg.props else 0.0
                cap = 0.0
                for br in seg.brakes:  # brake_capacity(seg), inline
                    route = sig_route.get((br.el_id, "sig_demand_in"))
                    cmd = (sig_values.get(route) if route is not None else None) or 0.0
                    cmd = max(0.0, min(1.0, cmd))
                    sig_values[(br.el_id, "sig_torque")] = cmd * br.max_torque
                    cap += cmd * br.max_torque * br.m
                if cap > 0:
                    # static hold only when this segment carries a coordinate
                    coord = lay.hold_coord[s_idx]
                    if coord is not None and abs(omega) <= W_EPS:
                        j_over_dt = max(m_mat[coord][coord], 1e-4) / dt
                        brake_t[s_idx] = ctx.apply_brake(tau, omega, cap, j_over_dt)
                    else:
                        brake_t[s_idx] = -_sign(omega) * cap
                    tau += brake_t[s_idx]
                    if brake_t[s_idx]:
                        braking.append((s_idx, brake_t[s_idx], omega))
                for i in range(n):
                    q_vec[i] += g[i] * tau

            for i in range(n):  # symmetrize
                for k in range(i + 1, n):
                    m_mat[k][i] = m_mat[i][k]
            # the clutches, settled with the solve: a slipping one adds its
            # torque; a stuck one holds its slip at zero over the step with
            # the torque λ that takes (a constraint, M α + Σ λ r = Q, r·α =
            # −slip/dt, r its sides' speed difference per coordinate). One
            # that would need more than its capacity slips at it instead; one
            # whose slip would pass through zero in the step sticks in it.
            # Before, a slipping clutch could overshoot its lock-up and ring.
            stuck = [c for c, mode in enumerate(clutch_mode) if mode is None]
            freed: set[int] = set()  # came unstuck this step: they slip on

            def solve_clutches() -> tuple[list[float], dict[int, float]]:
                q_c = q_vec[:]
                for c, ((j, ga, gb, _), mode) in enumerate(zip(lay.clutches, clutch_mode)):
                    if mode:  # slipping: its whole torque, against its slip
                        t_c = mode * clutch_cap[c]
                        for i in range(n):
                            q_c[i] += -t_c * ga[i] + t_c * gb[i]
                if not stuck:
                    return solve_linear(m_mat, q_c), {}
                size = n + len(stuck)
                a_mat = [row[:] + [0.0] * len(stuck) for row in m_mat] + [
                    [0.0] * size for _ in stuck]
                for r, c in enumerate(stuck):
                    _, ga, gb, _ = lay.clutches[c]
                    for i in range(n):
                        a_mat[i][n + r] = a_mat[n + r][i] = ga[i] - gb[i]
                    q_c.append(-clutch_slip[c] / dt)
                sol = solve_linear(a_mat, q_c)
                return sol[:n], dict(zip(stuck, sol[n:]))

            try:
                for _ in range(2 * len(lay.clutches) + 1):
                    try:
                        alpha, held = solve_clutches()
                    except SingularMatrixError:
                        if not stuck:
                            raise
                        # (clutches that cannot all be held at once: they slip)
                        for c in stuck:
                            clutch_mode[c] = 1.0 if clutch_slip[c] >= 0 else -1.0
                            freed.add(c)
                        stuck = []
                        alpha, held = solve_clutches()
                    changed = False
                    for c in list(stuck):  # more than it can pass: it slips
                        if abs(held[c]) > clutch_cap[c] * (1.0 + 1e-9):
                            clutch_mode[c] = 1.0 if held[c] > 0 else -1.0
                            stuck.remove(c)
                            freed.add(c)
                            changed = True
                    for c, ((j, ga, gb, _), mode) in enumerate(zip(lay.clutches, clutch_mode)):
                        if mode and c not in freed:  # its slip through zero: it sticks
                            s_end = clutch_slip[c] + dt * sum((ga[i] - gb[i]) * alpha[i]
                                                              for i in range(n))
                            if s_end * mode <= 0.0:
                                clutch_mode[c] = None
                                stuck.append(c)
                                changed = True
                    if not changed:
                        break
                else:  # (every clutch changed what it could: the modes it ended in)
                    alpha, held = solve_clutches()
            except SingularMatrixError:
                detail = (
                    f"Driveline equations became numerically singular at t = {t:g} s "
                    "(check gear ratios, inertias and joint configuration) — "
                    "solve aborted."
                )
                rt.message("error", detail)
                return StepResult(status="error", detail=detail)
            for c, (j, _, _, _) in enumerate(lay.clutches):
                st.clutch_raw[j.el_id] = clutch_t[c]  # (the torque its gear losses were worked out on)
                st.clutch_torque[j.el_id] = (held[c] if clutch_mode[c] is None
                                             else (clutch_mode[c] or 0.0) * clutch_cap[c])
            clamped = []  # (coordinate, its speed unclamped)
            x_start = x[:]
            for i in range(n):
                x_new = x[i] + alpha[i] * dt
                # brake zero-crossing clamp on braked coordinates
                if lay.braked[i] and x[i] * x_new < 0:
                    clamped.append((i, x_new))
                    x_new = 0.0
                x[i] = x_new

            # the sources' speeds and the joints' channels
            omega_seg = st.omega_end = [ctx.seg_speed(st, s) for s in range(len(st.dl.segments))]
            # the motors' and engines' shaft power and the tyres' force on the
            # axles, as the step applied them: each torque over the step's
            # mean speed (its books close on the kinetic energy it gave)
            for cache, m, s_idx in shafts:
                p_mech = cache.torque * m * 0.5 * (omega_seg_start[s_idx] + omega_seg[s_idx])
                cache.p_mech_w = p_mech
                if isinstance(cache, MotorCache):
                    cache.p_loss_w = cache.p_elec_w - p_mech
                ctx.book_shaft_power(cache, p_mech)
            for w, s_idx, f, k_lin in axles:  # (its implicit part as solved, before a brake's stop)
                ctx.wheel_axle_force[w.el_id] = f + k_lin * dt * sum(
                    g * a for g, a in zip(plan.gvec[s_idx], alpha)) if k_lin else f
            st.chain_power_w = 0.0
            for s_idx, seg in enumerate(st.dl.segments):
                for src in seg.sources:
                    cache = ctx.motors.get(src.el_id) or ctx.engines.get(src.el_id)
                    if cache is not None:
                        cache.rpm = abs(src.m * omega_seg[s_idx]) * RPM
                        st.chain_power_w += getattr(cache, "p_mech_w", 0.0)
            # the clutches' channels: the slip the step left (0 when stuck)
            # and the torque that acted over it (set with the solve)
            for c, (j, _, _, _) in enumerate(lay.clutches):
                st.clutch_slip[j.el_id] = (0.0 if clutch_mode[c] is None else
                                           j.child_a_m * omega_seg[j.child_a]
                                           - j.child_b_m * omega_seg[j.child_b])
            for j in st.dl.joints:
                if j.kind != "split":
                    continue
                omega_in = (j.parent_m * omega_seg[j.parent_seg]
                            if j.parent_seg >= 0 else 0.0)
                st.joint_speed_in[j.el_id] = omega_in
                t_cross = (torque_above.get(plan.root_of_seg[j.parent_seg], 0.0)
                           * plan.scale_of_seg[j.parent_seg] / max(1e-9, j.parent_m)
                           if j.parent_seg >= 0 else 0.0)
                locked_now = bool(ctx.params(j.el_id).get("locked", j.locked))
                t_out = t_cross * j.ratio * j.eff
                if not locked_now:
                    st.joint_torque_a[j.el_id] = (1.0 - j.f_b) * t_out
                    st.joint_torque_b[j.el_id] = j.f_b * t_out
                else:
                    # emergent split: each side consumes inertia + local loads
                    for side, child, child_m in (("a", j.child_a, j.child_a_m),
                                                 ("b", j.child_b, j.child_b_m)):
                        seg = st.dl.segments[child]
                        g = plan.gvec[child]
                        a_axis = sum(g[i] * alpha[i] for i in range(n))
                        local = sum(ctx.wheel_force(w, omega_seg[child])[1] for w in seg.wheels)
                        val = max(1e-4, seg.inertia) * a_axis - local
                        if side == "a":
                            st.joint_torque_a[j.el_id] = val
                        else:
                            st.joint_torque_b[j.el_id] = val
            gb = gear_book.get(id(st))
            if gb is not None:
                if ctx.rot_first[gb[8]] is None:  # the speeds its plan opened with
                    ctx.rot_first[gb[8]] = omega_seg_start
                if gb[3]:
                    if not gb[9]:
                        ctx.book_gears(st, lay, omega_seg_start, dt, gb)
                    elif gb[4]:  # clutches: what derive_gears cannot know
                        ctx.book_mixed(st, omega_seg_start, dt, gb)
                st.omega_start = omega_seg_start
                for s_idx, tb, w0 in braking:  # braking power at the step's mean speed
                    ctx.book_brakes(gb[5][s_idx], tb, 0.5 * (w0 + omega_seg[s_idx]), dt)
                if clamped:
                    ctx.book_brake_stop(st, lay, gb[5], clamped, x_start)
                if gb[11]:
                    ctx.book_props(gb[11], omega_seg_start, omega_seg, dt)
            braking.clear()

        # vehicle --------------------------------------------------------------
        if ctx.veh_id:
            f_tire = 0.0
            f_roll = 0.0
            at_grip = False  # a driven wheel at the tyres' grip limit (acceleration tests)
            v = ctx.v
            v_den = max(abs(v), V_EPS)
            end_force = ctx.wheel_end_force
            for st in active:  # at the wheel speeds just integrated
                driven = ctx.full_throttle and any(seg.sources for seg in st.dl.segments)
                for s_idx, seg in enumerate(st.dl.segments):
                    for w in seg.wheels:
                        # wheel_force(w, …, damping=False)[0], inline (every solver step)
                        n_load = w.n_load
                        if n_load <= 0:
                            f_w = 0.0
                        else:
                            mu = tyre_mu(w, n_load) if w.dmu_per_n else w.mu
                            k_slip = w.c_slip * ((w.m * st.omega_end[s_idx] * w.radius - v) / v_den)
                            f_w = n_load * (mu if k_slip > mu else -mu if k_slip < -mu else k_slip)
                        end_force[w.el_id] = f_w
                        f_tire += f_w
                        f_roll += w.c_rr * w.n_load
                        if driven and abs(f_w) >= tyre_mu(w, w.n_load) * w.n_load > 0:
                            at_grip = True
            if at_grip:
                ctx.grip_limited_s += dt
            f_aero, f_roll = ctx.road_load(ctx.v, f_roll, ctx.slope_cos)
            f_grade = ctx.veh_mass * GRAVITY * ctx.slope_sin
            v_start = ctx.v
            # Rolling resistance acts in full while the car rolls, to the stop.
            # A car that would roll through zero within the step stops in it,
            # at t* = v₀ / |a|, and stays stopped: at rest the rolling
            # resistance holds it (static friction) until what pushes it, the
            # tyres less the slope, beats it. It never rolls backwards.
            push = f_tire - f_grade
            if v_start > 0.0 or push > f_roll + f_aero:
                accel = (push - f_aero - f_roll) / ctx.veh_mass
                v_end = v_start + accel * dt
                if v_end > 0.0:
                    v_mid = 0.5 * (v_start + v_end)
                else:  # it stops at t* in the step: its mean speed over the step
                    v_end = 0.0
                    v_mid = 0.5 * v_start * v_start / (-accel * dt)
            else:  # held at rest
                v_end = v_mid = 0.0
            ctx.v = v_end
            ctx.accel = (v_end - v_start) / dt  # as moved: 0 while held at rest
            ctx.distance += v_mid * dt  # (the speed is linear over the step, to the stop)
            rt.publish(ctx.veh_id, "sig_speed", ctx.v * 3.6)
            rt.publish(ctx.veh_id, "sig_distance", ctx.distance)
            # its energy book (MOD-10), inline: the tyres' power in, air drag and
            # rolling resistance lost, kinetic and potential energy stored, at
            # the step's mean speed (so its books close as its speed was
            # integrated, a stop within the step included); close_book makes
            # its Flow of the running totals
            ctx.v_mid = v_mid
            ke_w = 0.5 * ctx.veh_mass * (ctx.v * ctx.v - v_start * v_start) / dt
            road = ctx.road_w  # [air drag, rolling resistance, climbing, acceleration], W
            p_aero, p_roll, p_grade = f_aero * v_mid, f_roll * v_mid, f_grade * v_mid
            road[0], road[1], road[2], road[3] = p_aero, p_roll, p_grade, ke_w
            acc = ctx.road_j
            acc[0] += p_aero * dt
            acc[1] += p_roll * dt
            acc[2] += p_grade * dt
            acc[3] += ke_w * dt
            tot = ctx.veh_j  # in, out, stored, from the road side, peak, ∫P, ∫P²
            p_in = f_tire * v_mid
            if p_in >= 0:
                tot[0] += p_in * dt
            else:
                tot[1] -= p_in * dt
                tot[3] -= p_in * dt
            tot[2] += (ke_w + p_grade) * dt
            if p_in > tot[4] or -p_in > tot[4]:
                tot[4] = abs(p_in)
            tot[5] += p_in * dt
            tot[6] += p_in * p_in * dt
            ctx.book_wheels(wheel_book, dt)
        return StepResult()


class ElectricalSlave(_CtxSlave):
    """Bus power balance in dependency order: consumers, motors, DC-DC
    bridges, then the bus source (battery ECM / voltage source / fuel cell).
    The handshake keeps every load inside what its source can do; a clamp
    here is a last resort, and what it drops is the energy residual."""

    slave_id = "electrical"

    def do_step(self, t: float, h: float) -> StepResult:
        ctx = self.ctx
        model, rt, dt = ctx.model, ctx.rt, ctx.dt
        dcdc_draw: dict[str, float] = {}
        for bus in model.buses:
            load_w = gross_w = 0.0
            for c_id in bus.consumers:
                p_w = ctx.consumer_w.get(c_id, 0.0)
                rt.publish(c_id, "sig_power", p_w / 1000.0)
                load_w += p_w
                gross_w += p_w
                if p_w:  # its energy book (MOD-10), inline: all of it is used up
                    f = ctx.consumer_flow[c_id]
                    f.in_j += p_w * dt
                    f.p2_int += p_w * p_w * dt
                    if p_w > f.peak_w:
                        f.peak_w = p_w
                if c_id in ctx.climate:
                    cl = ctx.climate[c_id][1]
                    # cut back by its source: it heats or cools that much less
                    heat = cl.heat_w * (p_w / cl.asked_w if cl.asked_w > 0 else 0.0)
                    cl.energy_j += p_w * dt
                    if heat > 0:
                        cl.heat_j += heat * dt
                    else:
                        cl.cool_j -= heat * dt
                    rt.publish(c_id, "sig_heat", heat / 1000.0)
                    rt.publish(c_id, "sig_cop", cl.cop)
            for m_id in bus.motors:
                p_w = ctx.motors[m_id].p_elec_w if m_id in ctx.motors else 0.0
                load_w += p_w
                gross_w += abs(p_w)
            for d_id in bus.dcdc_in:
                load_w += dcdc_draw.get(d_id, 0.0)
                gross_w += dcdc_draw.get(d_id, 0.0)
            # DC-DC feeding a battery bus works at its power setpoint (as far as
            # its supply allows) and throttles back when the battery is full
            if bus.battery:
                sps = [(d_id, ctx.dcdc_setpoint_w.get(d_id, 0.0)) for d_id in bus.dcdc_out]
                sp_total = sum(sp for _, sp in sps)
                absorb = ctx.source_window.get(bus.id, (0.0, math.inf))[1]
                inflow = max(0.0, min(sp_total, load_w + absorb))
                for d_id, sp in sps:
                    out = sp * inflow / sp_total if sp_total > 0 else 0.0
                    dcdc_draw[d_id] = out / ctx.dcdc_eta(d_id)
                    ctx.dcdc_flows[d_id] = (dcdc_draw[d_id], out)
                load_w -= inflow
                gross_w += inflow
            ctx.bus_loads[bus.id] = load_w
            for n_id in bus.nodes:
                rt.publish(n_id, "sig_power", load_w / 1000.0)

            residual_w = 0.0  # load no source covered (+) or absorbed (−)
            if bus.battery:
                b = ctx.batteries[bus.battery]
                deliver, absorb = ctx.source_window.get(bus.id, (math.inf, math.inf))
                p_w = max(-absorb, min(deliver, load_w))
                residual_w = load_w - p_w
                ocv = b.ocv()
                a_volt = ocv - b.v_rc
                ctx.used(b.ocv_map, b.soc_pct())
                disc = max(0.0, a_volt * a_volt - 4.0 * b.r0 * p_w)
                current = (a_volt - math.sqrt(disc)) / (2.0 * b.r0)
                a_volt_rc = b.v_rc  # the RC pair's voltage the current met over the step
                if b.r1 > 0 and b.tau > 0:
                    b.v_rc = (b.v_rc + dt * current * b.r1 / b.tau) / (1.0 + dt / b.tau)
                # the SOC counts charge (A·h); only a share of the charging
                # current is stored
                eta = b.eta_charge if current < 0 else 1.0
                soc = b.soc - eta * current * dt / (3600.0 * b.q_ah)
                b.soc = max(0.0, min(1.0, soc))
                residual_w += (b.soc - soc) * b.q_ah * 3600.0 * ocv / (eta * dt)
                if current >= 0:
                    b.energy_out_wh += p_w * dt / 3600.0
                else:
                    b.energy_in_wh += -p_w * dt / 3600.0
                # its resistances' loss: R0 and, with an RC pair, the voltage
                # across it (over the step: the voltage the current met)
                b.loss_wh += (current * current * b.r0 + current * a_volt_rc) * dt / 3600.0
                if current < 0:  # charge not stored
                    b.loss_wh += (1.0 - eta) * ocv * -current * dt / 3600.0
                b.chem_w = eta * ocv * current  # the energy the cells give up (+) or store (−)
                b.current, b.power_w = current, p_w
                b.p2_j += p_w * p_w * dt  # (for its RMS power)
                if p_w < b.p_low_w:
                    b.p_low_w = p_w
                if p_w > b.p_peak_w:
                    b.p_peak_w = p_w
                if current > b.i_peak_a:
                    b.i_peak_a = current
                # the terminal voltage at the step's end: its current on the
                # state it left (read without the Error check, as at the
                # start: the next step's read stops the run, with its time)
                b.v_term = (interp1(b.ocv_map.pts, b.soc_pct(), b.ocv_map.linear[0])
                            - b.v_rc - current * b.r0)
                cp = b.cells
                if cp is not None:  # its BMS's view (MOD-08)
                    cp.track(current, dt, eta, b.q_ah)
                    if cp.cells:
                        b.v_term += cp.weak_shift(b.soc)
                        cp.v_cell = lo, hi = cp.cell_voltages(b.soc, current, b.v_rc)
                        if lo < cp.v_cell_low:
                            cp.v_cell_low = lo
                        if hi > cp.v_cell_high:
                            cp.v_cell_high = hi
                    if cp.bound_dis and p_w > 0 and p_w >= b.deliver_w * (1.0 - 1e-3):
                        cp.limit_s[f"discharge {cp.bound_dis}"] = (
                            cp.limit_s.get(f"discharge {cp.bound_dis}", 0.0) + dt)
                    elif cp.bound_ch and p_w < 0 and -p_w >= b.absorb_w * (1.0 - 1e-3):
                        cp.limit_s[f"charge {cp.bound_ch}"] = (
                            cp.limit_s.get(f"charge {cp.bound_ch}", 0.0) + dt)
                ctx.bus_voltage[bus.id] = b.v_term
                b.v_peak = max(b.v_peak, b.v_term)
                b.v_low = min(b.v_low, b.v_term)
                b.p_sq_ws += p_w * p_w * dt
                b.t_on += dt
                if b.check is not None:
                    # held at the cap (the motors' torque search stops a hair
                    # below it), or over a limit that is only checked
                    held = ((b.capped and p_w >= b.p_cap_w * (1.0 - 1e-6)) if b.check.enforced
                            else p_w > b.check.limit_w > 0)
                    b.check.add(t, t + dt, p_w, b.v_term, held)
                if b.rule_avg is not None:
                    b.rule_avg.add(t, t + dt, p_w)
            elif bus.vsource:
                vs_p = ctx.params(bus.vsource)
                ctx.bus_voltage[bus.id] = float(vs_p.get("voltage_V", 400))
                ctx.vsource_energy_wh[bus.vsource] += load_w * dt / 3600.0
                ctx.vsource_w[bus.vsource] = load_w
                rt.publish(bus.vsource, "sig_power", load_w / 1000.0)
                rt.publish(bus.vsource, "sig_voltage", ctx.bus_voltage[bus.id])
            elif bus.fuelcell:
                fc = ctx.fuelcells[bus.fuelcell]
                tank = ctx.tanks.get(model.h2_tank) if model.h2_tank else None
                deliver = ctx.source_window.get(bus.id, (0.0, 0.0))[0]
                p_req = max(0.0, min(deliver, load_w))
                residual_w = load_w - p_req
                lo_i, hi_i = 0.0, fc.i_max
                # (read unchecked: the handshake read the curve at i_max)
                for _ in range(40):
                    mid = 0.5 * (lo_i + hi_i)
                    if interp1(fc.pol.pts, mid, fc.pol.linear[0]) * mid < p_req:
                        lo_i = mid
                    else:
                        hi_i = mid
                current = 0.5 * (lo_i + hi_i)
                volt = fc.pol.at(current)
                ctx.used(fc.pol, current)
                fc.current, fc.voltage, fc.power_w = current, volt, p_req
                fc.h2_kgh = p_req / 1000.0 * fc.h2_g_per_kwh / 1000.0
                fc.energy_wh += p_req * dt / 3600.0
                if tank is not None:
                    tank.mass_kg = max(0.0, tank.mass_kg - fc.h2_kgh / 3600.0 * dt)
                ctx.bus_voltage[bus.id] = volt
            elif bus.dcdc_out and bus.id not in ctx.bus_tree:  # fed through a DC-DC
                d_id = bus.dcdc_out[0]
                out = max(0.0, load_w)  # one way: it cannot take power back
                residual_w = load_w - out
                dcdc_draw[d_id] = out / ctx.dcdc_eta(d_id)
                ctx.dcdc_flows[d_id] = (dcdc_draw[d_id], out)
                ctx.bus_voltage[bus.id] = float(ctx.params(d_id).get("output_voltage_V", 400))
            else:
                if load_w > 1.0:
                    rt.warn_once(f"nosrc:{bus.id}",
                                 "An electrical bus has load but no source — demand is unmet.")
                residual_w = load_w
                ctx.bus_voltage[bus.id] = 0.0
            if abs(residual_w) > 1e-6 * max(1.0, gross_w):
                rt.warn_once(f"residual:{bus.id}",
                             f"Energy balance broken at t = {t:g} s: {residual_w / 1000.0:.2f} kW "
                             f"on an electrical bus was not covered by its source — a last-resort "
                             f"clamp fired, so energy results are not reliable.")
            ctx.residual_wh += abs(residual_w) * dt / 3600.0
            ctx.throughput_wh += gross_w * dt / 3600.0
        if ctx.rare_flows:
            ctx.book_electrical(dt)
        book = ctx.book
        book.time_s += dt
        book.n += 1
        return StepResult()


def build_slaves(ctx: RunContext) -> list[Slave]:
    """The wholesale-wrapped slave set in the canonical solve order."""
    return [
        ControlSlave(ctx),
        GearSlave(ctx),
        SourceLimitSlave(ctx),
        DriverSlave(ctx),
        MechanicalSlave(ctx),
        ElectricalSlave(ctx),
    ]
