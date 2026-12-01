//! The vehicle: body, wheels, driver and ambient air.
//!
//! **Vehicle body** (vehicle.body): mass, road load (drag and the wheels'
//! rolling resistance, or coefficients A/B/C), grade, load transfer and
//! downforce, as today, with three corrections today's 10 ms step could
//! not make:
//!
//! * rolling resistance (and coefficient A) is Coulomb friction with
//!   stiction: a coasting car stops, at the exact time, and stays stopped
//!   (today's fades out below 0.3 m/s, so a coasting car never stops);
//! * load transfer uses the acceleration now, not the last step's;
//! * the car may roll backwards (today's speed is held at 0 or above);
//!   drag and the linear coefficient act against the motion.
//!
//! Gravity is today's 9.81 m/s², the reference air density for C today's
//! 1.2041 kg/m³ (20 °C, 101.325 kPa).
//!
//! **Wheel** (propulsion.wheel): today's slip tyre: force = normal load ×
//! clamp(slip stiffness × slip, ±μ), slip = (ω·r − v)/max(|v|, 0.5 m/s),
//! μ with its load sensitivity; normal load = its share of the weight
//! normal to the road plus its part of its axle's load transfer and
//! downforce, never below 0. Its rolling resistance (c_rr × normal load)
//! is handed to the body's friction. Its force is bounded (at most μ ×
//! normal load), so it passes no impulse: at a gear shift the gears'
//! rigid engagement moves the wheel's speed, and its slip then relaxes
//! through its own law, inside its grip or sliding at it, passing the
//! momentum on to the vehicle over the time that takes, its loss its own
//! slip loss (today's engine relaxes the slip of a tyre that gripped
//! before the shift at once).
//!
//! **Driver** (driver.driver): today's PI speed controller and its
//! recuperation blending, in continuous time, with the anti-windup of
//! Modelica's `LimPID`: back-calculation, which needs no mode. While the
//! command is held at a limit, its excess pulls the integral back,
//! der(I) = err + (cmd − cmd_u)/(ki·Tt), with the tracking time Tt =
//! Ni·Ti and Ti = kp/ki, so ki·Tt = Ni·kp (Ni = 0.9, `LimPID`'s default;
//! without a P Gain, Ti is taken as 1 ms). Inside the limits that is
//! today's equation, der(I) = err. Today's engine freezes the integral
//! instead while the command pushes against its limit (conditional
//! integration). In continuous time that freeze is a mode, and a car held
//! at full throttle that fell behind and catches up slides along the
//! mode's boundary (its command at 1, the mode switching at every
//! instant: Filippov sliding), which the run loop stopped as an event
//! storm.
//!
//! **In a lap case's model** (`lap` below: fast mode's inverse model, at
//! one instant of the lap at a time) the body also takes the Race Track's
//! curvature κ and grade: its lateral acceleration v²·κ moves load from the
//! inner to the outer wheels of each axle (today's lateral_load_shift: the
//! cornering moment m·|a_y|·h shared by the axles as the static weight is,
//! over each axle's track width, between each axle's wheel pairs), and the
//! share of the tyres' grip the corner leaves for driving and braking is
//! today's friction ellipse on the whole car: (1 − u^n)^(1/n), u = m·|a_y|
//! over the wheels' lateral grip Σ μ_y·N, n their mean ellipse exponent
//! (a constant of the build). Each wheel's longitudinal grip is that share
//! of μ·N. A wheel pair's outer wheel takes what its inner one gives (its
//! own load before the corner at most, as today for a symmetric pair).
//!
//! **In fast mode's inverse model** (`prescribed` / `inverse` below) the
//! vehicle's speed follows the drive cycle exactly: the driver keeps only
//! its pedal map, its pedal command an input the inverse model solves for
//! (`limit`ed to full brake … full throttle, so fast mode flags a cycle the
//! car cannot follow), the body's rolling resistance acts against the
//! prescribed motion (nothing to stick: at rest with nothing pushing it
//! holds nothing), and the brakes act against forward rotation (the
//! cycles drive forwards; a wheel's slip makes it turn back a little at the
//! last moment of a stop, which must not turn its brake into a drive).
//! What the pedal drives keeps following it, beyond full throttle and full
//! brake too (motor.rs, driveline.rs), so the pedal command is determined
//! wherever the inverse model is solved, and the solve has one root: a
//! saturation there would leave the command free (the Jacobian singular)
//! or give Newton's method a second, unphysical root.

use super::*;
use lsim_ir::EnergyDecl;

/// today's gravity
pub const GRAVITY: f64 = 9.81;
/// air density at 20 °C and 101.325 kPa (today's AIR_DENSITY)
pub const AIR_DENSITY: f64 = 101.325e3 / (287.05 * 293.15);
/// slip regularisation speed, m/s (today's V_EPS)
pub const V_EPS: f64 = 0.5;

/// The body's configuration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyConfig {
    /// Road Load From is Coefficients A/B/C
    pub abc: bool,
    /// its wheels are on both axles (else on one: `single_front`)
    pub two_axles: bool,
    /// with one axle, it is the front one
    pub single_front: bool,
    /// the Road Grade input is wired
    pub grade_wired: bool,
    /// fast mode's inverse model: its speed is prescribed
    pub prescribed: bool,
    /// a lap case's model (with `prescribed`): the Race Track's curvature
    /// and grade, the lateral load transfer and the friction ellipse
    pub lap: bool,
    /// a lap case's friction-ellipse exponent: the wheels' mean (at least 1)
    pub n_ell: f64,
}

impl Default for BodyConfig {
    fn default() -> Self {
        BodyConfig {
            abc: false,
            two_axles: true,
            single_front: true,
            grade_wired: false,
            prescribed: false,
            lap: false,
            n_ell: 2.0,
        }
    }
}

const BODY: &str = "vehicle.body";

