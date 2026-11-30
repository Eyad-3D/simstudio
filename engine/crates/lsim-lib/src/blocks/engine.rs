//! Combustion engine, fuel tank, hydrogen tank, fuel cell stack.
//!
//! Fuel flows through fuel ports (`e`, the heating value, × mass flow), so
//! an engine's or a stack's books see the chemical power it burns: stored
//! fuel energy in the tank, fuel power in, shaft or electrical power out,
//! the rest lost. Without a tank the importer gives the engine an
//! inexhaustible supply at the default heating value (today's "running on
//! infinite fuel").

use super::*;
use crate::table::{Outside, Table1, Table2, UnitCarriers, table_param};
use lsim_ir::{EnergyDecl, ParamValue};

const ENG: &str = "engine.combustion";
const RPM: f64 = std::f64::consts::PI / 30.0;
/// hydrogen's lower heating value, J/kg (today's H2_LHV_J_PER_KG)
pub const H2_LHV: f64 = 119.96e6;
/// petrol's lower heating value, J/kg (today's FUEL_LHV_MJ)
pub const FUEL_LHV: f64 = 42.9e6;
/// the rev limiter's band above the rev limit, as a share of it (the
/// backend's over-speed check does not count it: `ENGINE_REV_BAND`)
pub const REV_BAND: f64 = 1e-3;
/// the throttle above which the Engine fires with it: a Driver's command that
/// lifts is clamped at exactly 0, so `throttle > 0` would touch its threshold
/// and stay as it was (no sign change for root finding, and at the clamp's own
/// event the command, located a hair early, still reads above 0): the engine
/// kept firing at zero torque off its fuel map instead of cutting its fuel.
/// Above this, a crossing; a throttle below it counts as none.
pub const THR_ON: f64 = 1e-9;

/// The engine's configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineConfig {
    /// full-load torque, N·m, by speed, rad/s (scaled)
    pub full_load: Table1,
    /// drag torque while not fired, N·m, by speed, rad/s (scaled)
    pub drag: Table1,
    /// fuel flow, kg/s, by speed (rad/s, outer) and torque (N·m)
    pub fuel_map: Table2,
    /// Engine Scale (today's MOD-47 factor)
    pub scale: f64,
    /// the Throttle input is wired (else 0)
    pub throttle_wired: bool,
    /// the Enable input is wired (else always on)
    pub enable_wired: bool,
    /// a Fuel Tank feeds it (it stops when the tank is empty)
    pub tank: bool,
    /// it sits behind a clutch, away from the wheels: its speed stays a
    /// state where rigid couplings leave a choice, so at a gear change it
    /// keeps its speed and the clutch slips (else it follows the wheels'
    /// speeds like the other driveline parts, see
    /// [`crate::rotational::driveline_speed`])
    pub behind_clutch: bool,
}

impl EngineConfig {
    /// From today's merged parameters and the per-table axis settings.
    pub fn from_params(
        p: &serde_json::Map<String, serde_json::Value>,
        outside: &dyn Fn(&str, usize) -> Outside,
        throttle_wired: bool,
        enable_wired: bool,
        tank: bool,
    ) -> Result<Self, String> {
        let k = {
            let v = catalog::get(p, "engine_scale_pct", 100.0);
            if v > 0.0 { (v / 100.0).max(0.01) } else { 1.0 }
        };
        let fl = Table1::from_json(
            p.get("full_load_torque").ok_or("no full_load_torque")?,
            outside("full_load_torque", 0),
        )?;
        let drag = Table1::from_json(
            p.get("drag_torque").ok_or("no drag_torque")?,
            outside("drag_torque", 0),
        )?;
        let fuel = Table2::from_json(
            p.get("fuel_map").ok_or("no fuel_map")?,
            outside("fuel_map", 0),
            outside("fuel_map", 1),
        )?;
        Ok(EngineConfig {
            full_load: fl.scaled(RPM, k),
            drag: drag.scaled(RPM, k),
            fuel_map: fuel.scaled(RPM, k, k / 3600.0),
            scale: k,
            throttle_wired,
            enable_wired,
            tank,
            behind_clutch: false,
        })
    }
}

