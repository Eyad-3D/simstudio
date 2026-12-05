//! Every block's energy books close: each part's energy in through its
//! ports less its losses less its stored energy's change is zero up to the
//! integration's accuracy, in rigs that exercise the blocks the example
//! projects do not (a DC-DC converter, a heat pump, a gearbox, a propeller,
//! an engine and its tank, a clutch, a transfer case, a fuel cell and its
//! hydrogen tank, a voltage source) and in the examples themselves.
//!
//! The books are evaluated where the algebraic equations hold (the
//! iteration variables solved again, the states held: DESIGN.md §11), so
//! they close to round-off whatever the step, at the default tolerance
//! and 100 times looser alike; and a part whose equations create energy
//! still shows, by exactly what it creates.

use lsim_ir::component::Library;
use lsim_ir::component::build::eq;
use lsim_ir::expr::{c, der, name as n};
use lsim_project::model::Model;
use lsim_project::{ImportOptions, import_case, standard_registry};
use lsim_solve::{OutputGrid, SimResult, SolverOptions};
use serde_json::{Value, json};

const TOL: f64 = 1e-6;

fn run(project: &Value, case: &str, t_end: f64) -> SimResult {
    let (top, rep) =
        import_case(project, Some(case), &standard_registry(), &ImportOptions::default())
            .unwrap_or_else(|e| panic!("{e:?}"));
    let model = Model::build(&rep.library(), &top).unwrap_or_else(|e| {
        panic!("{}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n"))
    });
    let opts = SolverOptions { rtol: 1e-8, atol: 1e-10, ..Default::default() };
    model
        .run(&opts, OutputGrid { t0: 0.0, t_end, dt: 1.0 }, &mut [])
        .unwrap_or_else(|e| panic!("{e}"))
}

/// As [`run`], at `rtol` (atol 1e-2 of it, as the app's), on the library
/// as `edit` leaves it.
fn run_at(
    project: &Value,
    case: &str,
    t_end: f64,
    rtol: f64,
    edit: impl FnOnce(&mut Library),
) -> SimResult {
    let (top, rep) =
        import_case(project, Some(case), &standard_registry(), &ImportOptions::default())
            .unwrap_or_else(|e| panic!("{e:?}"));
    let mut lib = rep.library();
    edit(&mut lib);
    let model = Model::build(&lib, &top).unwrap_or_else(|e| {
        panic!("{}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n"))
    });
    let opts = SolverOptions { rtol, atol: 1e-2 * rtol, ..Default::default() };
    model
        .run(&opts, OutputGrid { t0: 0.0, t_end, dt: 1.0 }, &mut [])
        .unwrap_or_else(|e| panic!("{e}"))
}

fn example(name: &str) -> Value {
    let dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../backend/projects");
    serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap())
        .unwrap()
}

fn check_books(res: &SimResult, what: &str) -> Vec<String> {
    let e = res.energy.as_ref().expect("books");
    let mut checked = vec![];
    for p in e.parts.iter().filter(|p| p.declared) {
        let s = p.throughput.max(p.stored_change.abs()).max(1.0);
        assert!(
            p.closure.abs() <= TOL * s,
            "{what}: the books of {} ({}) do not close: in {:.6e} − lost {:.6e} − stored {:.6e} = {:.3e} (throughput {:.3e})",
            p.path,
            p.name,
            p.energy_in,
            p.lost,
            p.stored_integral,
            p.closure,
            p.throughput
        );
        checked.push(p.path.clone());
    }
    assert!(e.relative_closure <= TOL, "{what}: {}", e.summary());
    checked
}

fn el(id: &str, kind: &str, over: Value) -> Value {
    json!({"id": id, "componentDefId": kind, "label": id, "parameterOverrides": over})
}

fn wire(a: &str, pa: &str, b: &str, pb: &str) -> Value {
    json!({"id": format!("{a}-{pa}-{b}-{pb}"), "sourceElementId": a, "sourcePortId": pa,
           "targetElementId": b, "targetPortId": pb})
}

fn link(a: &str, pa: &str, b: &str, pb: &str) -> Value {
    json!({"id": format!("{a}-{pa}-{b}-{pb}"), "element1Id": a, "port1Id": pa,
           "element2Id": b, "port2Id": pb})
}

fn project(elements: Vec<Value>, wires: Vec<Value>, links: Vec<Value>) -> Value {
    json!({"id": "rig", "name": "Rig",
           "systems": [{"id": "sys-root", "name": "Rig", "parentId": null,
                        "elements": elements, "connections": wires}],
           "dataBusConnections": links,
           "cases": [{"id": "c", "name": "c", "duration": 60, "timeStep": 1}]})
}