/// The vehicle body.
pub fn body(cfg: BodyConfig) -> ComponentDef {
    let id = BODY;
    let mut params = cps(
        id,
        &[
            "mass_kg",
            "cd",
            "frontal_area_m2",
            "road_load_a_N",
            "road_load_b_N_per_kmh",
            "road_load_c_N_per_kmh2",
            "initial_speed_kmh",
            "cg_height_m",
            "wheelbase_m",
            "downforce_cza_m2",
            "aero_balance_front_pct",
            "track_front_m",
            "track_rear_m",
        ],
    );
    params.extend([
        p("share_front", "1", 0.5, "the front wheels' share of the weight (from the Wheels)"),
        p("share_rear", "1", 0.5, "the rear wheels' share of the weight (from the Wheels)"),
        p("g", "m/s2", GRAVITY, "gravity"),
        p("rho0", "kg/m3", AIR_DENSITY, "the air density coefficient C is taken at"),
        p(
            "eps",
            "N",
            1e-9,
            "how far the force must exceed the rolling resistance to start it moving",
        ),
        p("unit_kg", "kg", 1.0, "unit carrier"),
        p("unit_N", "N", 1.0, "unit carrier"),
        crate::rotational::s_small("m/s"),
        crate::rotational::s_jump("m/s"),
    ]);
    let mut ports =
        vec![lsim_ir::component::build::port("road", "TFlange", "where the wheels push it")];
    if cfg.grade_wired && !cfg.lap {
        ports.push(inp(id, "sig_grade_in"));
    }
    if cfg.lap {
        ports.extend([
            input("kappa", "1/m", "the Race Track's curvature here (a lap case)"),
            input("grade_lap", "1", "the Race Track's grade here (a lap case)"),
            input("lat_grip", "N", "the wheels' lateral grip: Σ μ_y × normal load"),
            output("dlat_front", "N", "the load each front wheel pair moves to its outer wheel"),
            output("dlat_rear", "N", "the load each rear wheel pair moves to its outer wheel"),
            output("left", "1", "the share of the tyres' grip the corner leaves"),
        ]);
        params.extend([
            p("k_front", "1", 1.0, "the front axle's wheel pairs (a lap case)"),
            p("k_rear", "1", 1.0, "the rear axle's wheel pairs (a lap case)"),
        ]);
    }
    ports.push(input("rho", "kg/m3", "the air density (from the Ambient)"));
    if !cfg.abc {
        ports.push(input("f_rr", "N", "the wheels' rolling resistance: Σ c_rr × normal load"));
    }
    for p in [
        "sig_speed",
        "sig_distance",
        "sig_load_front",
        "sig_load_rear",
        "sig_p_aero",
        "sig_p_roll",
        "sig_p_grade",
        "sig_p_accel",
    ] {
        ports.push(out(id, p));
    }
    ports.push(output("w_n", "N", "its weight normal to the road (for the wheels)"));
    ports.push(output("df_front", "N", "the load moved onto the front axle (for the wheels)"));
    ports.push(output("df_rear", "N", "the load moved onto the rear axle (for the wheels)"));
    let mut v = state("v", "m/s", 0.0, "speed along the road");
    v.start = Some(n("initial_speed_kmh"));
    // the rolling resistance's friction modes (it starts sliding: see
    // rotational::friction_mode_eqs); none where the speed is prescribed
    let mut friction_vars = crate::rotational::friction_mode_vars("initial_speed_kmh");
    friction_vars[0].doc = "1 while it stands still, held by its rolling resistance".into();
    if cfg.prescribed {
        friction_vars.clear();
    }
    let mut vars = vec![
        v,
        var("acc", "m/s2", "acceleration"),
        state("z", "m", 0.0, "height climbed"),
        state("dist", "m", 0.0, "distance driven"),
        var("grade", "1", "the road's rise over run"),
        var("sin_t", "1", "sine of the slope angle"),
        var("cos_t", "1", "cosine of the slope angle"),
        var("f_aero", "N", "air drag"),
        var("f_visc", "N", "the road load that grows with speed (coefficient B)"),
        var("f_rr_c", "N", "rolling resistance, as a friction force's magnitude"),
        var("f_fric", "N", "the rolling resistance acting now"),
        var("f_grade", "N", "the weight's pull along the road"),
        var("down", "N", "downforce"),
        var("dz", "N", "load moved from the front axle to the rear"),
    ];
    vars.extend(friction_vars);
    // v·|v| is smooth at 0: no event needed for |v|'s kink
    let speed_abs = noev(abs(n("v")));
    let (f_aero, f_visc, f_rr) = if cfg.abc {
        (
            n("road_load_c_N_per_kmh2") * n("v") * speed_abs.clone() * n("rho") / n("rho0"),
            n("road_load_b_N_per_kmh") * n("v") * n("cos_t"),
            n("road_load_a_N") * n("cos_t"),
        )
    } else {
        (
            c(0.5)
                * n("rho")
                * max(n("cd"), c(0.0))
                * max(n("frontal_area_m2"), c(0.0))
                * n("v")
                * speed_abs,
            c(0.0) * n("unit_N"),
            n("f_rr"),
        )
    };
    let grade = if cfg.lap {
        n("grade_lap")
    } else if cfg.grade_wired {
        n("sig_grade_in")
    } else {
        c(0.0)
    };
    // rolling resistance as a Coulomb friction with stiction: it holds the
    // vehicle at rest until the drive overcomes it, and stops it when it
    // comes to rest (the shared friction logic). With the speed prescribed
    // it acts against the motion, or against the acceleration that starts
    // one forwards from rest, and at rest otherwise it is 0 (the inverse
    // model solves for what pushes the car; at rest nothing need, and a
    // car coming to rest, its acceleration still negative at that instant,
    // does not start backwards)
    let friction = if cfg.prescribed {
        let dir = ite(
            gt(n("v"), c(0.0)),
            c(1.0),
            ite(lt(n("v"), c(0.0)), c(-1.0), ite(gt(n("acc"), c(0.0)), c(1.0), c(0.0))),
        );
        vec![eq(
            n("f_fric"),
            dir * n("f_rr_c"),
            "the rolling resistance against the prescribed motion",
        )]
    } else {
        crate::rotational::friction_mode_eqs("v", "acc", "f_fric", "f_rr_c", "unit_kg")
    };
    let mut eqs = vec![
        eq(n("road.v"), n("v"), "it moves with its wheels' contact"),
        eq(n("acc"), der("v"), "its acceleration"),
        eq(n("grade"), grade, "the road's grade"),
        eq(n("sin_t"), sin(atan(n("grade"))), "the slope angle's sine"),
        eq(n("cos_t"), cos(atan(n("grade"))), "the slope angle's cosine"),
        eq(n("f_aero"), f_aero, "air drag, against the motion"),
        eq(n("f_visc"), f_visc, "the road load growing with speed, against the motion"),
        eq(n("f_rr_c"), max(f_rr, c(0.0)), "rolling resistance's magnitude"),
        eq(n("f_grade"), n("mass_kg") * n("g") * n("sin_t"), "climbing"),
        eq(
            n("mass_kg") * n("acc"),
            n("road.f") - n("f_aero") - n("f_visc") - n("f_grade") - n("f_fric"),
            "m·a is the tyres' push less the road load",
        ),
        eq(der("z"), n("v") * n("sin_t"), "the height it climbs"),
        eq(der("dist"), n("v"), "the distance it drives"),
        eq(n("w_n"), n("mass_kg") * n("g") * n("cos_t"), "its weight normal to the road"),
        eq(
            n("down"),
            c(0.5) * n("rho") * n("downforce_cza_m2") * n("v") * n("v"),
            "downforce (negative: lift)",
        ),
        eq(
            n("dz"),
            ite(
                gt(n("wheelbase_m"), c(0.0)),
                n("mass_kg") * (n("acc") + n("g") * n("sin_t")) * n("cg_height_m")
                    / n("wheelbase_m"),
                c(0.0) * n("unit_N"),
            ),
            "load transfer m·(a + g·sin θ)·h/L, from the acceleration now",
        ),
        eq(n("sig_speed"), n("v"), "speed"),
        eq(n("sig_distance"), n("dist"), "distance"),
        eq(n("sig_p_aero"), n("f_aero") * n("v"), "air drag power"),
        eq(n("sig_p_roll"), (n("f_fric") + n("f_visc")) * n("v"), "rolling resistance power"),
        eq(n("sig_p_grade"), n("f_grade") * n("v"), "climbing power"),
        eq(n("sig_p_accel"), n("mass_kg") * n("acc") * n("v"), "acceleration power"),
    ];
    eqs.extend(friction);
    if cfg.lap {
        vars.extend([
            var("ay", "m/s2", "lateral acceleration v²·κ"),
            var("lat_use", "1", "the share of the lateral grip the corner takes"),
        ]);
        let ne = cfg.n_ell.max(1.0);
        let moment =
            n("mass_kg") * noev(abs(n("ay"))) * max(n("cg_height_m"), c(0.0) * n("cg_height_m"));
        let axle = |share: Expr, track: &str, k: &str| {
            ite(
                noev(and(gt(n(track), c(0.0) * n(track)), gt(n(k), c(0.5)))),
                share * moment.clone() / (n(track) * n(k)),
                c(0.0) * n("unit_N"),
            )
        };
        eqs.extend([
            eq(n("ay"), n("v") * n("v") * n("kappa"), "lateral acceleration v²·κ"),
            eq(
                n("lat_use"),
                n("mass_kg") * noev(abs(n("ay"))) / max(n("lat_grip"), c(1e-9) * n("unit_N")),
                "m·|a_y| over the wheels' lateral grip",
            ),
            eq(
                n("left"),
                ite(
                    noev(lt(n("lat_use"), c(1.0))),
                    pow(c(1.0) - pow(n("lat_use"), ne), 1.0 / ne),
                    c(0.0),
                ),
                "the friction ellipse: (1 − u^n)^(1/n) of the grip left, none past it",
            ),
            eq(
                n("dlat_front"),
                axle(n("share_front"), "track_front_m", "k_front"),
                "the front axle's share of m·|a_y|·h over its track, per wheel pair",
            ),
            eq(
                n("dlat_rear"),
                axle(n("share_rear"), "track_rear_m", "k_rear"),
                "the rear axle's share of m·|a_y|·h over its track, per wheel pair",
            ),
        ]);
    }
    let bal = clamp(n("aero_balance_front_pct"), c(0.0), c(1.0));
    if cfg.two_axles {
        let wf = n("share_front") * n("w_n");
        let wr = n("share_rear") * n("w_n");
        let d_front = n("down") * bal.clone() - n("dz");
        let d_rear = n("down") * (c(1.0) - bal) + n("dz");
        // an axle that would carry less than nothing lifts and carries
        // nothing; the other takes the rest (today's axle_load_shift)
        let both = lt(wf.clone() + wr.clone() + n("down"), c(0.0));
        let front_lifts = lt(wf.clone() + d_front.clone(), c(0.0));
        let rear_lifts = lt(wr.clone() + d_rear.clone(), c(0.0));
        let df = ite(
            both.clone(),
            -wf.clone(),
            ite(
                front_lifts.clone(),
                -wf.clone(),
                ite(
                    rear_lifts.clone(),
                    d_front.clone() + wr.clone() + d_rear.clone(),
                    d_front.clone(),
                ),
            ),
        );
        let dr = ite(
            both,
            -wr.clone(),
            ite(
                front_lifts,
                d_rear.clone() + wf.clone() + d_front,
                ite(rear_lifts, -wr.clone(), d_rear),
            ),
        );
        eqs.push(eq(n("df_front"), df, "the load moved onto the front axle"));
        eqs.push(eq(n("df_rear"), dr, "the load moved onto the rear axle"));
        eqs.push(eq(n("sig_load_front"), wf + n("df_front"), "front axle load"));
        eqs.push(eq(n("sig_load_rear"), wr + n("df_rear"), "rear axle load"));
    } else {
        eqs.push(eq(n("df_front"), n("down"), "one axle: only the downforce"));
        eqs.push(eq(n("df_rear"), n("down"), "one axle: only the downforce"));
        let total = max(n("w_n") + n("down"), c(0.0));
        let (f, r) = if cfg.single_front {
            (total, c(0.0) * n("unit_N"))
        } else {
            (c(0.0) * n("unit_N"), total)
        };
        eqs.push(eq(n("sig_load_front"), f, "front axle load"));
        eqs.push(eq(n("sig_load_rear"), r, "rear axle load"));
    }
    ComponentDef {
        name: variant(
            "Blocks.VehicleBody",
            cfg == BodyConfig::default(),
            [
                cfg.abc as u8 as f64,
                cfg.two_axles as u8 as f64,
                cfg.single_front as u8 as f64,
                cfg.grade_wired as u8 as f64,
            ]
            .into_iter()
            .chain(cfg.prescribed.then_some(1.0))
            .chain(cfg.lap.then_some([2.0, cfg.n_ell]).into_iter().flatten()),
        ),
        doc: doc(id),
        ports,
        params,
        vars,
        equations: eqs,
        energy: EnergyDecl {
            stored: Some(c(0.5) * n("mass_kg") * n("v") * n("v") + n("mass_kg") * n("g") * n("z")),
            loss: Some((n("f_aero") + n("f_visc") + n("f_fric")) * n("v")),
        },
        ..Default::default()
    }
}

