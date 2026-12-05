//! Where IDA's error test cannot pass (and that CVODE's passes there). A gear's output acceleration (an
//! iteration variable index reduction made, `der(fd.w_out)`) is the
//! derivative of what IDA integrates: where the torque driving it starts
//! a ramp (a kink in a table read along time, a stop of the run without a
//! restart), its slope jumps, and a step from the long history of the
//! steady run before fails the error test ten times (before: "IDA failed
//! (SUNDIALS flag -3)" at t = 1 s, h = 3.7e-6 s, at rtol 1e-8 and 1e-10;
//! the Battery Electric Car's city cycle at 1e-9 the same way at 120 s). A
//! fresh start there crosses it: the run restarts the integrator once at
//! that point and goes on, to the exact answer. Where the torque jumps
//! without an event, no step longer than the time's resolution passes:
//! the run stops there at once and says so (before, IDA went on taking
//! steps too short to move the time, without end). Both hold where the
//! error test holds `der(fd.w_out)`; since 19 November 2026 it leaves the
//! dummy derivatives out by default
//! (`SolverOptions::suppress_dummy_derivative_error`): the states' history
//! passes the jump, and crosses the kink at rtol 1e-8 without a restart
//! (at 1e-10 the states' own test restarts it there too). Where index
//! reduction's chosen states degenerate (a pendulum at the bottom of its
//! swing), the run stops before they do, naming the constraint
//! (`state_choice.rs`).

mod common;

use lsim_ir::component::build::{connect, eq, param, port, sub};
use lsim_ir::expr::{CmpOp, Expr, c, cmp, name as n};
use lsim_ir::{ComponentDef, Interpolation, Outside, ParamDecl, ParamValue, TableData};
use lsim_solve::{OutputGrid, SolveError, SolverOptions, simulate};

const RATIO: f64 = 12.8;
const ETA: f64 = 0.9;
const TAU: f64 = 100.0; // the torque the ramp ends at, N·m
const J_ROTOR: f64 = 0.045;
const J_IN: f64 = 0.01;
const J_OUT: f64 = 0.02;
const J_LOAD: f64 = 1500.0 * 0.35 * 0.35;
const W0: f64 = 40.0; // the load's speed at the start, rad/s

/// A torque on its flange: `profile` over time (`jump`: `TAU` from 1 s on,
/// a jump in a `noEvent` comparison, no event).
fn source(jump: bool) -> ComponentDef {
    let profile = TableData {
        interpolation: Interpolation::Linear,
        ..TableData::new_1d(vec![0.0, 1.0, 2.0], vec![0.0, 0.0, TAU])
            .with_outside(&[Outside::Clamp, Outside::Clamp])
            .with_units(&["s", ""])
    };
    let tau = if jump {
        Expr::If(
            Box::new(Expr::NoEvent(Box::new(cmp(CmpOp::Gt, Expr::Time, c(1.0))))),
            Box::new(c(TAU)),
            Box::new(c(0.0)),
        )
    } else {
        lsim_ir::expr::table("profile", vec![Expr::Time])
    };
    ComponentDef {
        name: "Test.TorqueProfile".into(),
        ports: vec![port("flange", "Flange", "")],
        params: vec![ParamDecl {
            default: ParamValue::Table(profile),
            ..param("profile", "N.m", 0.0, "")
        }],
        equations: vec![eq(n("flange.tau"), -tau, "it drives its flange")],
        ..Default::default()
    }
}

/// The torque through a rotor and the library's final drive onto a load
/// turning at `W0`.
fn drive() -> ComponentDef {
    ComponentDef {
        name: "Test.DriveUp".into(),
        components: vec![
            sub("drive", "Test.TorqueProfile", &[]),
            sub("rotor", "Rotational.Inertia", &[("J", c(J_ROTOR)), ("w0", c(W0 * RATIO))]),
            sub(
                "fd",
                "Blocks.FinalDrive",
                &[
                    ("ratio", c(RATIO)),
                    ("efficiency_pct", c(ETA)),
                    ("inertia_in_kgm2", c(J_IN)),
                    ("inertia_out_kgm2", c(J_OUT)),
                    ("p_dir", c(1e-9)),
                ],
            ),
            sub("load", "Rotational.Inertia", &[("J", c(J_LOAD)), ("w0", c(W0))]),
        ],
        connections: vec![
            connect("drive.flange", "rotor.a"),
            connect("rotor.b", "fd.flange_in"),
            connect("fd.flange_out", "load.a"),
        ],
        ..Default::default()
    }
}