/// A bench supply through a DC-DC converter to a bus with a load, a heat
/// pump and a motor that turns a propeller through a shaft and a gearbox.
#[test]
fn an_electric_rig_closes_its_books() {
    let p = project(
        vec![
            el("src", "electric.voltage_source", json!({"voltage_V": 400})),
            el("dcdc", "controller.dcdc", json!({"output_voltage_V": 350, "efficiency_pct": 96})),
            el("bus", "electric.node", json!({})),
            el("load", "electric.constant_drive", json!({"power_kW": 0.8})),
            el("hp", "electric.climate", json!({"heat_source": "Heat pump"})),
            el("amb", "boundary.ambient", json!({"temperature_C": -5})),
            el("mot", "motor.emotor", json!({})),
            el("cmd", "signal.constant", json!({"value": 0.6})),
            el("shaft", "mech.shaft", json!({"efficiency_pct": 99})),
            el("gb", "mech.gearbox", json!({"default_gear": 2})),
            el("prop", "propulsion.propeller", json!({})),
        ],
        vec![
            wire("src", "pos", "dcdc", "a_pos"),
            wire("dcdc", "b_pos", "bus", "t1"),
            wire("bus", "t2", "load", "pos"),
            wire("bus", "t3", "hp", "pos"),
            wire("bus", "t4", "mot", "pos"),
            wire("mot", "shaft", "shaft", "flange_a"),
            wire("shaft", "flange_b", "gb", "flange_in"),
            wire("gb", "flange_out", "prop", "shaft"),
        ],
        vec![link("cmd", "sig_out", "mot", "sig_demand_in")],
    );
    let res = run(&p, "c", 60.0);
    let parts = check_books(&res, "electric rig");
    for want in ["dcdc", "load", "hp", "mot", "shaft", "gb", "prop"] {
        assert!(parts.iter().any(|x| x == want), "{want} has no books: {parts:?}");
    }
    // it turned the propeller and heated
    assert!(res.channel("prop.sig_speed").unwrap()[60] > 10.0);
    assert!(res.channel("hp.sig_heat").unwrap()[60] > 0.0);
}

/// An engine fed by its tank, through a clutch and a transfer case to two
/// propellers; a fuel cell fed by its hydrogen tank, with a load.
#[test]
fn a_fuel_rig_closes_its_books() {
    let p = project(
        vec![
            el("tank", "fuel.tank", json!({})),
            el("eng", "engine.combustion", json!({})),
            el("thr", "signal.constant", json!({"value": 0.5})),
            el("cl", "mech.clutch", json!({"max_torque_Nm": 400})),
            el("tc", "mech.transfer_case", json!({"torque_split_a_pct": 40})),
            el("p1", "propulsion.propeller", json!({})),
            el("p2", "propulsion.propeller", json!({})),
            el("h2", "fuel.h2_tank", json!({})),
            el("fc", "fuelcell.stack", json!({})),
            el("load", "electric.constant_drive", json!({"power_kW": 20})),
        ],
        vec![
            wire("eng", "shaft", "cl", "flange_a"),
            wire("cl", "flange_b", "tc", "flange_in"),
            wire("tc", "flange_out_a", "p1", "shaft"),
            wire("tc", "flange_out_b", "p2", "shaft"),
            wire("fc", "pos", "load", "pos"),
        ],
        vec![link("thr", "sig_out", "eng", "sig_throttle_in")],
    );
    let res = run(&p, "c", 60.0);
    let parts = check_books(&res, "fuel rig");
    for want in ["tank", "eng", "cl", "tc", "p1", "p2", "h2", "fc", "load"] {
        assert!(parts.iter().any(|x| x == want), "{want} has no books: {parts:?}");
    }
    assert!(res.channel("eng.fuel_used").unwrap()[60] > 0.0);
    assert!(res.channel("h2.m").unwrap()[60] < res.channel("h2.m").unwrap()[0]);
}

/// The examples' books close to round-off at the default tolerance and at
/// one 100 times looser: 1e-11 and 1e-9 of the throughput, the whole
/// model's and each part's (against the model's throughput), where the
/// books at the integrator's own point closed to 1.5e-9 and 5.3e-7 (BEV
/// City), the Newton leftover of a speed index reduction computes from the
/// states times its inertia and speed; and each part to 1e-10 of its own
/// throughput at both (the worst 7.8e-12, the hybrid's differential).
/// Every point solved again.
#[test]
fn the_books_close_whatever_the_tolerance() {
    for (name, case, t_end) in [
        ("bev-car", "case-city", 600.0),
        ("bev-car", "case-wltc-winter", 120.0),
        ("aero-bev", "case-udds", 120.0),
        ("hybrid-car", "case-mixed", 120.0),
        ("fs-electric", "case-accel-75m", 4.0),
    ] {
        for (rtol, bound) in [(1e-6, 1e-11), (1e-4, 1e-9)] {
            let mut pj = example(name);
            let entry =
                pj["cases"].as_array_mut().unwrap().iter_mut().find(|x| x["id"] == case).unwrap();
            entry["duration"] = json!(t_end);
            let opts = SolverOptions { rtol, atol: 1e-2 * rtol, ..Default::default() };
            let res = lsim_project::golden::run_case(&pj, case, &opts, None)
                .unwrap_or_else(|e| panic!("{name} {case}: {e}"))
                .result;
            let e = res.energy.as_ref().expect("books");
            let what = format!("{name} {case} at rtol {rtol:e}");
            assert!(e.relative_closure <= bound, "{what}: {}", e.summary());
            for p in e.parts.iter().filter(|p| p.declared) {
                assert!(
                    p.closure.abs() <= bound * e.throughput,
                    "{what}: {} closes to {:+.3e} J of {:.3e} J",
                    p.path,
                    p.closure,
                    e.throughput
                );
                let own = p.throughput.max(p.stored_change.abs()).max(1.0);
                assert!(
                    p.closure.abs() <= 1e-10 * own,
                    "{what}: {} closes to {:+.3e} J of its own {:.3e} J",
                    p.path,
                    p.closure,
                    own
                );
            }
            assert!(e.points >= res.report.stats.steps, "{what}: {} points", e.points);
            assert_eq!(e.points_not_resolved, 0, "{what}: {}", e.summary());
        }
    }
}