/// The wheel's configuration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelConfig {
    /// it rolls on a Vehicle (else it carries no load and pushes nothing)
    pub on_vehicle: bool,
    /// fast mode's inverse model: it turns with the prescribed speed, as
    /// the quasi-static method has it (a slip that must follow a step in
    /// the cycle's acceleration would need an impulse); its slip is the
    /// force over its slip stiffness and load (at most the slip at its
    /// grip), and the slip's loss the extra torque `F·r·slip` it takes at
    /// that speed (the same power, to first order in the slip, above
    /// `v_eps`); the force is whatever its torques leave, flagged beyond
    /// its grip
    pub prescribed: bool,
    /// a lap case's model (with `prescribed`): its pair's lateral load
    /// transfer, its lateral grip, and the share of its grip the corner
    /// leaves for driving and braking; and it turns faster than the road by
    /// its slip (slower braking), `ω·r = v·(1 + slip)`, the slip settled
    /// (its rate 0 where index reduction differentiates: the wheel's
    /// acceleration is `a·(1 + slip)/r`), and takes the tyre's torque `F·r`:
    /// the whole torque reaches the road and the slip's loss is paid in
    /// speed, as in a full dynamic run, so a motor at full torque pushes as
    /// hard as there and is read at the speed it turns at
    pub lap: bool,
    /// fast mode (with `prescribed`), on a locked or limited-slip
    /// differential's output: it says its grip (`f_grip`), which sets how
    /// that differential splits its torque (driveline::split)
    pub grip: bool,
}