fn library(jump: bool) -> lsim_ir::Library {
    let mut lib = common::library();
    lib.add(source(jump));
    lib
}

/// The load's speed by `t` (the mesh law, as `tests/ida_order.rs`): its
/// acceleration in proportion to the torque, the ramp's integral.
fn exact(t: f64) -> f64 {
    let (j1, j2) = (J_ROTOR + J_IN, J_OUT + J_LOAD);
    let k = RATIO * ETA / (j2 + ETA * RATIO * RATIO * j1);
    let integral = match t {
        t if t <= 1.0 => 0.0,
        t if t <= 2.0 => 0.5 * TAU * (t - 1.0) * (t - 1.0),
        t => 0.5 * TAU + TAU * (t - 2.0),
    };
    W0 + k * integral
}

#[test]
fn ida_restarts_where_its_history_cannot_cross_a_kink() {
    let built = common::build(&library(false), &drive(), false);
    let l = *lsim_ir::runtime::ModelFunctions::layout(&built.jit);
    assert!(l.n_z > 0, "a DAE: it runs on IDA");
    let grid = OutputGrid { t0: 0.0, t_end: 3.0, dt: 0.5 };
    for rtol in [1e-8, 1e-10] {
        // The restart is needed wherever the error test holds
        // `der(fd.w_out)`; by default it no longer does
        // (`suppress_dummy_derivative_error`), and at 1e-8 the states'
        // history crosses the kink by itself, while at 1e-10 the states'
        // own test cannot cross it either.
        for tested in [true, false] {
            let restarts = usize::from(tested || rtol < 1e-9);
            let opts = SolverOptions {
                rtol,
                atol: rtol * 1e-2,
                suppress_dummy_derivative_error: !tested,
                ..Default::default()
            };
            let run = simulate(&built.jit, &built.info, &opts, grid, &mut []).expect("runs");
            assert!(run.backend.contains("IDA"), "{}", run.backend);
            let w = run.channel("load.w").unwrap();
            let worst = run
                .times
                .iter()
                .zip(w)
                .map(|(t, w)| (w - exact(*t)).abs() / exact(*t))
                .fold(0.0, f64::max);
            let notes: Vec<&String> =
                run.report.notes.iter().filter(|n| n.contains("error test failed")).collect();
            println!(
                "rtol {rtol:.0e}, der(fd.w_out) tested {tested}: {} steps, {} error test \
                 failures, the speed {worst:.1e} off; {notes:?}",
                run.stats.steps, run.stats.err_test_fails
            );
            assert!(worst < 1e-2 * rtol, "{worst:e}");
            assert_eq!(notes.len(), restarts, "the restart is noted: {:?}", run.report.notes);
        }
    }
}