impl EngineConfig {
    /// The runtime data a part of this configuration takes: its maps (SI,
    /// scaled), the Engine Scale and the full-load curve's first and last
    /// speeds.
    pub fn values(&self) -> Result<Vec<(String, ParamValue)>, String> {
        let (n0, n1) = self.full_load.range();
        Ok(vec![
            // the maps are read at a speed held to the full-load curve's
            // range and at torques of 0 or more: padded past those edges
            // where their data reach them, so the run loop's watch of an
            // edge never rests on it (a map whose data stop short is
            // watched there, as today's engine reads it)
            (
                "full_load_torque".into(),
                ParamValue::Table(self.full_load.padded(Some(n0), Some(n1)).data("rad/s")?),
            ),
            (
                "drag_torque".into(),
                ParamValue::Table(self.drag.padded(Some(0.0), None).data("rad/s")?),
            ),
            (
                "fuel_map".into(),
                ParamValue::Table(
                    self.fuel_map
                        .padded((Some(n0), Some(n1)), (Some(0.0), None))
                        .grid_data(["rad/s", "N.m"])?,
                ),
            ),
            ("k_scale".into(), ParamValue::Real(c(self.scale))),
            (
                "n_first".into(),
                ParamValue::Real(c(self.full_load.x.first().copied().unwrap_or(0.0))),
            ),
            ("n_last".into(), ParamValue::Real(c(self.full_load.x.last().copied().unwrap_or(0.0)))),
        ])
    }

    fn is_default_structure(&self) -> bool {
        let d = EngineConfig::default();
        (self.throttle_wired, self.enable_wired, self.tank, self.behind_clutch)
            == (d.throttle_wired, d.enable_wired, d.tank, d.behind_clutch)
    }
}

impl Default for EngineConfig {
    fn default() -> Self {
        let p = catalog::merged(ENG, &serde_json::Map::new());
        EngineConfig::from_params(
            &p,
            &|key, axis| catalog::axis_outside(ENG, key, axis),
            true,
            false,
            true,
        )
        .expect("default maps")
    }
}

