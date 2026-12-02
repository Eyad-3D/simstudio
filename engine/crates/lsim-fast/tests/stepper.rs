//! The fast-mode stepper against exact answers, on hand-written models
//! (test doubles of the compiled inverse model): convergence order, stiff
//! components, iteration variables, a wrong Jacobian, limit flags, events
//! and a sampled block.

use lsim_fast::{
    BoundBlock, FastError, FastOptions, FastProblem, FastSolver, FixedMethod, LimitSite,
    PointSolver, RosenbrockW, Term, Trace, WhenInfo, run,
};
use lsim_ir::prepared::Direction;
use lsim_ir::runtime::{DiscreteBlock, EvalInput, Layout, ModelFunctions};

type Fun = Box<dyn Fn(&EvalInput<'_>, &mut [f64]) + Send + Sync>;
type WhenFun = Box<dyn Fn(&EvalInput<'_>, &[f64], &mut [f64]) + Send + Sync>;

/// A model given by closures; the Jacobian-vector product by central
/// differences, optionally scaled (a deliberately wrong Jacobian).
struct Doubled {
    layout: Layout,
    f: Fun,
    vars: Fun,
    roots: Fun,
    when: Option<WhenFun>,
    y0: Vec<f64>,
    d0: Vec<f64>,
    jac_scale: f64,
}

impl Doubled {
    fn new(n_x: usize, n_z: usize, n_u: usize, n_vars: usize, f: Fun, vars: Fun) -> Self {
        Doubled {
            layout: Layout { n_x, n_z, n_u, n_vars, n_work: 1, ..Default::default() },
            f,
            vars,
            roots: Box::new(|_, _| {}),
            when: None,
            y0: vec![0.0; n_x + n_z],
            d0: vec![],
            jac_scale: 1.0,
        }
    }
}

impl ModelFunctions for Doubled {
    fn layout(&self) -> &Layout {
        &self.layout
    }
    fn residual(&self, inp: &EvalInput<'_>, _w: &mut [f64], out: &mut [f64]) {
        (self.f)(inp, out)
    }
    fn jvp(&self, inp: &EvalInput<'_>, v: &[f64], _w: &mut [f64], out: &mut [f64]) {
        let n = inp.y.len();
        let scale = inp.y.iter().fold(1.0f64, |m, x| m.max(x.abs()));
        let eps = 1e-6 * scale;
        let mut yp = inp.y.to_vec();
        let mut ym = inp.y.to_vec();
        for i in 0..n {
            yp[i] += eps * v[i];
            ym[i] -= eps * v[i];
        }
        let mut fp = vec![0.0; n];
        let mut fm = vec![0.0; n];
        (self.f)(&EvalInput { y: &yp, ..*inp }, &mut fp);
        (self.f)(&EvalInput { y: &ym, ..*inp }, &mut fm);
        for i in 0..n {
            out[i] = self.jac_scale * (fp[i] - fm[i]) / (2.0 * eps);
        }
    }
    fn roots(&self, inp: &EvalInput<'_>, _w: &mut [f64], out: &mut [f64]) {
        (self.roots)(inp, out)
    }
    fn vars(&self, inp: &EvalInput<'_>, _w: &mut [f64], out: &mut [f64]) {
        (self.vars)(inp, out)
    }
    fn when(&self, inp: &EvalInput<'_>, fired: &[f64], _w: &mut [f64], d_out: &mut [f64]) {
        if let Some(w) = &self.when {
            w(inp, fired, d_out)
        }
    }
    fn start(&self, _p: &[f64], y0: &mut [f64], d0: &mut [f64]) {
        y0.copy_from_slice(&self.y0);
        d0.copy_from_slice(&self.d0);
    }
}

/// x' = -λ (x - v(t)) with v the prescribed input; vars = [x, v].
fn relaxation(lambda: f64) -> Doubled {
    let mut m = Doubled::new(
        1,
        0,
        2,
        2,
        Box::new(move |i, out| out[0] = -lambda * (i.y[0] - i.u[0])),
        Box::new(|i, out| {
            out[0] = i.y[0];
            out[1] = i.u[0];
        }),
    );
    m.y0 = vec![1.0];
    m
}

/// The exact answer of `relaxation` for v = c0 + c1 t, x(0) = 1.
fn relaxation_exact(lambda: f64, c0: f64, c1: f64, t: f64) -> f64 {
    let xp = |t: f64| (c0 + c1 * t) - c1 / lambda;
    xp(t) + (1.0 - xp(0.0)) * lsim_ir::math::exp(-lambda * t)
}

fn last(r: &lsim_fast::FastResult, j: usize) -> f64 {
    let n = r.names.len();
    r.values[(r.times.len() - 1) * n + j]
}

#[test]
fn ros34pw2_converges_at_third_order() {
    let lambda = 0.7;
    let model = relaxation(lambda);
    let trace = Trace::new(vec![0.0, 4.0], vec![2.0, 2.0 + 4.0 * 1.5]).unwrap();
    let exact = relaxation_exact(lambda, 2.0, 1.5, 4.0);
    let mut errs = vec![];
    for h in [0.5, 0.25, 0.125] {
        let o = FastOptions { step: h, ..Default::default() };
        let r = RosenbrockW.run(&model, &[], std::slice::from_ref(&trace), &o).unwrap();
        errs.push((last(&r, 0) - exact).abs());
    }
    let orders: Vec<f64> =
        errs.windows(2).map(|w| lsim_ir::math::ln(w[0] / w[1]) / std::f64::consts::LN_2).collect();
    println!("errors {errs:?}, orders {orders:?}");
    for o in &orders {
        assert!((2.7..3.5).contains(o), "observed order {o}: {errs:?}");
    }
    // implicit Euler is first order
    let mut e1 = vec![];
    for h in [0.5, 0.25] {
        let o =
            FastOptions { step: h, method: FixedMethod::LinearImplicitEuler, ..Default::default() };
        let r = RosenbrockW.run(&model, &[], std::slice::from_ref(&trace), &o).unwrap();
        e1.push((last(&r, 0) - exact).abs());
    }
    let o1 = lsim_ir::math::ln(e1[0] / e1[1]) / std::f64::consts::LN_2;
    assert!((0.8..1.3).contains(&o1), "implicit Euler order {o1}");
}

#[test]
fn a_wrong_jacobian_keeps_the_order() {
    // a W-method: any matrix in place of the Jacobian keeps order 3
    let lambda = 0.7;
    let mut model = relaxation(lambda);
    model.jac_scale = 1.6;
    let trace = Trace::new(vec![0.0, 4.0], vec![2.0, 8.0]).unwrap();
    let exact = relaxation_exact(lambda, 2.0, 1.5, 4.0);
    let mut errs = vec![];
    for h in [0.25, 0.125, 0.0625] {
        let o = FastOptions { step: h, ..Default::default() };
        let r = RosenbrockW.run(&model, &[], std::slice::from_ref(&trace), &o).unwrap();
        errs.push((last(&r, 0) - exact).abs());
    }
    let orders: Vec<f64> =
        errs.windows(2).map(|w| lsim_ir::math::ln(w[0] / w[1]) / std::f64::consts::LN_2).collect();
    println!("wrong Jacobian: errors {errs:?}, orders {orders:?}");
    for o in &orders {
        assert!((2.6..3.6).contains(o), "observed order {o}: {errs:?}");
    }
}

#[test]
fn a_stiff_component_is_damped_at_one_second_steps() {
    // an RC-like pole at -10 000 1/s stepped at 1 s: L-stability gives the
    // quasi-static answer, no ringing
    let lambda = 1e4;
    let model = relaxation(lambda);
    let trace = Trace::new(vec![0.0, 10.0, 20.0], vec![0.0, 50.0, 50.0]).unwrap();
    let r = RosenbrockW
        .run(&model, &[], std::slice::from_ref(&trace), &FastOptions::default())
        .unwrap();
    let x = r.channel("v[0]").unwrap();
    let v = r.channel("v[1]").unwrap();
    for k in 2..r.times.len() {
        // x = v - c1/λ on the ramp, x = v once it is flat (to 1e-6 relative)
        let lag = if r.times[k] <= 10.0 { 5.0 / lambda } else { 0.0 };
        assert!(
            (x[k] - (v[k] - lag)).abs() < 1e-3,
            "t = {}: x = {} v = {}",
            r.times[k],
            x[k],
            v[k]
        );
    }
    assert!(r.report.max_error.is_finite());
}

/// x' = -z, 0 = z + z³ - x (an iteration variable from a cubic); vars = [x, z, g].
fn cubic_dae() -> Doubled {
    let mut m = Doubled::new(
        1,
        1,
        2,
        3,
        Box::new(|i, out| {
            let (x, z) = (i.y[0], i.y[1]);
            out[0] = -z + 0.1 * i.u[0];
            out[1] = z + z * z * z - x;
        }),
        Box::new(|i, out| {
            let (x, z) = (i.y[0], i.y[1]);
            out[0] = x;
            out[1] = z;
            out[2] = z + z * z * z - x;
        }),
    );
    m.y0 = vec![2.0, 0.0];
    m
}

/// The reduced ODE x' = -z(x) + 0.1 u by RK4 with tiny steps.
fn cubic_reference(t_end: f64, u: impl Fn(f64) -> f64) -> f64 {
    let z_of = |x: f64| {
        let mut z = x.signum() * lsim_ir::math::pow(x.abs(), 1.0 / 3.0);
        for _ in 0..60 {
            let g = z + z * z * z - x;
            z -= g / (1.0 + 3.0 * z * z);
        }
        z
    };
    let f = |t: f64, x: f64| -z_of(x) + 0.1 * u(t);
    let n = 40_000;
    let h = t_end / n as f64;
    let mut x = 2.0;
    for k in 0..n {
        let t = k as f64 * h;
        let k1 = f(t, x);
        let k2 = f(t + 0.5 * h, x + 0.5 * h * k1);
        let k3 = f(t + 0.5 * h, x + 0.5 * h * k2);
        let k4 = f(t + h, x + h * k3);
        x += h / 6.0 * (k1 + 2.0 * k2 + 2.0 * k3 + k4);
    }
    x
}

#[test]
fn iteration_variables_are_solved_at_every_point() {
    let model = cubic_dae();
    let trace = Trace::new(vec![0.0, 4.0], vec![0.0, 8.0]).unwrap();
    let reference = cubic_reference(4.0, |t| 2.0 * t);
    let mut errs = vec![];
    for h in [0.5, 0.25, 0.125] {
        let o = FastOptions { step: h, ..Default::default() };
        let r = RosenbrockW.run(&model, &[], std::slice::from_ref(&trace), &o).unwrap();
        errs.push((last(&r, 0) - reference).abs());
        // every recorded point satisfies the algebraic equation, to the
        // Newton tolerance (relative to z, which is about 1 here)
        let g = r.channel("v[2]").unwrap();
        for (k, gk) in g.iter().enumerate() {
            assert!(gk.abs() < 10.0 * o.newton_tol, "g = {gk} at t = {}", r.times[k]);
        }
        assert_eq!(r.report.n_z, 1);
    }
    // a tighter Newton tolerance gives a tighter consistency
    let o = FastOptions { step: 0.25, newton_tol: 1e-12, ..Default::default() };
    let r = RosenbrockW.run(&model, &[], std::slice::from_ref(&trace), &o).unwrap();
    for gk in r.channel("v[2]").unwrap() {
        assert!(gk.abs() < 1e-11, "g = {gk}");
    }
    let orders: Vec<f64> =
        errs.windows(2).map(|w| lsim_ir::math::ln(w[0] / w[1]) / std::f64::consts::LN_2).collect();
    println!("DAE: errors {errs:?}, orders {orders:?}");
    for o in &orders {
        assert!((2.5..3.6).contains(o), "observed order {o}: {errs:?}");
    }
}

#[test]
fn limits_are_flagged_where_the_value_leaves_its_band() {
    // a purely algebraic model: x = v(t), band [-1, 2]
    let model = Doubled::new(
        0,
        0,
        2,
        3,
        Box::new(|_, _| {}),
        Box::new(|i, out| {
            out[0] = i.u[0];
            out[1] = -1.0;
            out[2] = 2.0;
        }),
    );
    let trace = Trace::new(vec![0.0, 4.0, 6.0, 10.0], vec![0.0, 4.0, 4.0, -4.0]).unwrap();
    let site = LimitSite {
        label: "'Motor': torque".into(),
        part: "motor".into(),
        value: Term::Var(0),
        lo: Term::Var(1),
        hi: Term::Var(2),
        unit: "N.m".into(),
    };
    let o = FastOptions { step: 1.0, ..Default::default() };
    let sites = [site];
    let traces = [trace];
    let mut p = FastProblem::new(&model, &[], &traces, &o);
    p.limits = &sites;
    let r = run(&p, &mut []).unwrap();
    assert_eq!(r.flags.len(), 2, "{:?}", r.flags);
    let up = &r.flags[0];
    assert!(
        up.upper && (up.t_start - 2.0).abs() < 1e-12 && (up.t_end - 7.0).abs() < 1e-12,
        "{up:?}"
    );
    assert!((up.worst_excess - 2.0).abs() < 1e-12);
    let down = &r.flags[1];
    assert!(!down.upper && (down.t_start - 8.5).abs() < 1e-12 && down.t_end == 10.0, "{down:?}");
    assert!((down.worst_excess - 3.0).abs() < 1e-12);
}

#[test]
fn a_zero_crossing_is_located_and_its_clause_runs() {
    // x' = 1 + d, x(0) = 0; when x >= 2.5 then d := 1  ->  x(4) = 2.5 + 2 * 1.5
    let mut m = Doubled::new(
        1,
        0,
        2,
        2,
        Box::new(|i, out| out[0] = 1.0 + i.d[0]),
        Box::new(|i, out| {
            out[0] = i.y[0];
            out[1] = i.d[0];
        }),
    );
    m.layout.n_d = 1;
    m.layout.n_roots = 1;
    m.layout.n_whens = 1;
    m.d0 = vec![0.0];
    m.roots = Box::new(|i, out| out[0] = i.y[0] - 2.5);
    m.when = Some(Box::new(|_, fired, d| {
        if fired[0] != 0.0 {
            d[0] = 1.0;
        }
    }));
    let traces = [Trace::new(vec![0.0, 4.0], vec![0.0, 0.0]).unwrap()];
    let o = FastOptions::default();
    let whens = [WhenInfo {
        crossing: 0,
        direction: Direction::Rising,
        strict: false,
        label: "'Brake': engages".into(),
    }];
    let mut p = FastProblem::new(&m, &[], &traces, &o);
    p.whens = &whens;
    let r = run(&p, &mut []).unwrap();
    assert_eq!(r.events.len(), 1, "{:?}", r.events);
    assert!((r.events[0].t - 2.5).abs() < 1e-9, "{:?}", r.events);
    assert!((last(&r, 0) - 5.5).abs() < 1e-9, "x(4) = {}", last(&r, 0));
    // the output interval [2, 3] holds both sides of the event
    let d = r.column(&r.max, 1);
    assert_eq!(d[3], 1.0);
    let dmin = r.column(&r.min, 1);
    assert_eq!(dmin[3], 0.0);
}

/// How often each clause fires on [`cubic_dae`], whose z falls from 1 over
/// 4 s: clause 0 at `c`, clause 1 a `gap` below it (None: far below, never),
/// falling on z less its level or rising on the negative, strict or not;
/// and z at the end.
fn crossings(c: f64, gap: Option<f64>, dir: Direction, strict: bool, h: f64) -> ([usize; 2], f64) {
    let mut m = cubic_dae();
    m.layout.n_d = 2;
    m.layout.n_roots = 2;
    m.layout.n_whens = 2;
    m.d0 = vec![0.0, 0.0];
    let below = gap.unwrap_or(1e9);
    let s = if dir == Direction::Falling { 1.0 } else { -1.0 };
    m.roots = Box::new(move |i, out| {
        out[0] = s * (i.y[1] - c);
        out[1] = s * (i.y[1] - (c - below));
    });
    m.when = Some(Box::new(|_, fired, d| {
        for k in 0..2 {
            if fired[k] != 0.0 {
                d[k] = 1.0;
            }
        }
    }));
    let traces = [Trace::new(vec![0.0, 4.0], vec![0.0, 0.0]).unwrap()];
    let o = FastOptions { step: h, ..Default::default() };
    let w = |k: usize| WhenInfo { crossing: k, direction: dir, strict, label: format!("{k}") };
    let whens = [w(0), w(1)];
    let mut p = FastProblem::new(&m, &[], &traces, &o);
    p.whens = &whens;
    let r = run(&p, &mut []).unwrap();
    let n = |k: usize| r.events.iter().filter(|e| e.when == k).count();
    ([n(0), n(1)], last(&r, 1))
}

/// A crossing the step locates fires, once, whatever the point solved again
/// reads there: two solves of one point agree to the Newton tolerance only,
/// and at its crossing a value is as near zero as that. (Before: of 2 000
/// levels 118 to 191 were lost, the step accepted whole with the condition
/// already true, and at non-strict clauses 81 fired twice.)
#[test]
fn a_located_crossing_fires_once_at_every_level() {
    for dir in [Direction::Falling, Direction::Rising] {
        for strict in [true, false] {
            for h in [0.01, 0.1, 0.5] {
                for k in 0..400 {
                    let c = 0.2 + 0.75 * k as f64 / 400.0;
                    let ([n, _], z) = crossings(c, None, dir, strict, h);
                    if z < c {
                        assert_eq!(n, 1, "{dir:?} strict {strict} step {h} level {c}");
                    }
                }
            }
        }
    }
}

/// Two clauses whose crossings are closer than the solve's tolerance both
/// fire, each once, and the run does not chatter between them.
#[test]
fn crossings_closer_than_the_solves_tolerance_both_fire_once() {
    for gap in [0.0, 1e-16, 1e-14, 1e-12, 1e-11, 1e-10, 1e-9, 1e-6] {
        for k in 0..200 {
            let c = 0.2 + 0.75 * k as f64 / 200.0;
            let ([n0, n1], z) = crossings(c, Some(gap), Direction::Falling, true, 0.1);
            if z < c - gap {
                assert_eq!([n0, n1], [1, 1], "gap {gap} level {c}");
            }
        }
    }
}

/// A latch between two levels that turns x' round, many times a step: every
/// event is found, once, at its exact time (the x between the levels is
/// crossed at speed 1). A crossing that went back for good is found again in
/// the same step: one taken as passed for the step would stop at the first
/// (1 and 1 events for 10).
#[test]
fn a_latch_fires_at_every_level_in_its_order() {
    let x = |z: f64| z + z * z * z;
    for (h, d) in [(0.5, 0.1), (0.5, 0.02), (0.1, 0.005), (0.01, 0.0012)] {
        for k in 0..100 {
            let lo = 0.3 + 0.5 * k as f64 / 100.0;
            let hi = lo + d;
            let mut m = Doubled::new(
                1,
                1,
                2,
                2,
                Box::new(|i, out| {
                    out[0] = 1.0 - 2.0 * i.d[0];
                    out[1] = i.y[1] + i.y[1] * i.y[1] * i.y[1] - i.y[0];
                }),
                Box::new(|i, out| {
                    out[0] = i.y[0];
                    out[1] = i.y[1];
                }),
            );
            m.layout.n_d = 1;
            m.layout.n_roots = 2;
            m.layout.n_whens = 2;
            m.d0 = vec![0.0];
            m.y0 = vec![x(lo), lo];
            m.roots = Box::new(move |i, out| {
                out[0] = i.y[1] - hi;
                out[1] = i.y[1] - lo;
            });
            m.when = Some(Box::new(|_, fired, d| {
                if fired[0] != 0.0 {
                    d[0] = 1.0;
                }
                if fired[1] != 0.0 {
                    d[0] = 0.0;
                }
            }));
            let t_end = 3.0 * h;
            let traces = [Trace::new(vec![0.0, t_end], vec![0.0, 0.0]).unwrap()];
            let o = FastOptions { step: h, ..Default::default() };
            let w = |crossing, direction, strict| WhenInfo {
                crossing,
                direction,
                strict,
                label: String::new(),
            };
            let whens = [w(0, Direction::Rising, false), w(1, Direction::Falling, true)];
            let mut p = FastProblem::new(&m, &[], &traces, &o);
            p.whens = &whens;
            let r = run(&p, &mut []).unwrap();
            let swing = x(hi) - x(lo);
            assert_eq!(r.events.len(), (t_end / swing) as usize, "step {h} levels {lo} {hi}");
            for (j, e) in r.events.iter().enumerate() {
                assert_eq!(e.when, j % 2, "step {h} levels {lo} {hi}");
                let exact = swing * (j + 1) as f64;
                assert!((e.t - exact).abs() < 1e-8, "{} for {exact} at {lo} {hi}", e.t);
            }
        }
    }
}

/// Two clauses that undo each other at one instant: the first sets a latch
/// at x = 1, which takes its own reading `jump` back, under the second's
/// level (`band` under the first's), and the second clears it. No state
/// holds there, so the run must stop with events that keep firing, however
/// the first's reading lands when the latch is cleared again (exactly 0, or
/// just either side of it). Taken as passed, the first clause could never
/// fire again and the run ended with the latch clear past its level.
#[test]
fn clauses_that_undo_each_other_stop_the_run() {
    for (jump, band) in [(2e-3, 1e-3), (1.0, 0.5)] {
        for off in [0.0, 1e-13, -1e-13, 1e-9, -1e-9] {
            for h in [0.01, 0.1, 0.37] {
                let mut m = Doubled::new(
                    1,
                    0,
                    2,
                    2,
                    Box::new(|_, out| out[0] = 1.0),
                    Box::new(|i, out| {
                        out[0] = i.y[0];
                        out[1] = i.d[0];
                    }),
                );
                m.layout.n_d = 2;
                m.layout.n_roots = 2;
                m.layout.n_whens = 2;
                m.d0 = vec![0.0, 0.0];
                m.roots = Box::new(move |i, out| {
                    // (once cleared, near its level the first reads `off`:
                    // where a solve puts it back, by its tolerance)
                    let g = i.y[0] - 1.0;
                    let first = if i.d[1] != 0.0 && g.abs() < 1e-6 { off } else { g };
                    out[0] = first - jump * i.d[0];
                    out[1] = g - jump * i.d[0] + band;
                });
                m.when = Some(Box::new(|_, fired, d| {
                    if fired[0] != 0.0 {
                        d[0] = 1.0;
                    }
                    if fired[1] != 0.0 {
                        d[0] = 0.0;
                        d[1] = 1.0;
                    }
                }));
                let traces = [Trace::new(vec![0.0, 2.0], vec![0.0, 0.0]).unwrap()];
                let o = FastOptions { step: h, ..Default::default() };
                let w = |crossing, direction| WhenInfo {
                    crossing,
                    direction,
                    strict: true,
                    label: format!("clause {crossing}"),
                };
                let whens = [w(0, Direction::Rising), w(1, Direction::Falling)];
                let mut p = FastProblem::new(&m, &[], &traces, &o);
                p.whens = &whens;
                match run(&p, &mut []) {
                    Err(FastError::NoConvergence { what, t }) => {
                        assert!(what.contains("events keep firing"), "{what}");
                        assert!((t - 1.0).abs() < 1e-5, "at {t}");
                    }
                    other => panic!(
                        "jump {jump} offset {off} step {h}: {:?}",
                        other.map(|r| (r.events.len(), last(&r, 1)))
                    ),
                }
            }
        }
    }
}

/// The limit sites read the residual a point's solve ended on; where the
/// solver was moved since (put back, or a solve that failed) they evaluate it.
#[test]
fn the_sites_of_a_solved_point_do_not_evaluate_it_again() {
    let m = cubic_dae();
    let site = |k: usize| LimitSite {
        label: "v".into(),
        part: "p".into(),
        value: Term::Var(k),
        lo: Term::Const(-2.0),
        hi: Term::Const(2.0),
        unit: "1".into(),
    };
    let limits = [site(0), site(1)];
    let mut s =
        PointSolver::new(&m, &[], &[], vec![1.0, 1.0], vec![], &[], &[], &limits, &[], 1e-10);
    let mark = s.save();
    s.solve(&[]).unwrap();
    let n = s.stats.residuals;
    s.sites();
    assert_eq!(s.stats.residuals, n);
    // only the wanted ones are read, the others left as they are
    let mut x = [[7.0; 3]; 2];
    s.sites_into(&mut x, &mut |k| k == 1);
    assert_eq!(x[0], [7.0; 3]);
    assert_eq!(x[1], s.sites()[1]);
    s.restore(mark);
    s.sites();
    assert_eq!(s.stats.residuals, n + 1);
}

/// A run that goes on from another's end is given its conditions: a clause
/// on the input's slope (u' >= 1) that becomes true between the two fires at
/// the second run's first point, once, at its start; one true at the first
/// run's end already does not fire again; and with no conditions given none
/// fires there (as at a run of its own).
#[test]
fn a_run_goes_on_from_anothers_conditions() {
    let model = || {
        let mut m = Doubled::new(
            1,
            0,
            2,
            2,
            Box::new(|i, out| out[0] = 1.0 + i.d[0]),
            Box::new(|i, out| {
                out[0] = i.y[0];
                out[1] = i.d[0];
            }),
        );
        m.layout.n_d = 1;
        m.layout.n_roots = 1;
        m.layout.n_whens = 1;
        m.d0 = vec![0.0];
        m.roots = Box::new(|i, out| out[0] = i.u[1] - 1.0);
        m.when = Some(Box::new(|_, fired, d| {
            if fired[0] != 0.0 {
                d[0] = 1.0;
            }
        }));
        m
    };
    let whens = [WhenInfo {
        crossing: 0,
        direction: Direction::Rising,
        strict: false,
        label: "the slope".into(),
    }];
    let o = FastOptions::default();
    let go = |m: &Doubled, slope: f64, roots: Option<&[f64]>| {
        let traces = [Trace::new(vec![0.0, 2.0], vec![0.0, 2.0 * slope]).unwrap()];
        let mut p = FastProblem::new(m, &[], &traces, &o);
        p.whens = &whens;
        p.start_roots = roots;
        run(&p, &mut []).unwrap()
    };
    let first = go(&model(), 0.0, None);
    assert!(first.events.is_empty() && first.end_roots == [-1.0], "{:?}", first.end_roots);
    let next = |slope: f64, roots: Option<&[f64]>| {
        let mut m = model();
        m.y0 = first.end_y.clone();
        m.d0 = first.end_d.clone();
        go(&m, slope, roots)
    };
    // crossed between the two: fires at the start, and from there x' = 2
    let r = next(2.0, Some(&first.end_roots));
    assert_eq!(r.events.len(), 1, "{:?}", r.events);
    assert_eq!(r.events[0].t, 0.0);
    assert_eq!(r.end_d, [1.0]);
    assert!((last(&r, 0) - (2.0 + 4.0)).abs() < 1e-12, "{}", last(&r, 0));
    // not crossed: no event; no conditions: none at the start
    assert!(next(0.5, Some(&first.end_roots)).events.is_empty());
    assert!(next(2.0, None).events.is_empty());
    // true at the end already: no event
    let over = go(&model(), 2.0, None);
    assert!(over.events.is_empty() && over.end_roots[0] > 0.0);
    let mut m = model();
    m.y0 = over.end_y.clone();
    m.d0 = over.end_d.clone();
    assert!(go(&m, 3.0, Some(&over.end_roots)).events.is_empty());
}

fn point(m: &Doubled, y0: f64) -> PointSolver<'_> {
    PointSolver::new(m, &[], &[(0.0, 0.0)], vec![y0], vec![], &[], &[], &[], &[], 1e-10)
}

/// A battery of 100 V behind 0.5 ohm gives 1 kW at 10.56 A and at 189.4 A.
/// Started from the second, the point solver comes out on it; kept under the
/// maximum-power point (100 A, 5 kW) it finds the first, and a power past
/// the maximum has no answer.
#[test]
fn a_point_keeps_under_its_ceiling() {
    let m = Doubled::new(
        0,
        1,
        2,
        2,
        Box::new(|i, out| out[0] = (100.0 - 0.5 * i.y[0]) * i.y[0] - i.u[0]),
        Box::new(|i, out| (out[0], out[1]) = (i.y[0], 100.0)),
    );
    let root = 100.0 - f64::sqrt(8000.0);
    let far = point(&m, 180.0).save();
    let mut s = point(&m, 0.0);
    s.restore(far);
    s.solve(&[(1000.0, 0.0)]).unwrap();
    assert!((s.last_vars()[0] - (200.0 - root)).abs() < 1e-6, "{}", s.last_vars()[0]);
    let far = s.save();
    s.keep_under(0, 1);
    s.solve(&[(1000.0, 0.0)]).unwrap();
    assert!((s.last_vars()[0] - root).abs() < 1e-6, "{}", s.last_vars()[0]);
    s.restore(far);
    assert!(s.solve(&[(5001.0, 0.0)]).is_err());
}

/// Newton's method on e / sqrt(1 + e²) = 0, e = z - u, runs away from e past
/// 1: u = 20 is not reached from 0 (the last answer and the start), and is walked to;
/// with the walk off it has no answer, and the next solve starts where the
/// last one stood.
#[test]
fn a_point_too_far_for_newton_is_walked_to() {
    let m = Doubled::new(
        0,
        1,
        2,
        1,
        Box::new(|i, out| {
            let e = i.y[0] - i.u[0];
            out[0] = e / f64::sqrt(1.0 + e * e);
        }),
        Box::new(|i, out| out[0] = i.y[0]),
    );
    let mut s = point(&m, 0.0);
    s.walks = false;
    assert!(s.solve(&[(20.0, 0.0)]).is_err());
    assert_eq!(s.y(), [0.0]);
    s.walks = true;
    s.solve(&[(20.0, 0.0)]).unwrap();
    assert!((s.last_vars()[0] - 20.0).abs() < 1e-6, "{}", s.last_vars()[0]);
    assert_eq!(s.stats.walked, 1);
}

#[test]
fn an_event_at_a_steps_end_ends_the_step() {
    // x' = d, d = 1 while v > 0: v falls from 2 m/s to 0 at t = 2 s, a
    // step's end, and stays there; the clause clears d at 2 s exactly
    // (the crossing lands on the step's end: no step of no length follows,
    // which stopped the run with a singular step matrix)
    let mut m = Doubled::new(
        1,
        0,
        2,
        2,
        Box::new(|i, out| out[0] = i.d[0]),
        Box::new(|i, out| {
            out[0] = i.y[0];
            out[1] = i.d[0];
        }),
    );
    m.layout.n_d = 1;
    m.layout.n_roots = 1;
    m.layout.n_whens = 1;
    m.d0 = vec![1.0];
    m.roots = Box::new(|i, out| out[0] = i.u[0]);
    m.when = Some(Box::new(|_, fired, d| {
        if fired[0] != 0.0 {
            d[0] = 0.0;
        }
    }));
    let traces = [Trace::new(vec![0.0, 2.0, 3.0], vec![2.0, 0.0, 0.0]).unwrap()];
    let o = FastOptions::default();
    let whens = [WhenInfo {
        crossing: 0,
        direction: Direction::Falling,
        strict: false,
        label: "stops".into(),
    }];
    let mut p = FastProblem::new(&m, &[], &traces, &o);
    p.whens = &whens;
    let r = run(&p, &mut []).unwrap();
    assert_eq!(r.events.len(), 1, "{:?}", r.events);
    assert_eq!(r.events[0].t, 2.0, "{:?}", r.events);
    assert!((last(&r, 0) - 2.0).abs() < 1e-12, "x(3) = {}", last(&r, 0));
    // the value recorded at 2 s is the one just before the event there
    assert_eq!(r.channel("v[1]").unwrap(), [1.0, 1.0, 1.0, 0.0]);
}

/// Samples its input and holds it.
struct Hold {
    ticks: usize,
}

impl DiscreteBlock for Hold {
    fn name(&self) -> &str {
        "hold"
    }
    fn period(&self) -> f64 {
        1.0
    }
    fn init(&mut self, _t0: f64, inputs: &[f64], outputs: &mut [f64]) -> Result<(), String> {
        outputs[0] = inputs[0];
        Ok(())
    }
    fn tick(&mut self, _t: f64, inputs: &[f64], outputs: &mut [f64]) -> Result<(), String> {
        self.ticks += 1;
        outputs[0] = inputs[0];
        Ok(())
    }
}

#[test]
fn a_sampled_block_ticks_and_holds() {
    // x' = d with d the held x: x doubles every second
    let mut m = Doubled::new(
        1,
        0,
        2,
        1,
        Box::new(|i, out| out[0] = i.d[0]),
        Box::new(|i, out| out[0] = i.y[0]),
    );
    m.layout.n_d = 1;
    m.d0 = vec![0.0];
    m.y0 = vec![1.0];
    let traces = [Trace::new(vec![0.0, 3.0], vec![0.0, 0.0]).unwrap()];
    let o = FastOptions { step: 0.5, ..Default::default() };
    let p = FastProblem::new(&m, &[], &traces, &o);
    let mut blocks =
        [BoundBlock { block: Box::new(Hold { ticks: 0 }), inputs: vec![0], outputs: vec![0] }];
    let r = run(&p, &mut blocks).unwrap();
    assert!((last(&r, 0) - 8.0).abs() < 1e-12, "x(3) = {}", last(&r, 0));
    assert_eq!(r.report.block_changes, 2, "{:?}", r.report);
}

/// Where `∂g/∂z` is singular, the stop names what the equations leave
/// free: the iteration variable they do not determine, or the ones of
/// which they determine only a combination (it named nothing before).
#[test]
fn a_singular_jacobian_names_what_the_equations_leave_free() {
    let names: Vec<String> = ["x", "a", "b"].iter().map(|s| s.to_string()).collect();
    let trace = Trace::new(vec![0.0, 2.0], vec![1.0, 1.0]).unwrap();
    let o = FastOptions::default();
    let stop = |g: Fun| {
        let model = Doubled::new(1, 2, 2, 1, g, Box::new(|i, out| out[0] = i.y[0]));
        let mut p = FastProblem::new(&model, &[], std::slice::from_ref(&trace), &o);
        p.y_names = &names;
        run(&p, &mut []).unwrap_err().to_string()
    };
    // a + b = v twice over: only their sum is determined
    let e = stop(Box::new(|i, out| {
        out[0] = 0.0;
        out[1] = i.y[1] + i.y[2] - i.u[0];
        out[2] = 2.0 * (i.y[1] + i.y[2] - i.u[0]);
    }));
    let want = "is singular: the equations determine only a combination of a, b there";
    assert!(e.ends_with(want), "{e}");
    // b in no equation
    let e = stop(Box::new(|i, out| {
        out[0] = 0.0;
        out[1] = i.y[1] - i.u[0];
        out[2] = 3.0 * (i.y[1] - i.u[0]);
    }));
    assert!(e.ends_with("is singular: the equations do not determine b there"), "{e}");
}

#[test]
fn mismatched_inputs_are_refused() {
    let model = relaxation(1.0);
    let o = FastOptions::default();
    let err = RosenbrockW.run(&model, &[], &[], &o).unwrap_err();
    assert!(matches!(err, FastError::Inputs(_)), "{err}");
    let bad = Trace { t: vec![0.0, 0.0], value: vec![1.0, 1.0] };
    let err = RosenbrockW.run(&model, &[], &[bad], &o).unwrap_err();
    assert!(matches!(err, FastError::Trace(_)), "{err}");
}

#[test]
fn means_are_exact_for_cubics() {
    // vars = v(t)^3 on a linear trace: Simpson's rule is exact for cubics
    let model = Doubled::new(
        0,
        0,
        2,
        1,
        Box::new(|_, _| {}),
        Box::new(|i, out| out[0] = i.u[0] * i.u[0] * i.u[0]),
    );
    let traces = [Trace::new(vec![0.0, 4.0], vec![1.0, 9.0]).unwrap()];
    let o = FastOptions { step: 2.0, ..Default::default() };
    let r = RosenbrockW.run(&model, &[], &traces, &o).unwrap();
    // mean of (1 + 2t)^3 over [0, 2] = ((5^4 - 1^4) / 8) / 2
    let mean = r.column(&r.mean, 0);
    assert!((mean[1] - (625.0 - 1.0) / 16.0).abs() < 1e-9, "{mean:?}");
    assert_eq!(r.column(&r.max, 0)[1], 125.0);
}