#[test]
fn a_jump_no_step_passes_stops_the_run_where_it_is() {
    let built = common::build(&library(true), &drive(), false);
    let grid = OutputGrid { t0: 0.0, t_end: 3.0, dt: 0.5 };
    // With `der(fd.w_out)` in the error test (no longer the default:
    // `suppress_dummy_derivative_error`), its jump fails every step: the
    // run stops at the jump.
    let opts = SolverOptions {
        rtol: 1e-8,
        atol: 1e-10,
        suppress_dummy_derivative_error: false,
        ..Default::default()
    };
    let started = std::time::Instant::now();
    let err = simulate(&built.jit, &built.info, &opts, grid, &mut []).map(|_| ()).unwrap_err();
    println!("{err} ({:.2} s)", started.elapsed().as_secs_f64());
    let SolveError::Integrator { t, message } = &err else { panic!("{err}") };
    assert!((t - 1.0).abs() < 1e-9, "{err}");
    assert!(message.contains("no progress") && message.contains("fd."), "{err}");
    // By default the test leaves the acceleration out, and the states only
    // kink at the jump, which the steps pass: the run goes on to the exact
    // answer (the speed's slope steps from 0 to k τ at 1 s).
    let opts = SolverOptions { rtol: 1e-8, atol: 1e-10, ..Default::default() };
    let run = simulate(&built.jit, &built.info, &opts, grid, &mut []).expect("runs past the jump");
    let k = RATIO * ETA / (J_OUT + J_LOAD + ETA * RATIO * RATIO * (J_ROTOR + J_IN));
    let exact = |t: f64| W0 + k * TAU * (t - 1.0).max(0.0);
    let w = run.channel("load.w").unwrap();
    let worst =
        run.times.iter().zip(w).map(|(t, w)| (w - exact(*t)).abs() / exact(*t)).fold(0.0, f64::max);
    println!("by default: {} steps, the speed {worst:.1e} off", run.stats.steps);
    assert!(worst < 1e-6, "{worst:e}");
}

/// The default leaves the dummy derivatives out of IDA's error test and
/// keeps the other iteration variables in it; a default gone back to
/// testing every one would run this model as it did before 19 November
/// 2026 (DESIGN.md §8.2, *The error test leaves out the dummy
/// derivatives*).
#[test]
fn the_dummy_derivatives_are_left_out_of_the_error_test_by_default() {
    let o = SolverOptions::default();
    assert!(o.suppress_dummy_derivative_error && !o.suppress_algebraic_error);
    let built = common::build(&library(false), &drive(), false);
    let n_x = lsim_ir::runtime::ModelFunctions::layout(&built.jit).n_x;
    let info = &built.info;
    let dummies: Vec<&String> =
        info.y_names.iter().zip(&info.y_dummy).filter(|(_, d)| **d).map(|(n, _)| n).collect();
    println!("iteration variables {:?}, dummy derivatives {dummies:?}", &info.y_names[n_x..]);
    assert!(dummies.iter().any(|n| *n == "der(fd.w_out)"), "{dummies:?}");
    assert!(info.y_dummy[..n_x].iter().all(|d| !d), "no state is a dummy derivative");
    let grid = OutputGrid { t0: 0.0, t_end: 3.0, dt: 0.5 };
    let steps = |o: &SolverOptions| {
        simulate(&built.jit, &built.info, o, grid, &mut []).expect("runs").stats.steps
    };
    let rtol = 1e-8;
    let base = SolverOptions { rtol, atol: rtol * 1e-2, ..Default::default() };
    let default = steps(&base);
    let left_out = steps(&SolverOptions { suppress_dummy_derivative_error: true, ..base.clone() });
    let tested = steps(&SolverOptions { suppress_dummy_derivative_error: false, ..base.clone() });
    println!("steps: default {default}, left out {left_out}, tested {tested}");
    assert_eq!(default, left_out);
    assert_ne!(default, tested);
}