/// A part whose equations create energy does not close, by what it
/// creates, at either tolerance, and the run names it: a final drive whose
/// output torque is 1 % more than its ratio passes on (no loss declared, the
/// gear 100 % efficient, no inertia on its input side), so it delivers 1.01
/// times the energy its input takes, A. Its books then close to −1 % of A:
/// A from what it delivered to the propeller and its output side's stored
/// energy (`(D + ΔE) / 1.01`).
#[test]
fn a_part_whose_equations_create_energy_does_not_close() {
    let p = project(
        vec![
            el("src", "electric.voltage_source", json!({"voltage_V": 400})),
            el("mot", "motor.emotor", json!({})),
            el("cmd", "signal.constant", json!({"value": 0.6})),
            el(
                "fd",
                "mech.final_drive",
                json!({
                "ratio": 3, "efficiency_pct": 100, "inertia_in_kgm2": 0}),
            ),
            el("prop", "propulsion.propeller", json!({})),
        ],
        vec![
            wire("src", "pos", "mot", "pos"),
            wire("mot", "shaft", "fd", "flange_in"),
            wire("fd", "flange_out", "prop", "shaft"),
        ],
        vec![link("cmd", "sig_out", "mot", "sig_demand_in")],
    );
    let wrong = |lib: &mut Library| {
        let fd = lib.components.get_mut("Blocks.FinalDrive").expect("the final drive");
        let k = fd
            .equations
            .iter()
            .position(|e| e.label.as_deref().is_some_and(|l| l.starts_with("the output side")))
            .expect("its output side's balance");
        fd.equations[k] = eq(
            n("inertia_out_kgm2") * der("w_out"),
            n("flange_out.tau") + c(1.01) * n("i") * n("eta_d") * n("tau_x"),
            "the output side, 1 % too much torque",
        );
    };
    for rtol in [1e-6, 1e-4] {
        let res = run_at(&p, "c", 60.0, rtol, wrong);
        let e = res.energy.as_ref().expect("books");
        let part = |id: &str| e.parts.iter().find(|x| x.path == id).expect(id);
        let (fd, prop) = (part("fd"), part("prop"));
        let a = (prop.energy_in + fd.stored_integral) / 1.01;
        assert!(a > 1e5, "it drove the propeller: {a:e} J");
        println!(
            "at rtol {rtol:e}: the gear closes to {:+.9e} J, {:+.10} of what it took in \
             ({a:.9e} J); the model to {:.3e} of its throughput",
            fd.closure,
            fd.closure / a,
            e.relative_closure
        );
        assert!(
            (fd.closure / a + 0.01).abs() <= 1e-6,
            "at rtol {rtol:e}: the gear closes to {:+.6e} J, {:+.8} of what it took in ({a:.6e} J)",
            fd.closure,
            fd.closure / a
        );
        // every other part closes
        for x in e.parts.iter().filter(|x| x.declared && x.path != "fd") {
            assert!(x.closure.abs() <= 1e-11 * e.throughput, "{}: {:+e} J", x.path, x.closure);
        }
        // and the run says which part
        let said = res.report.warnings.iter().find(|w| w.contains("energy books close"));
        assert!(
            said.is_some_and(|w| w.contains(&fd.name)),
            "at rtol {rtol:e}: {:?}",
            res.report.warnings
        );
    }
}

/// The example cars' parts over the first two minutes of their cycles.
#[test]
fn the_example_cars_close_their_books() {
    let dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../backend/projects");
    for (name, case) in [
        ("bev-car", "case-wltc-winter"),
        ("aero-bev", "case-udds"),
        ("fs-electric", "case-accel-75m"),
    ] {
        let p: Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap(),
        )
        .unwrap();
        let res = run(&p, case, if name == "fs-electric" { 4.0 } else { 120.0 });
        let parts = check_books(&res, name);
        assert!(parts.len() >= 10, "{name}: {parts:?}");
    }
}