impl Default for WheelConfig {
    fn default() -> Self {
        WheelConfig { on_vehicle: true, prescribed: false, lap: false, grip: false }
    }
}

/// The wheel.
pub fn wheel(cfg: WheelConfig) -> ComponentDef {
    let id = "propulsion.wheel";
    let mut keys = vec![
        "radius_m",
        "inertia_kgm2",
        "mu",
        "slip_stiffness",
        "rolling_resistance",
        "mu_load_sensitivity_per_kN",
        "mu_nominal_load_N",
    ];
    let lap = cfg.lap && cfg.on_vehicle;
    let grip_out = cfg.grip && cfg.prescribed && cfg.on_vehicle;
    if lap {
        keys.push("mu_lateral");
    }
    let mut params = cps(id, &keys);
    params.extend([
        p(
            "share",
            "1",
            0.25,
            "its share of the vehicle's weight (the Wheels' shares scaled to 100 %)",
        ),
        p(
            "axle_part",
            "1",
            0.5,
            "its part of its axle's load transfer (its share over its axle's)",
        ),
        p("fz_static", "N", 0.0, "its share of the weight on level ground"),
        p("w0", "rad/s", 0.0, "its speed at the start"),
        pe("r", "m", max(n("radius_m"), c(1e-3)), "rolling radius, at least 1 mm"),
        pe("c_slip", "1", max(n("slip_stiffness"), c(0.1)), "slip stiffness, at least 0.1"),
        pe("mu0", "1", max(n("mu"), c(0.0)), "friction coefficient"),
        pe("c_rr", "1", max(n("rolling_resistance"), c(0.0)), "rolling resistance coefficient"),
        p("v_eps", "m/s", V_EPS, "the speed below which slip is taken over this speed"),
        p("unit_N", "N", 1.0, "unit carrier"),
    ]);
    if lap {
        params.push(p(
            "side",
            "1",
            0.0,
            "a lap case: +1 its pair's outer wheel, −1 its inner one, 0 none",
        ));
    }
    let mut ports = vec![phys(id, "shaft", "Flange")];
    if cfg.on_vehicle {
        ports.push(lsim_ir::component::build::port(
            "road",
            "TFlange",
            "its contact with the road (the Vehicle)",
        ));
        ports.push(input("w_n", "N", "the vehicle's weight normal to the road"));
        ports.push(input("df", "N", "the load moved onto its axle"));
    }
    if lap {
        ports.push(input("dlat", "N", "the load its pair moves to its outer wheel"));
        ports.push(input("left", "1", "the share of its grip the corner leaves"));
        ports.push(output("f_lat", "N", "its lateral grip: μ_y × normal load"));
    }
    if grip_out {
        ports.push(output("f_grip", "N", "its grip: the most force its tyre passes now"));
    }
    for q in
        ["sig_speed", "sig_slip", "sig_force", "sig_torque", "sig_normal_load", "sig_slip_losses"]
    {
        ports.push(out(id, q));
    }
    ports.push(output("f_rr", "N", "its rolling resistance: c_rr × normal load"));
    let mut w = state("w", "rad/s", 0.0, "wheel speed");
    w.start = Some(n("w0"));
    let mut vars =
        vec![w, var("N", "N", "normal load"), var("F", "N", "tyre force, driving positive")];
    let mut eqs = vec![
        eq(n("w"), n("shaft.w"), "it turns with its shaft"),
        if cfg.prescribed && cfg.on_vehicle && !lap {
            eq(
                n("inertia_kgm2") * der("w"),
                n("shaft.tau") - n("F") * n("r") * (c(1.0) + n("slip")),
                "its inertia: the shaft's torque less the tyre's, its slip's loss included",
            )
        } else {
            eq(
                n("inertia_kgm2") * der("w"),
                n("shaft.tau") - n("F") * n("r"),
                "its inertia: the shaft's torque less the tyre's",
            )
        },
        eq(n("sig_speed"), noev(abs(n("w"))), "wheel speed"),
        eq(n("sig_force"), n("F"), "traction force"),
        eq(n("sig_torque"), n("F") * n("r"), "drive torque"),
        eq(n("sig_normal_load"), n("N"), "normal load"),
        eq(n("f_rr"), n("c_rr") * n("N"), "rolling resistance"),
    ];
    if cfg.on_vehicle {
        vars.extend([
            var("v", "m/s", "the vehicle's speed"),
            // a lap case: settled (its rate 0 where index reduction differentiates)
            lsim_ir::VarDecl { steady: lap, ..var("slip", "1", "longitudinal slip") },
            var("mu_eff", "1", "friction coefficient at this load"),
            var("at_grip", "1", "1 while its force is at the tyre's grip limit"),
        ]);
        let fz0 = ite(gt(n("mu_nominal_load_N"), c(0.0)), n("mu_nominal_load_N"), n("fz_static"));
        // a lap case: the share of the grip the corner leaves
        // (the bounds written as before outside a lap case: the same model text)
        let (grip_lo, grip) = if lap {
            let g = n("mu_eff") * n("N") * n("left");
            (-g.clone(), g)
        } else {
            (-n("mu_eff") * n("N"), n("mu_eff") * n("N"))
        };
        if grip_out {
            eqs.push(eq(n("f_grip"), grip.clone(), "its grip, for its differential's split"));
        }
        let (slip, force) = if cfg.prescribed {
            vars.push(var("F_grip", "N", "the tyre's force, within its grip"));
            (
                eq(
                    n("slip"),
                    // held to the slip at grip: F·(1 + slip) then grows
                    // with F (for a slip stiffness above twice μ), so the
                    // torque balance has one root, not a second one near
                    // a slip of −1 that Newton's method could land on
                    clamp(
                        n("F") / (n("c_slip") * max(n("N"), n("unit_N"))),
                        -n("mu_eff") / n("c_slip"),
                        n("mu_eff") / n("c_slip"),
                    ),
                    "slip: the force over slip stiffness × load, up to the slip at grip",
                ),
                eq(
                    n("F_grip"),
                    limit(n("F"), grip_lo, grip),
                    if lap {
                        "the force its torques leave, up to μ × load × the corner's share \
                         (fast mode flags it beyond)"
                    } else {
                        "the force its torques leave, up to μ × load (fast mode flags it beyond)"
                    },
                ),
            )
        } else {
            (
                eq(
                    n("slip"),
                    // |v|'s kink at 0 lies inside max(…, v_eps): no event for it
                    (n("w") * n("r") - n("v")) / max(noev(abs(n("v"))), n("v_eps")),
                    "slip: (ω·r − v) over the vehicle's speed (at least 0.5 m/s)",
                ),
                eq(
                    n("F"),
                    n("N") * clamp(n("c_slip") * n("slip"), -n("mu_eff"), n("mu_eff")),
                    "slip stiffness × slip × load, up to μ × load",
                ),
            )
        };
        if lap {
            eqs.push(eq(
                n("w") * n("r"),
                // (through max: the sort solves this for the wheel's speed,
                // never for the slip, which at rest moves nothing; a braked
                // wheel stops, it does not turn back)
                n("v") * max(c(1.0) + n("slip"), c(0.0)),
                "it turns faster than the road by its slip (slower braking), the slip settled",
            ));
        } else if cfg.prescribed {
            eqs.push(eq(
                n("w") * n("r"),
                n("v"),
                "it rolls with the prescribed speed, without slip",
            ));
        }
        if lap {
            vars.extend([
                var("N0", "N", "its normal load before the corner"),
                var("mu_y", "1", "its lateral friction coefficient at this load"),
            ]);
            eqs.extend([
                eq(
                    n("N0"),
                    max(n("share") * n("w_n") + n("axle_part") * n("df"), c(0.0) * n("unit_N")),
                    "its share of the weight and of its axle's load transfer, never below 0",
                ),
                eq(
                    n("mu_y"),
                    max(
                        c(0.0),
                        ite(gt(n("mu_lateral"), c(0.0)), n("mu_lateral"), n("mu0"))
                            + n("mu_load_sensitivity_per_kN") * (n("N") - fz0.clone()),
                    ),
                    "its lateral μ (its μ without one) with its load sensitivity",
                ),
                eq(n("f_lat"), n("mu_y") * n("N"), "its lateral grip"),
            ]);
        }
        eqs.extend([
            eq(n("v"), n("road.v"), "the vehicle's speed"),
            if lap {
                eq(
                    n("N"),
                    max(n("N0") + n("side") * min(n("dlat"), n("N0")), c(0.0) * n("unit_N")),
                    "its load before the corner, and what its pair moves to its outer wheel",
                )
            } else {
                eq(
                    n("N"),
                    max(n("share") * n("w_n") + n("axle_part") * n("df"), c(0.0) * n("unit_N")),
                    "its share of the weight and of its axle's load transfer, never below 0",
                )
            },
            eq(
                n("mu_eff"),
                max(c(0.0), n("mu0") + n("mu_load_sensitivity_per_kN") * (n("N") - fz0)),
                "μ with its load sensitivity",
            ),
            slip,
            force,
            eq(
                n("at_grip"),
                ite(
                    noev(and(
                        if cfg.prescribed {
                            ge(abs(n("F")), n("mu_eff") * n("N"))
                        } else {
                            ge(abs(n("c_slip") * n("slip")), n("mu_eff"))
                        },
                        gt(n("mu_eff") * n("N"), c(0.0) * n("unit_N")),
                    )),
                    c(1.0),
                    c(0.0),
                ),
                "at the grip limit (for the share of a run spent there; no event)",
            ),
            eq(n("road.f"), -n("F"), "it pushes the vehicle with F"),
            eq(n("sig_slip"), n("slip"), "slip"),
            if cfg.prescribed {
                eq(n("sig_slip_losses"), n("F") * n("slip") * n("v"), "slip losses")
            } else {
                eq(n("sig_slip_losses"), n("F") * (n("w") * n("r") - n("v")), "slip losses")
            },
        ]);
    } else {
        eqs.extend([
            eq(n("N"), c(0.0) * n("unit_N"), "no vehicle: no load"),
            eq(n("F"), c(0.0) * n("unit_N"), "no vehicle: no force"),
            eq(n("sig_slip"), c(0.0), "no vehicle: no slip"),
            eq(n("sig_slip_losses"), c(0.0) * n("unit_N") * n("v_eps"), "no vehicle: no loss"),
        ]);
    }
    let loss = if cfg.on_vehicle && cfg.prescribed {
        n("F") * n("slip") * n("v")
    } else if cfg.on_vehicle {
        n("F") * (n("w") * n("r") - n("v"))
    } else {
        c(0.0) * n("unit_N") * n("v_eps")
    };
    ComponentDef {
        name: variant(
            "Blocks.Wheel",
            cfg == WheelConfig::default(),
            [cfg.on_vehicle as u8 as f64]
                .into_iter()
                .chain(cfg.prescribed.then_some(1.0))
                .chain(lap.then_some(2.0))
                .chain(grip_out.then_some(3.0)),
        ),
        doc: doc(id),
        ports,
        params,
        vars,
        equations: eqs,
        energy: EnergyDecl {
            stored: Some(c(0.5) * n("inertia_kgm2") * n("w") * n("w")),
            loss: Some(loss),
        },
        ..Default::default()
    }
}