/// engine.combustion: today's rules exactly (`engine_torque`): fired, it
/// gives throttle × full-load torque (the idle governor adds torque below
/// idle), burning the fuel map at that torque; at zero throttle below the
/// re-entry speed the governor holds idle, trimming the fuel down to the
/// drag torque along a Willans line; not fired (switched off, out of fuel,
/// in overrun fuel cut-off, above the rev limit) it drags and burns
/// nothing. Below the full-load curve's first speed it uses that point
/// (the start-up rule). Its rev limiter, as the E-Motor's taper but above
/// the limit: over a band of [`REV_BAND`] of the rev limit above it, firing
/// with throttle, it fires a share of the time that falls from 1 to 0 with
/// the speed, its torque and fuel in proportion; so it settles inside the
/// band where its torque holds the load. Today's engine fires and cuts step
/// by step there, its speed a saw-tooth just above the limit (6 1/min
/// wide at a 1 ms step): this is its average.
pub fn engine(cfg: &EngineConfig) -> ComponentDef {
    let id = ENG;
    let mut uc = UnitCarriers::default();
    uc.of("rad/s");
    uc.of("N.m");
    uc.of("kg/s");
    let mut params = cps(id, &["idle_speed_rpm", "fuel_cut_reentry_rpm", "inertia_kgm2"]);
    for (name, value) in EngineConfig::default().values().expect("the default maps") {
        let (unit, doc) = match name.as_str() {
            "full_load_torque" => ("N.m", "full-load torque by speed"),
            "drag_torque" => ("N.m", "drag torque while not fired, by speed"),
            "fuel_map" => ("kg/s", "fuel flow by speed and torque"),
            "k_scale" => ("1", "Engine Scale (torque, fuel and inertia grow with it)"),
            "n_first" => ("rad/s", "the full-load curve's first speed"),
            _ => ("rad/s", "the full-load curve's last speed (the rev limit)"),
        };
        params.push(match value {
            ParamValue::Table(t) => table_param(&name, unit, t, doc),
            ParamValue::Real(Expr::Const(v)) => p(&name, unit, v, doc),
            _ => unreachable!("tables and numbers"),
        });
    }
    params.push(p("w0", "rad/s", 0.0, "its speed at the start"));
    params.push(p("w_slow", "rad/s", 0.1, "below this speed the drag fades with the speed"));
    params.push(pe(
        "J",
        "kg.m2",
        n("inertia_kgm2") * n("k_scale"),
        "inertia, as the Engine Scale makes it",
    ));
    params.push(pe(
        "idle",
        "rad/s",
        max(n("idle_speed_rpm"), c(RPM) * n("unit_rad_s")),
        "idle speed, at least 1 1/min",
    ));
    let mut ports = vec![
        phys(id, "shaft", "Flange"),
        lsim_ir::component::build::port("fuel", "FuelPort", "its fuel line (the Fuel Tank)"),
    ];
    if cfg.throttle_wired {
        ports.push(inp(id, "sig_throttle_in"));
    }
    if cfg.enable_wired {
        ports.push(inp(id, "sig_on_in"));
    }
    if cfg.tank {
        ports.push(input("fuel_mass", "kg", "the fuel left in its tank"));
    }
    for q in
        ["sig_speed", "sig_torque", "sig_fuel_rate", "sig_power", "sig_fuel_power", "sig_losses"]
    {
        ports.push(out(id, q));
    }
    let mut w = crate::rotational::driveline_speed("w", "w0", "speed");
    w.fixed = cfg.behind_clutch;
    let mut vars = vec![
        w,
        var("wa", "rad/s", "speed magnitude"),
        var("thr", "1", "throttle, 0-1"),
        var("on", "1", "1 while switched on and fuelled"),
        var("n_map", "rad/s", "the speed the maps are read at"),
        var("gov", "1", "the idle governor's demand"),
        var("t_full", "N.m", "full-load torque"),
        var("t_drag", "N.m", "drag torque"),
        var("t_b1", "N.m", "torque, fired with throttle"),
        var("t_b2", "N.m", "torque at idle"),
        var("fired_thr", "1", "fired with throttle"),
        var("fired_idle", "1", "fired by the idle governor"),
        var("T", "N.m", "shaft torque"),
        var("fuel_rate", "kg/s", "fuel flow"),
        state("fuel_used", "kg", 0.0, "fuel used"),
        state("work_fired", "J", 0.0, "work given while fired"),
        var("lim", "1", "in the rev limiter's band, the share of the time it fires"),
    ];
    for v in vars.iter_mut().skip(14).take(2) {
        v.nominal = Some(1.0);
    }
    let thr = if cfg.throttle_wired { clamp(n("sig_throttle_in"), c(0.0), c(1.0)) } else { c(0.0) };
    let mut on = if cfg.enable_wired { ge(n("sig_on_in"), c(0.5)) } else { ge(c(1.0), c(0.0)) };
    if cfg.tank {
        on = and(on, gt(n("fuel_mass"), c(0.0)));
    }
    let below_top = le(n("wa"), n("n_last") + c(1e-9 * RPM) * n("unit_rad_s"));
    let fm = |t: Expr| lsim_ir::expr::table("fuel_map", vec![n("n_map"), t]);
    let fuel_thr = fm(n("t_b1"));
    // (read where its branch uses it: at no negative torque)
    let fuel_b2 = fm(max(n("t_b2"), c(0.0) * n("unit_N_m")));
    let fuel_0 = fm(c(0.0) * n("unit_N_m"));
    let t_full = lsim_ir::expr::table("full_load_torque", vec![n("n_map")]);
    let t_drag = lsim_ir::expr::table("drag_torque", vec![n("wa")]);
    // against the motion, fading below 0.1 rad/s (see the E-Motor)
    let drag = -(n("t_drag") * noev(n("w") / max(noev(abs(n("w"))), n("w_slow"))));
    let eqs = vec![
        eq(n("w"), n("shaft.w"), "it turns with the shaft"),
        eq(n("J") * der("w"), n("T") + n("shaft.tau"), "its inertia"),
        eq(n("wa"), noev(abs(n("w"))), "speed magnitude (its kink at 0 needs no event)"),
        eq(n("thr"), thr, "throttle"),
        eq(n("on"), ite(on, c(1.0), c(0.0)), "switched on and fuelled"),
        eq(
            n("n_map"),
            clamp(n("wa"), n("n_first"), n("n_last")),
            "the maps are read between the full-load curve's first and last speed",
        ),
        eq(n("gov"), (n("idle") - n("wa")) / (c(0.25) * n("idle")), "the idle governor's demand"),
        eq(n("t_full"), t_full, "full-load torque"),
        eq(n("t_drag"), t_drag, "drag torque"),
        eq(
            n("t_b1"),
            max(n("thr"), min(c(1.0), n("gov"))) * n("t_full"),
            "fired: throttle (or the governor) × full load",
        ),
        eq(
            n("t_b2"),
            max(-n("t_drag"), min(n("t_full"), n("gov") * n("t_full"))),
            "at zero throttle the governor holds idle",
        ),
        eq(
            n("fired_thr"),
            ite(
                and(gt(n("on"), c(0.5)), and(below_top.clone(), gt(n("thr"), c(THR_ON)))),
                c(1.0),
                c(0.0),
            ),
            "fired with throttle",
        ),
        eq(
            n("fired_idle"),
            ite(
                and(
                    gt(n("on"), c(0.5)),
                    and(
                        below_top.clone(),
                        and(le(n("thr"), c(THR_ON)), le(n("wa"), n("fuel_cut_reentry_rpm"))),
                    ),
                ),
                c(1.0),
                c(0.0),
            ),
            "fired by the governor below the re-entry speed (above it: fuel cut)",
        ),
        // the rev limiter's band, a continuous switch (no event: its
        // relations are under noEvent; 0 wherever it fires and below a
        // band's width under the limit, so that away from the band the
        // torque and the fuel are as before, to the bit). Not fired with
        // throttle (the mode as it is held) within a band's width under
        // the limit, its share is 1, its torque the fired one: coming back
        // below the limit, until the event that fires it again is located.
        // With the limit's relation read as it stands there, the share
        // fell to 0 as a step crossed the limit, the torque to the drag,
        // before the mode moved, and no step across the limit passed its
        // error test (the steps shrank to a few ulps, without end).
        eq(
            n("lim"),
            ite(
                noev(and(
                    and(gt(n("on"), c(0.5)), gt(n("thr"), c(THR_ON))),
                    and(lt(n("fired_thr"), c(0.5)), gt(n("wa"), n("n_last") * c(1.0 - REV_BAND))),
                )),
                noev(clamp(
                    (n("n_last") * c(1.0 + REV_BAND) - n("wa")) / (n("n_last") * c(REV_BAND)),
                    c(0.0),
                    c(1.0),
                )),
                c(0.0),
            ),
            "in the rev limiter's band, firing with throttle: the share of the time it fires",
        ),
        eq(
            n("T"),
            ite(
                gt(n("fired_thr"), c(0.5)),
                n("t_b1"),
                ite(
                    gt(n("fired_idle"), c(0.5)),
                    n("t_b2"),
                    ite(
                        noev(gt(n("lim"), c(0.0))),
                        drag.clone() + n("lim") * (n("t_b1") - drag.clone()),
                        drag,
                    ),
                ),
            ),
            "fired, its torque; not fired, its drag against the motion (in the rev limiter's \
             band, the share it fires of its torque)",
        ),
        eq(
            n("fuel_rate"),
            ite(
                gt(n("fired_thr"), c(0.5)),
                fuel_thr.clone(),
                ite(
                    gt(n("fired_idle"), c(0.5)),
                    ite(
                        ge(n("t_b2"), c(0.0)),
                        fuel_b2,
                        fuel_0 * (c(1.0) + n("t_b2") / max(n("t_drag"), c(1e-12) * n("unit_N_m"))),
                    ),
                    // the fuel map is read only in the band (an Error axis stops
                    // a run only where its read is used: lsim-solve `table_when`)
                    ite(noev(gt(n("lim"), c(0.0))), n("lim") * fuel_thr, c(0.0) * n("unit_kg_s")),
                ),
            ),
            "the fuel map at its torque; trimmed along a Willans line below zero torque; none \
             unfired (in the rev limiter's band, the share it fires)",
        ),
        eq(n("fuel.m_flow"), n("fuel_rate"), "it draws its fuel from the tank"),
        eq(der("fuel_used"), n("fuel_rate"), "fuel used"),
        eq(
            der("work_fired"),
            ite(
                gt(n("fuel_rate"), c(0.0)),
                max(
                    ite(noev(gt(n("lim"), c(0.0))), n("lim") * n("t_b1"), n("T")) * n("w"),
                    c(0.0) * n("unit_N_m") * n("unit_rad_s"),
                ),
                c(0.0) * n("unit_N_m") * n("unit_rad_s"),
            ),
            "the work its fuel gave",
        ),
        eq(n("sig_speed"), n("wa"), "engine speed"),
        eq(n("sig_torque"), n("T"), "engine torque"),
        eq(n("sig_fuel_rate"), n("fuel_rate"), "fuel rate"),
        eq(n("sig_power"), n("T") * n("w"), "mechanical power"),
        eq(n("sig_fuel_power"), n("fuel_rate") * n("fuel.e"), "fuel power"),
        eq(n("sig_losses"), n("fuel_rate") * n("fuel.e") - n("T") * n("w"), "losses"),
    ];
    let mut all = uc.into_params();
    all.extend(params);
    let fp = [
        cfg.throttle_wired as u8 as f64,
        cfg.enable_wired as u8 as f64,
        cfg.tank as u8 as f64,
        cfg.behind_clutch as u8 as f64,
    ];
    ComponentDef {
        name: variant("Blocks.CombustionEngine", cfg.is_default_structure(), fp),
        doc: doc(id),
        ports,
        params: all,
        vars,
        equations: eqs,
        energy: EnergyDecl {
            stored: Some(c(0.5) * n("J") * n("w") * n("w")),
            loss: Some(n("fuel.e") * n("fuel.m_flow") - n("T") * n("w")),
        },
        ..Default::default()
    }
}