/// An iteration variable that a state's rate is assigned from alone
/// (`der(v) := a`, a declared acceleration `a = der(v)` solved from a
/// nonlinear force balance) is the derivative of what IDA integrates, as a
/// dummy derivative is: the default leaves it out of the error test with
/// them, by the same rule (DESIGN.md §8.2), and keeps the states' and the
/// other iteration variables' test.
#[test]
fn an_iteration_variable_that_is_a_states_rate_is_left_out_with_the_dummy_derivatives() {
    use lsim_ir::component::build::{state, var};
    use lsim_ir::expr::der;
    let body = ComponentDef {
        name: "Test.Body".into(),
        params: vec![
            param("k", "s4/m2", 0.5, "how the drag grows with the acceleration"),
            param("r", "1/s", 1.0, "how fast it nears its top speed"),
            param("v_top", "m/s", 1.0, "its top speed"),
        ],
        vars: vec![
            state("v", "m/s", 0.0, "the speed"),
            state("x", "m", 0.0, "the distance"),
            var("a", "m/s2", "its acceleration"),
        ],
        equations: vec![
            eq(n("a"), der("v"), "its acceleration"),
            eq(der("x"), n("v"), "it moves with v"),
            eq(
                n("a") + n("k") * n("a") * n("a") * n("a"),
                n("r") * (n("v_top") - n("v")),
                "a force balance that does not solve for a",
            ),
        ],
        ..Default::default()
    };
    let built = common::build(&common::library(), &body, false);
    let n_x = lsim_ir::runtime::ModelFunctions::layout(&built.jit).n_x;
    let info = &built.info;
    let left_out: Vec<&String> =
        info.y_names.iter().zip(&info.y_dummy).filter(|(_, d)| **d).map(|(n, _)| n).collect();
    println!("iteration variables {:?}, left out {left_out:?}", &info.y_names[n_x..]);
    assert_eq!(left_out, ["a"], "{:?}", info.y_names);
    let grid = OutputGrid { t0: 0.0, t_end: 5.0, dt: 0.5 };
    let run =
        |o: &SolverOptions| simulate(&built.jit, &built.info, o, grid, &mut []).expect("runs");
    let rtol = 1e-8;
    let base = SolverOptions { rtol, atol: rtol * 1e-2, ..Default::default() };
    let default = run(&base);
    let tested = run(&SolverOptions { suppress_dummy_derivative_error: false, ..base.clone() });
    let (s_default, s_tested) = (default.stats.steps, tested.stats.steps);
    println!("steps: default {s_default}, a tested {s_tested}");
    assert!(s_default < s_tested, "{s_default} {s_tested}");
    let (va, vb) = (default.channel("v").unwrap(), tested.channel("v").unwrap());
    let worst = va.iter().zip(vb).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    assert!(worst < 1e-6, "{worst:e}");
}

/// An iteration variable whose equation loses its solution: `z² = 1 − t`
/// has two roots that meet at t = 1 s and none after. IDA's corrector
/// fails there; before, the run ended on SUNDIALS' message alone ("IDA
/// failed (SUNDIALS flag -4): … the corrector convergence failed"), which
/// names no equation. Now it names the variable and the equation that
/// decides it, and keeps SUNDIALS' words beside it.
#[test]
fn an_equation_that_loses_its_solution_is_named_where_the_integrator_fails() {
    use lsim_ir::component::build::{state, var};
    use lsim_ir::expr::der;
    let fold = ComponentDef {
        name: "Test.Fold".into(),
        params: vec![param("k", "1/s", 1.0, "how fast the roots close")],
        vars: vec![
            state("x", "1", 0.0, "integrates z"),
            lsim_ir::VarDecl { start: Some(c(1.0)), ..var("z", "1", "a root of z² = 1 − k t") },
        ],
        equations: vec![
            eq(der("x"), n("k") * n("z"), "x integrates z"),
            eq(n("z") * n("z"), c(1.0) - n("k") * Expr::Time, "z's two roots meet at 1 s"),
        ],
        ..Default::default()
    };
    let built = common::build(&common::library(), &fold, false);
    let grid = OutputGrid { t0: 0.0, t_end: 2.0, dt: 0.1 };
    for rtol in [1e-4, 1e-6, 1e-8] {
        let opts = SolverOptions { rtol, atol: rtol * 1e-2, ..Default::default() };
        let err = simulate(&built.jit, &built.info, &opts, grid, &mut []).map(|_| ()).unwrap_err();
        println!("rtol {rtol:e}: {err}");
        let SolveError::Integrator { t, message } = &err else { panic!("{err}") };
        assert!((0.9..1.0 + 1e-6).contains(t), "{err}");
        // SUNDIALS' corrector fails (1e-4, 1e-6), or no step longer than
        // the time's resolution passes (1e-8, the largest local error x's)
        assert!(message.contains("loses its solution"), "{err}");
        if message.contains("SUNDIALS flag") {
            assert!(message.contains("z, decided by the model: z's two roots meet"), "{err}");
        }
    }
}