/// How far below the target (m/s) a performance test's speed has to have
/// been for getting to it to count: a car at rest with its target at 0 has
/// an error of 0 only to the digits its start was solved to, and that
/// falling to 0 is not the car getting to the target.
const FLAT_OUT_BELOW: f64 = 1e-3;

/// Where (s) a performance test's Driver looks at whether it started below its target.
const START_LOOK: f64 = 1e-3;

/// The driver's configuration.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct DriverConfig {
    /// an acceleration test: full throttle, no target read
    pub full_throttle: bool,
    /// the Actual Speed input is wired (else it reads the vehicle's speed)
    pub speed_wired: bool,
    /// the Target Speed input is wired (else it holds 0 km/h)
    pub target_wired: bool,
    /// fast mode's inverse model: only the pedal map, its pedal command
    /// the input `sig_cmd_in` (which the inverse model solves for); the
    /// Target and Actual Speed inputs, where wired, are read by nothing.
    /// Beyond full brake (flagged) its brakes keep following the pedal
    /// (the friction brakes past their capacity, recuperation where there
    /// are none), so the command stays determined
    pub inverse: bool,
    /// a performance test: full throttle while the speed is below the
    /// target, until it first gets there; the PI holds the target after that
    /// (today's `flat_out` and `reached`). Not with `full_throttle` or
    /// `inverse`
    pub performance: bool,
}