/// fuel.tank and fuel.h2_tank: a mass of fuel with its heating value.
pub fn tank(hydrogen: bool) -> ComponentDef {
    let id = if hydrogen { "fuel.h2_tank" } else { "fuel.tank" };
    let mut params = cps(id, &["capacity_kg", "initial_fill_pct"]);
    if hydrogen {
        params.push(p("lhv_MJ_per_kg", "J/kg", H2_LHV, "hydrogen's lower heating value"));
    } else {
        params.extend(cps(id, &["density_kg_per_l", "co2_kg_per_kg", "lhv_MJ_per_kg"]));
    }
    params.push(pe(
        "cap",
        "kg",
        max(n("capacity_kg"), c(1e-3) * n("unit_kg")),
        "capacity, at least 1 g",
    ));
    params.insert(0, p("unit_kg", "kg", 1.0, "unit carrier"));
    let mut m = state("m", "kg", 0.0, "fuel mass");
    m.start = Some(n("cap") * clamp(n("initial_fill_pct"), c(0.0), c(1.0)));
    m.nominal = Some(1.0);
    ComponentDef {
        name: if hydrogen { "Blocks.H2Tank".into() } else { "Blocks.FuelTank".into() },
        doc: doc(id),
        ports: vec![
            lsim_ir::component::build::port(
                "fuel",
                "FuelPort",
                "where its engines or fuel cells draw",
            ),
            out(id, "sig_level"),
            out(id, "sig_mass"),
        ],
        params,
        vars: vec![m],
        equations: vec![
            eq(n("fuel.e"), n("lhv_MJ_per_kg"), "its fuel's heating value"),
            eq(der("m"), n("fuel.m_flow"), "its mass falls by what is drawn"),
            eq(n("sig_level"), n("m") / n("cap"), "fill level"),
            eq(n("sig_mass"), n("m"), "fuel mass"),
        ],
        energy: EnergyDecl { stored: Some(n("m") * n("lhv_MJ_per_kg")), loss: None },
        ..Default::default()
    }
}