/// An oscillator `x'' = a(t) − x` (x(0) = 0, x'(0) = 1) whose forcing is a
/// table read along time: 0 until `T_KINK`, then a ramp to `A_END` over
/// one second, then held. The run stops at the breakpoints without a
/// restart, so the step after `T_KINK` starts from the history of a
/// smooth swing at a high order (Adams to 12, BDF to 5) with x''' jumping.
const T_KINK: f64 = 10.3;
const A_END: f64 = 100.0;

fn swing() -> ComponentDef {
    use lsim_ir::component::build::state;
    use lsim_ir::expr::der;
    let profile = TableData {
        interpolation: Interpolation::Linear,
        ..TableData::new_1d(vec![0.0, T_KINK, T_KINK + 1.0], vec![0.0, 0.0, A_END])
            .with_outside(&[Outside::Clamp, Outside::Clamp])
            .with_units(&["s", ""])
    };
    ComponentDef {
        name: "Test.ForcedSwing".into(),
        params: vec![
            ParamDecl {
                default: ParamValue::Table(profile),
                ..param("a", "1", 0.0, "the forcing")
            },
            param("w2", "1/s2", 1.0, "the swing's rate squared"),
        ],
        vars: vec![state("x", "1", 0.0, "the swing"), state("v", "1/s", 1.0, "its rate")],
        equations: vec![
            eq(der("x"), n("v"), "x moves with v"),
            eq(
                der("v"),
                n("w2") * (lsim_ir::expr::table("a", vec![Expr::Time]) - n("x")),
                "forced",
            ),
        ],
        ..Default::default()
    }
}

/// The swing's exact `x(t)`: sin t, then the ramp's particular solution
/// plus the swing it carries, then the held force's.
fn swing_exact(t: f64) -> f64 {
    use lsim_ir::math::{cos, sin};
    if t <= T_KINK {
        return sin(t);
    }
    let k = A_END; // the ramp's slope, per second
    let (a, b) = (sin(T_KINK), cos(T_KINK) - k);
    let s = t.min(T_KINK + 1.0) - T_KINK;
    if t <= T_KINK + 1.0 {
        return k * s + a * cos(s) + b * sin(s);
    }
    let (x1, v1) = (k + a * cos(1.0) + b * sin(1.0), k - a * sin(1.0) + b * cos(1.0));
    let u = t - T_KINK - 1.0;
    A_END + (x1 - A_END) * cos(u) + v1 * sin(u)
}

/// CVODE needs no restart at such a kink: from the history of a smooth
/// stretch at a high order, its error test failing, it lowers the order
/// itself and, at order 1, reloads its history from the model (after
/// seven failures at one step it would stop: cvodes_impl.h's MXNEF), and
/// it crosses where IDA, whose iteration variable's slope jumps there,
/// cannot. The restart is IDA's alone: the run goes on to the exact
/// answer here with none.
#[test]
fn cvode_crosses_a_kink_in_its_forcing_without_a_restart() {
    let built = common::build(&common::library(), &swing(), false);
    let grid = OutputGrid { t0: 0.0, t_end: T_KINK + 3.0, dt: 0.1 };
    for method in [lsim_solve::Method::Adams, lsim_solve::Method::Bdf] {
        for rtol in [1e-6, 1e-8, 1e-10, 1e-12] {
            let opts = SolverOptions { rtol, atol: rtol * 1e-2, method, ..Default::default() };
            let run = simulate(&built.jit, &built.info, &opts, grid, &mut []).expect("runs");
            assert!(run.backend.contains("CVODE"), "{}", run.backend);
            let x = run.channel("x").unwrap();
            let worst = run
                .times
                .iter()
                .zip(x)
                .map(|(t, x)| (x - swing_exact(*t)).abs() / A_END)
                .fold(0.0, f64::max);
            println!(
                "{method:?} rtol {rtol:.0e}: {} steps, {} error test failures, x {worst:.1e} \
                 of its range off",
                run.stats.steps, run.stats.err_test_fails
            );
            // (right as the outside judge counts right: within 100 rtol)
            assert!(worst < 100.0 * rtol, "{method:?} at {rtol:e}: {worst:e}");
            assert!(
                !run.report.notes.iter().any(|n| n.contains("error test failed")),
                "{:?}",
                run.report.notes
            );
        }
    }
}