/// The driver.
pub fn driver(cfg: DriverConfig) -> ComponentDef {
    let id = "driver.driver";
    let name = variant(
        "Blocks.Driver",
        cfg == DriverConfig::default(),
        [
            cfg.full_throttle as u8 as f64,
            cfg.speed_wired as u8 as f64,
            cfg.target_wired as u8 as f64,
        ]
        .into_iter()
        .chain(cfg.inverse.then_some(1.0))
        .chain(cfg.performance.then_some(2.0)),
    );
    let outs = ["sig_traction_cmd", "sig_brake_cmd", "sig_accel_pedal", "sig_brake_pedal"];
    let mut ports = vec![];
    if cfg.target_wired {
        ports.push(inp(id, "sig_target_in"));
    }
    if cfg.speed_wired {
        ports.push(inp(id, "sig_speed_in"));
    }
    if cfg.full_throttle {
        // its Target and Actual Speed inputs, where wired, are read by nothing
        ports.extend(outs.iter().map(|q| out(id, q)));
        return ComponentDef {
            name,
            doc: doc(id),
            ports,
            params: cps(id, &["driver_kp", "driver_ki", "regen_weight_pct"]),
            equations: vec![
                eq(n("sig_traction_cmd"), c(1.0), "an acceleration test: full throttle"),
                eq(n("sig_brake_cmd"), c(0.0), "no brakes"),
                eq(n("sig_accel_pedal"), c(1.0), "pedal down"),
                eq(n("sig_brake_pedal"), c(0.0), "no brake pedal"),
            ],
            ..Default::default()
        };
    }
    ports.push(input(
        "v_vehicle",
        "m/s",
        "the vehicle's speed (recuperation fades out below 3 m/s)",
    ));
    ports.push(input("regen_cap", "N.m", "the motors' generator torque at the wheels"));
    ports.push(input(
        "regen_cut",
        "N.m",
        "of the motors' generator torque at the wheels, what their supplies cut back now",
    ));
    if cfg.inverse {
        ports.push(input(
            "sig_cmd_in",
            "1",
            "the pedal command (fast mode solves for it from the prescribed speed)",
        ));
    }
    ports.extend(outs.iter().map(|q| out(id, q)));
    let mut params = cps(id, &["driver_kp", "driver_ki", "regen_weight_pct"]);
    params.push(p(
        "fr_cap",
        "N.m",
        0.0,
        "the friction brakes' torque at the wheels at a full command",
    ));
    params.push(p("unit_Nm", "N.m", 1.0, "unit carrier"));
    params.push(p("unit_ms", "m/s", 1.0, "unit carrier"));
    params.push(p(
        "Ni",
        "1",
        0.9,
        "LimPID's Ni: the anti-windup tracks with the time Ni·Ti, Ti = P Gain / I Gain",
    ));
    params.push(p(
        "Ti_min",
        "s",
        1e-3,
        "the shortest Ti the tracking takes (without a P Gain, LimPID's Ti is 0)",
    ));
    params.push(p("I_start", "m", 0.0, "the speed error's integral at the start"));
    let target = if cfg.target_wired { n("sig_target_in") } else { c(0.0) * n("unit_ms") };
    let fb = if cfg.speed_wired { n("sig_speed_in") } else { n("v_vehicle") };
    let w = clamp(n("regen_weight_pct"), c(0.0), c(1.0));
    let taper = clamp(n("v_vehicle") / (c(3.0) * n("unit_ms")), c(0.0), c(1.0));
    // LimPID's back-calculation: der(I) = err + (cmd − cmd_u)/(ki·Tt),
    // Tt = Ni·Ti, Ti = kp/ki, so ki·Tt = Ni·kp; without a P Gain, Ti is
    // Ti_min (with neither gain the command and its excess are 0, and
    // the floor keeps 0/0 out). Inside the limits cmd = cmd_u exactly.
    let pi = if cfg.performance { "cmd_pi" } else { "cmd" };
    let back_calc = n("err")
        + (n(pi) - n("cmd_u"))
            / (n("Ni")
                * max(max(n("driver_kp"), n("driver_ki") * n("Ti_min")), c(1e-12) / n("unit_ms")));
    let mut controller = vec![
        eq(n("err"), target - fb, "the speed error"),
        eq(n("cmd_u"), n("driver_kp") * n("err") + n("driver_ki") * n("I"), "the PI command"),
    ];
    if cfg.performance {
        // a performance test (today's DriverSlave): full throttle while
        // below the target, until the speed first gets there (`reached`,
        // latched where the error falls to 0 after it has been above
        // `FLAT_OUT_BELOW`: a start at the target has an error of 0 too),
        // the PI's command after that. Held at full throttle the integral
        // does not wind up, as today's (conditional integration: it moves
        // only while the command is below 0), so the PI starts holding the
        // target from an integral that has not been pulled to the limit and back.
        // (a nanometre per second above 0, not 0, here and where `reached`
        // is latched: a car that starts at its target has an error of
        // exactly 0, where the solver can find no root to watch; and the
        // same line for both, so that there is no band between them where a
        // car that has just got there is let off the throttle, slows and is
        // forced again)
        // (full throttle starts where the speed is `FLAT_OUT_BELOW` below the
        // target, and holds up to the 1e-9 line once it has: a car holding a
        // target it started at wanders inside that band, and must not be
        // put on full throttle there, or be let off it)
        let above =
            gt(n("err"), (c(1e-9) + (c(1.0) - n("flat_out")) * c(FLAT_OUT_BELOW)) * n("unit_ms"));
        let free = c(1.0) - n("reached");
        controller.extend([
            eq(n("cmd_pi"), clamp(n("cmd_u"), c(-1.0), c(1.0)), "the PI's command, held to ±1"),
            eq(
                n("cmd"),
                ite(
                    above.clone(),
                    n("cmd_pi") + free.clone() * (c(1.0) - n("cmd_pi")),
                    n("cmd_pi"),
                ),
                "full throttle until the target is first reached, then the PI's",
            ),
            eq(
                der("I"),
                ite(
                    above,
                    n("reached") * back_calc.clone()
                        + free * ite(noev(lt(n("cmd_u"), c(0.0))), n("err"), c(0.0) * n("unit_ms")),
                    back_calc,
                ),
                "the error's integral, pulled back while the command is held at a limit; \
                 frozen at full throttle",
            ),
        ]);
    } else {
        controller.extend([
            eq(n("cmd"), clamp(n("cmd_u"), c(-1.0), c(1.0)), "held to full brake … full throttle"),
            eq(
                der("I"),
                back_calc,
                "the error's integral, pulled back while the command is held at a limit",
            ),
        ]);
    }
    // fast mode: the pedal command is solved for; beyond full brake or
    // full throttle the car cannot follow the cycle, and fast mode flags it
    let pedal = vec![eq(
        n("cmd"),
        limit(n("sig_cmd_in"), c(-1.0), c(1.0)),
        "held to full brake … full throttle",
    )];
    let mut eqs = if cfg.inverse { pedal } else { controller };
    eqs.extend([
        eq(
            n("avail"),
            n("regen_cap") * taper,
            "the motors' generator torque, fading out below 3 m/s",
        ),
        eq(
            n("t_req"),
            max(-n("cmd"), c(0.0)) * (n("fr_cap") + w.clone() * n("avail")),
            "the braking torque asked for",
        ),
        if cfg.inverse {
            // fast mode: beyond full brake (flagged) the brakes keep
            // following the pedal, the friction brakes past their
            // capacity, recuperation where there are none: the command
            // stays determined
            eq(
                n("t_rg"),
                ite(gt(n("fr_cap"), c(0.0)), min(w * n("avail"), n("t_req")), n("t_req")),
                "recuperation first, up to its weight (all of it without friction brakes)",
            )
        } else {
            eq(n("t_rg"), min(w * n("avail"), n("t_req")), "recuperation first, up to its weight")
        },
        eq(
            n("share"),
            ite(
                noev(gt(n("regen_cap"), c(0.0))),
                n("t_rg") / max(n("regen_cap"), c(1e-9) * n("unit_Nm")),
                c(0.0),
            ),
            "the share of full recuperation asked of the motors",
        ),
        if cfg.inverse {
            eq(
                n("t_fr"),
                max(n("t_req") - n("t_rg"), c(0.0) * n("unit_Nm")),
                "the friction brakes do the rest",
            )
        } else {
            // (and what the motors' supplies cut of their share: a full or
            // charge-limited battery, a one-way DC-DC, a fuel cell; today's
            // regen_share; exactly 0 where nothing is cut)
            eq(
                n("t_fr"),
                min(
                    n("fr_cap"),
                    max(
                        n("t_req") - n("t_rg") + n("share") * n("regen_cut"),
                        c(0.0) * n("unit_Nm"),
                    ),
                ),
                "the friction brakes do the rest, and what the motors' supplies cut",
            )
        },
        eq(
            n("sig_traction_cmd"),
            ite(noev(ge(n("cmd"), c(0.0))), n("cmd"), -n("share")),
            "throttle, or recuperation",
        ),
        eq(
            n("sig_brake_cmd"),
            ite(
                noev(and(lt(n("cmd"), c(0.0)), gt(n("fr_cap"), c(0.0)))),
                n("t_fr") / max(n("fr_cap"), c(1e-9) * n("unit_Nm")),
                c(0.0),
            ),
            "the friction brakes' command",
        ),
        eq(n("sig_accel_pedal"), max(n("cmd"), c(0.0)), "accelerator pedal"),
        eq(n("sig_brake_pedal"), max(-n("cmd"), c(0.0)), "brake pedal"),
    ]);
    let mut vars = vec![
        lsim_ir::VarDecl {
            start: Some(n("I_start")),
            ..state("I", "m", 0.0, "the speed error's integral")
        },
        var("err", "m/s", "speed error"),
        var("cmd_u", "1", "the command before its limits"),
        var("cmd", "1", "the pedal command"),
        var("avail", "N.m", "recuperation available"),
        var("t_req", "N.m", "braking torque asked for"),
        var("t_rg", "N.m", "recuperation torque"),
        var("share", "1", "share of full recuperation"),
        var("t_fr", "N.m", "friction braking torque"),
    ];
    if cfg.inverse {
        vars.retain(|v| !["I", "err", "cmd_u"].contains(&v.name.as_str()));
    }
    if cfg.performance {
        vars.push(var("cmd_pi", "1", "the PI's command"));
        vars.push(discrete("flat_out", "1", 0.0, "1 once the speed has been below the target"));
        vars.push(discrete("reached", "1", 0.0, "1 once the speed has got to the target"));
        eqs.push(when(
            gt(n("err"), c(FLAT_OUT_BELOW) * n("unit_ms")),
            &[("flat_out", c(1.0))],
            "the speed is below the target (today's `flat_out`)",
        ));
        // a start below the target has no edge to see: looked at once, just after it
        eqs.push(when(
            ge(time(), c(START_LOOK)),
            &[("flat_out", ite(gt(n("err"), c(FLAT_OUT_BELOW) * n("unit_ms")), c(1.0), c(0.0)))],
            "the speed was below the target at the start",
        ));
        eqs.push(when(
            // one comparison: with `flat_out` 0 the left side is out of reach
            le(n("err") + (c(1.0) - n("flat_out")) * c(1e6) * n("unit_ms"), c(1e-9) * n("unit_ms")),
            &[("reached", c(1.0))],
            "the target is reached where the error falls to 0 after the speed was below it",
        ));
    }
    ComponentDef { name, doc: doc(id), ports, params, vars, equations: eqs, ..Default::default() }
}