/// An inexhaustible fuel supply (an engine or stack without a tank).
pub fn supply() -> ComponentDef {
    ComponentDef {
        name: "Blocks.FuelSupply".into(),
        doc: "An inexhaustible fuel supply at a heating value (an engine or a fuel cell \
              without a tank: today's \"running on infinite fuel\")."
            .into(),
        ports: vec![lsim_ir::component::build::port("fuel", "FuelPort", "the fuel line")],
        params: vec![p("LHV", "J/kg", FUEL_LHV, "the fuel's heating value")],
        equations: vec![eq(n("fuel.e"), n("LHV"), "its heating value")],
        ..Default::default()
    }
}

/// The fuel cell's configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct FuelCellConfig {
    /// stack voltage, V, by current, A
    pub polarization: Table1,
    /// a Hydrogen Tank feeds it (it stops when empty)
    pub tank: bool,
}

impl Default for FuelCellConfig {
    fn default() -> Self {
        let p = &catalog::param("fuelcell.stack", "polarization").expect("polarization")["default"];
        FuelCellConfig {
            polarization: Table1::from_json(
                p,
                catalog::axis_outside("fuelcell.stack", "polarization", 0),
            )
            .expect("default table"),
            tank: true,
        }
    }
}

impl FuelCellConfig {
    /// The runtime data a part of this configuration takes: its
    /// polarization curve and the stack voltage at no current (the start
    /// guess).
    pub fn values(&self) -> Result<Vec<(String, ParamValue)>, String> {
        Ok(vec![
            ("polarization".into(), ParamValue::Table(self.polarization.data("A")?)),
            ("v_open".into(), ParamValue::Real(c(self.polarization.eval(0.0)))),
        ])
    }
}

/// fuelcell.stack: a voltage source following its polarization curve at
/// the current its bus takes (today finds that current by bisection on
/// V(I)·I = the bus load: the circuit does it here), up to its maximum
/// current (the bus manager holds its motors to it); hydrogen use in
/// proportion to the electrical energy.
pub fn fuel_cell(cfg: &FuelCellConfig) -> ComponentDef {
    let id = "fuelcell.stack";
    let mut uc = UnitCarriers::default();
    let pol = lsim_ir::expr::table("polarization", vec![n("I")]);
    let pol_max = lsim_ir::expr::table("polarization", vec![n("i_max")]);
    let defaults = FuelCellConfig::default();
    let mut params = cps(id, &["max_current_A", "h2_per_kwh_g"]);
    params.push(table_param(
        "polarization",
        "V",
        defaults.polarization.data("A").expect("the default curve"),
        "stack voltage by current",
    ));
    params.push(p("v_open", "V", defaults.polarization.eval(0.0), "stack voltage at no current"));
    params.push(pe(
        "i_max",
        "A",
        max(n("max_current_A"), c(1.0) * n("unit_A")),
        "maximum current, at least 1 A",
    ));
    let mut ports = vec![
        phys(id, "pos", "Pin"),
        phys(id, "neg", "Pin"),
        lsim_ir::component::build::port("h2", "FuelPort", "its hydrogen line (the Hydrogen Tank)"),
    ];
    if cfg.tank {
        ports.push(input("h2_mass", "kg", "the hydrogen left in its tank"));
    }
    for q in ["sig_voltage", "sig_current", "sig_power", "sig_h2_rate", "sig_losses"] {
        ports.push(out(id, q));
    }
    ports.push(output("p_deliver", "W", "the most power it gives now (its window)"));
    let alive = if cfg.tank { gt(n("h2_mass"), c(0.0)) } else { ge(c(1.0), c(0.0)) };
    uc.of("A");
    uc.of("V");
    let mut all = uc.into_params();
    all.extend(params);
    ComponentDef {
        name: variant("Blocks.FuelCell", cfg.tank == defaults.tank, [cfg.tank as u8 as f64]),
        doc: doc(id),
        ports,
        params: all,
        vars: vec![
            guess("v", "V", n("v_open"), "stack voltage"),
            var("I", "A", "stack current"),
            var("P", "W", "electrical power"),
        ],
        equations: vec![
            eq(n("v"), n("pos.v") - n("neg.v"), "stack voltage"),
            eq(c(0.0), n("pos.i") + n("neg.i"), "the current out of pos returns at neg"),
            eq(n("I"), -n("pos.i"), "the current it gives"),
            eq(n("v"), pol, "the polarization curve at that current"),
            eq(n("P"), n("v") * n("I"), "electrical power"),
            eq(
                n("h2.m_flow"),
                max(n("P"), c(0.0) * n("unit_V") * n("unit_A")) * n("h2_per_kwh_g"),
                "hydrogen in proportion to the energy it gives",
            ),
            eq(n("sig_voltage"), n("v"), "stack voltage"),
            eq(n("sig_current"), n("I"), "stack current"),
            eq(n("sig_power"), n("P"), "electrical power"),
            eq(n("sig_h2_rate"), n("h2.m_flow"), "hydrogen consumption"),
            eq(n("sig_losses"), n("h2.e") * n("h2.m_flow") - n("P"), "losses"),
            eq(
                n("p_deliver"),
                ite(alive, pol_max * n("i_max"), c(0.0) * n("unit_V") * n("unit_A")),
                "its most power: the curve at its maximum current",
            ),
        ],
        energy: EnergyDecl { stored: None, loss: Some(n("h2.e") * n("h2.m_flow") - n("P")) },
        ..Default::default()
    }
}

/// The engine group in its default configuration.
pub fn defaults() -> Vec<ComponentDef> {
    vec![
        engine(&EngineConfig::default()),
        tank(false),
        tank(true),
        supply(),
        fuel_cell(&FuelCellConfig::default()),
    ]
}