/// boundary.ambient: the outside air: its temperature on its heat port,
/// and the air density p/(R·T) for the vehicle's drag.
pub fn ambient() -> ComponentDef {
    let id = "boundary.ambient";
    ComponentDef {
        name: "Blocks.Ambient".into(),
        doc: doc(id),
        ports: vec![
            phys(id, "thermal", "HeatPort"),
            output("T_amb", "K", "the outside air temperature"),
            output("rho", "kg/m3", "the air density"),
        ],
        params: {
            let mut v = cps(id, &["temperature_C", "pressure_kPa"]);
            v.push(p("R_air", "J/(kg.K)", 287.05, "the gas constant of dry air"));
            v
        },
        equations: vec![
            eq(n("thermal.T"), n("temperature_C"), "the air holds its temperature"),
            eq(n("T_amb"), n("temperature_C"), "outside temperature"),
            eq(n("rho"), n("pressure_kPa") / (n("R_air") * n("temperature_C")), "rho = p / (R·T)"),
        ],
        ..Default::default()
    }
}

/// The vehicle blocks in their default configuration.
pub fn defaults() -> Vec<ComponentDef> {
    vec![
        body(BodyConfig::default()),
        wheel(WheelConfig::default()),
        driver(DriverConfig::default()),
        ambient(),
    ]
}
