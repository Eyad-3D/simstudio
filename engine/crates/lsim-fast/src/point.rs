//! One instant of an inverse model at a time (lsim-lap's `point()`): the
//! algebraic equations solved for the iteration variables at given inputs
//! (the prescribed speed and its slope) and parameters, with the states held
//! where the solver was started (a lap is quasi-steady: the battery's charge
//! and the energies do not move within one point), and every limit site
//! evaluated there.
//!
//! The solve is the fast-mode stepper's (`stepper::Stepper::solve_z`):
//! Newton's method on the explicit inverse of `∂g/∂z`, kept between solves
//! and updated by Broyden's method, fresh derivatives where it converges
//! slowly; each solve starts from the last one's answer (a lap solver's
//! points follow each other), and where that fails, once more from the
//! consistent start with fresh derivatives, and then walked to: the inputs
//! moved from the consistent start's to the point's, each step started from
//! the last, halved where it fails. The modes are then set from
//! their relations and the solve repeated while one changes. A point that
//! does not solve is an error, never a value: the lap solver reads it as a
//! point the car cannot reach.
//!
//! The equations can have more than one answer (a battery gives one power at
//! two currents). An answer on the wrong side of a ceiling
//! ([`PointSolver::keep_under`]: the current past the battery's
//! maximum-power point) counts as a start that failed.

use crate::limits::{self, DerSrc, LimitSite};
use crate::lu::Lu;
use lsim_ir::runtime::{EvalInput, ModelFunctions};

const MAX_NEWTON: usize = 30;
const MAX_MODE_ROUNDS: usize = 5;
/// the walk's shortest step, of the way from the start's inputs
const MIN_WALK: f64 = 1.0 / 64.0;
/// an answer this much past its ceiling, relative, is still at it
const CEILING_TOL: f64 = 1e-9;
/// an iteration variable this many times its size has run away (the stepper's RUNAWAY)
const RUNAWAY: f64 = 1e10;

/// Counts of the work done.
#[derive(Clone, Copy, Debug, Default)]
pub struct PointStats {
    /// solves asked for
    pub solves: usize,
    /// of them, solved again from the consistent start
    pub cold: usize,
    /// of them, walked to
    pub walked: usize,
    /// of them, not solved
    pub failed: usize,
    /// Newton iterations
    pub iterations: usize,
    /// residual evaluations
    pub residuals: usize,
    /// refreshes of `∂g/∂z`
    pub refreshes: usize,
}

/// The solver of one instant at a time.
pub struct PointSolver<'a> {
    m: &'a dyn ModelFunctions,
    p: Vec<f64>,
    nx: usize,
    nz: usize,
    y: Vec<f64>,
    d: Vec<f64>,
    u: Vec<f64>,
    u_ref: Vec<f64>,
    y_ref: Vec<f64>,
    d_ref: Vec<f64>,
    nom: Vec<f64>,
    zmag: Vec<f64>,
    hinv: Vec<f64>,
    valid: bool,
    work: Vec<f64>,
    out: Vec<f64>,
    /// whether `out` is the residual where the solver stands (a solve ends
    /// on it, so the limit sites need not evaluate it again)
    evaluated: bool,
    /// whether `vars` are read where the solver stands
    read: bool,
    jv: Vec<f64>,
    jo: Vec<f64>,
    /// the model's Jacobian values, in its sparsity's order (empty: it has
    /// none, and `jv`, `jo` take the directional derivatives instead)
    jac: Vec<f64>,
    dz: Vec<f64>,
    sz: Vec<f64>,
    g_old: Vec<f64>,
    hy: Vec<f64>,
    block: Vec<f64>,
    lu: Lu,
    warm: (Vec<f64>, Vec<f64>),
    d_new: Vec<f64>,
    inputs: Vec<(usize, u8)>,
    vars: Vec<f64>,
    /// the variables of an answer before it is taken
    trial: Vec<f64>,
    limits: &'a [LimitSite],
    ders: &'a [Option<DerSrc>],
    ceilings: Vec<(usize, usize)>,
    tol: f64,
    /// whether a point not reached from the last answer or the start is
    /// walked to (costly where it has no answer)
    pub walks: bool,
    /// the work done so far
    pub stats: PointStats,
}

/// Where a point solver stands ([`PointSolver::save`]).
#[derive(Clone)]
pub struct PointMark {
    y: Vec<f64>,
    d: Vec<f64>,
    d_ref: Vec<f64>,
    hinv: Vec<f64>,
    zmag: Vec<f64>,
    valid: bool,
}

impl<'a> PointSolver<'a> {
    /// A solver started at the consistent point `y0`, `d0` (its states are
    /// held there) of the prescribed variables at `start` (value, slope),
    /// with parameters `p`; `inputs` as
    /// [`crate::FastProblem::inputs`] (empty: a value and a slope per
    /// prescribed variable, in order); `y_nominal` each entry's size
    /// (empty: 1).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        m: &'a dyn ModelFunctions,
        p: &[f64],
        start: &[(f64, f64)],
        y0: Vec<f64>,
        d0: Vec<f64>,
        y_nominal: &[f64],
        inputs: &[(usize, u8)],
        limits: &'a [LimitSite],
        ders: &'a [Option<DerSrc>],
        newton_tol: f64,
    ) -> Self {
        let l = *m.layout();
        let (nx, nz, ny) = (l.n_x, l.n_z, l.n_y());
        let nom: Vec<f64> =
            (0..ny).map(|i| y_nominal.get(i).copied().unwrap_or(1.0).abs().max(1e-300)).collect();
        let zmag = (0..nz).map(|k| y0[nx + k].abs().max(nom[nx + k])).collect();
        let inputs = if inputs.is_empty() {
            (0..l.n_u).map(|j| (j / 2, (j % 2) as u8)).collect()
        } else {
            inputs.to_vec()
        };
        let mut s = PointSolver {
            m,
            p: p.to_vec(),
            nx,
            nz,
            y: y0.clone(),
            d: d0.clone(),
            u: vec![0.0; l.n_u],
            u_ref: vec![],
            y_ref: y0,
            d_ref: d0,
            nom,
            zmag,
            hinv: vec![0.0; nz * nz],
            valid: false,
            work: vec![0.0; l.n_work],
            out: vec![0.0; ny],
            evaluated: false,
            read: false,
            jv: vec![0.0; ny],
            jo: vec![0.0; ny],
            jac: vec![0.0; m.sparsity().map_or(0, |s| s.row_idx.len())],
            dz: vec![0.0; nz],
            sz: vec![0.0; nz],
            g_old: vec![0.0; nz],
            hy: vec![0.0; nz],
            block: vec![0.0; nz * nz],
            lu: Lu::new(nz),
            warm: (vec![0.0; ny], vec![0.0; l.n_d]),
            d_new: vec![0.0; l.n_d],
            inputs,
            vars: vec![0.0; l.n_vars],
            trial: vec![0.0; l.n_vars],
            limits,
            ders,
            ceilings: vec![],
            tol: newton_tol,
            walks: true,
            stats: PointStats::default(),
        };
        let mut u_ref = vec![0.0; s.inputs.len()];
        fill_inputs(&s.inputs, start, &mut u_ref);
        s.u_ref = u_ref;
        s
    }

    /// An answer with variable `value` above variable `ceiling` is not taken
    /// from now on: another start is tried, and with none left the point has
    /// no answer.
    pub fn keep_under(&mut self, value: usize, ceiling: usize) {
        self.ceilings.push((value, ceiling));
    }

    /// The states and iteration variables it holds (`y = [x; z]`).
    pub fn y(&self) -> &[f64] {
        &self.y
    }

    /// The discrete values.
    pub fn d(&self) -> &[f64] {
        &self.d
    }

    /// Sets discrete value `i` from now on (and in the start it falls back
    /// to, which would otherwise put the old value back where the solve
    /// fails from here).
    pub fn set_discrete(&mut self, i: usize, value: f64) {
        if i < self.d.len() && (self.d[i] != value || self.d_ref[i] != value) {
            self.d[i] = value;
            self.d_ref[i] = value;
            self.valid = false;
            self.evaluated = false;
            self.read = false;
        }
    }

    /// Where the solver stands (its next solve starts there): given to
    /// [`Self::restore`], as if what came between had not been solved.
    pub fn save(&self) -> PointMark {
        PointMark {
            y: self.y.clone(),
            d: self.d.clone(),
            d_ref: self.d_ref.clone(),
            hinv: self.hinv.clone(),
            zmag: self.zmag.clone(),
            valid: self.valid,
        }
    }

    /// Back to where [`Self::save`] was taken; the variables last read stay
    /// ([`Self::last_vars`]).
    pub fn restore(&mut self, m: PointMark) {
        (self.y, self.d, self.d_ref, self.hinv) = (m.y, m.d, m.d_ref, m.hinv);
        (self.zmag, self.valid) = (m.zmag, m.valid);
        self.evaluated = false;
        self.read = false;
    }

    /// Holds state `i` of `y` at `value` from now on (and in the start it
    /// falls back to); an index past the states is left alone.
    pub fn hold_state(&mut self, i: usize, value: f64) {
        if i < self.nx {
            self.y[i] = value;
            self.y_ref[i] = value;
            self.valid = false;
            self.evaluated = false;
            self.read = false;
        }
    }

    /// The parameters (a lap solver sets the curvature and grade here).
    pub fn params_mut(&mut self) -> &mut [f64] {
        self.evaluated = false;
        self.read = false;
        &mut self.p
    }

    /// The parameters.
    pub fn params(&self) -> &[f64] {
        &self.p
    }

    /// Solves the instant at the prescribed variables' `(value, slope)`.
    /// Leaves the solution in place (for [`Self::vars`] and
    /// [`Self::sites`]) and starts the next solve from it.
    pub fn solve(&mut self, prescribed: &[(f64, f64)]) -> Result<(), String> {
        let r = self.solve_from(prescribed);
        self.evaluated = r.is_ok();
        r
    }

    fn solve_from(&mut self, prescribed: &[(f64, f64)]) -> Result<(), String> {
        self.stats.solves += 1;
        fill_inputs(&self.inputs, prescribed, &mut self.u);
        self.warm.0.copy_from_slice(&self.y);
        self.warm.1.copy_from_slice(&self.d);
        self.read = false;
        if self.settled().is_ok() {
            self.take();
            return Ok(());
        }
        // once more from the consistent start, with fresh derivatives
        self.stats.cold += 1;
        self.y.copy_from_slice(&self.y_ref);
        self.d.copy_from_slice(&self.d_ref);
        self.valid = false;
        match self.settled().or_else(|e| if self.walks && self.walk() { Ok(()) } else { Err(e) }) {
            Ok(()) => {
                self.take();
                Ok(())
            }
            Err(e) => {
                self.stats.failed += 1;
                // the next solve starts from the last good point
                self.y.copy_from_slice(&self.warm.0);
                self.d.copy_from_slice(&self.warm.1);
                self.valid = false;
                Err(e)
            }
        }
    }

    /// Walks to the inputs from the consistent start's, each step from the
    /// last one's answer; whether it got there.
    fn walk(&mut self) -> bool {
        let to = self.u.clone();
        self.u.copy_from_slice(&self.u_ref);
        self.y.copy_from_slice(&self.y_ref);
        self.d.copy_from_slice(&self.d_ref);
        self.valid = false;
        // (the point itself failed from the start already)
        let (mut at, mut next): (f64, f64) = (0.0, 0.5);
        let mut ok = self.settled().is_ok();
        while ok && at < 1.0 {
            let last = (self.y.clone(), self.d.clone());
            for (u, (a, b)) in self.u.iter_mut().zip(self.u_ref.iter().zip(&to)) {
                *u = if next < 1.0 { a + next * (b - a) } else { *b };
            }
            if self.settled().is_ok() {
                (at, next) = (next, 1.0);
            } else {
                (self.y, self.d) = last;
                self.valid = false;
                next = 0.5 * (at + next);
                ok = next - at >= MIN_WALK;
            }
        }
        self.u = to;
        self.stats.walked += usize::from(ok);
        ok
    }

    /// The answer just found, its variables read.
    fn take(&mut self) {
        std::mem::swap(&mut self.vars, &mut self.trial);
        self.read = true;
    }

    /// Every variable at the last point solved (or read by [`Self::vars`]).
    pub fn last_vars(&self) -> &[f64] {
        &self.vars
    }

    /// Every variable at the last solved point (`ModelFunctions::vars`).
    pub fn vars(&mut self) -> &[f64] {
        if !self.read {
            let inp = EvalInput { t: 0.0, y: &self.y, p: &self.p, d: &self.d, u: &self.u };
            self.m.vars(&inp, &mut self.work, &mut self.vars);
            self.read = true;
        }
        &self.vars
    }

    /// Each limit site's `[value, lo, hi]` at the last solved point.
    pub fn sites(&mut self) -> Vec<[f64; 3]> {
        let mut out = vec![[0.0; 3]; self.limits.len()];
        self.sites_into(&mut out, &mut |_| true);
        out
    }

    /// [`Self::sites`] into `out` (one a site), only the sites (by index)
    /// that are `wanted` (the others are left as they are there).
    pub fn sites_into(&mut self, out: &mut [[f64; 3]], wanted: &mut dyn FnMut(usize) -> bool) {
        if !self.evaluated {
            self.residual();
        }
        self.vars();
        let pt = limits::Point {
            t: 0.0,
            vars: &self.vars,
            p: &self.p,
            y: &self.y,
            xdot: &self.out[..self.nx],
            ders: self.ders,
            model: self.m,
        };
        for (k, (s, x)) in self.limits.iter().zip(out).enumerate() {
            if wanted(k) {
                *x = pt.site(s);
            }
        }
    }

    fn residual(&mut self) {
        let inp = EvalInput { t: 0.0, y: &self.y, p: &self.p, d: &self.d, u: &self.u };
        self.m.residual(&inp, &mut self.work, &mut self.out);
        self.stats.residuals += 1;
    }

    /// Solves, reads the variables (into `trial`) and checks the ceilings.
    fn settled(&mut self) -> Result<(), String> {
        self.modes_settled()?;
        let inp = EvalInput { t: 0.0, y: &self.y, p: &self.p, d: &self.d, u: &self.u };
        self.m.vars(&inp, &mut self.work, &mut self.trial);
        let v = &self.trial;
        if self.ceilings.iter().any(|&(i, c)| v[i] > v[c] * (1.0 + CEILING_TOL)) {
            return Err("its answer is past a ceiling".into());
        }
        Ok(())
    }

    /// Solves, then sets the modes from their relations, solving again
    /// while one changes.
    fn modes_settled(&mut self) -> Result<(), String> {
        self.solve_z()?;
        if self.d.is_empty() {
            return Ok(());
        }
        let mut d_new = std::mem::take(&mut self.d_new);
        d_new.copy_from_slice(&self.d);
        let r = self.mode_rounds(&mut d_new);
        self.d_new = d_new;
        r
    }

    fn mode_rounds(&mut self, d_new: &mut [f64]) -> Result<(), String> {
        for _ in 0..MAX_MODE_ROUNDS {
            {
                let inp = EvalInput { t: 0.0, y: &self.y, p: &self.p, d: &self.d, u: &self.u };
                self.m.modes(&inp, &mut self.work, d_new);
            }
            if d_new == self.d.as_slice() {
                return Ok(());
            }
            // (the derivatives are kept: where the new mode changes them,
            // slow convergence refreshes them)
            self.d.copy_from_slice(d_new);
            self.solve_z()?;
        }
        Err("its modes did not settle".into())
    }

    fn refresh(&mut self) -> Result<(), String> {
        let (nx, nz) = (self.nx, self.nz);
        let inp = EvalInput { t: 0.0, y: &self.y, p: &self.p, d: &self.d, u: &self.u };
        if let Some(pat) = self.m.sparsity().filter(|_| !self.jac.is_empty()) {
            // its columns of the iteration variables, from one coloured
            // sweep of the model's Jacobian: each entry the same exact
            // derivative a directional product along its column gives, the
            // sweep taking every column at once (six products before, 20 %
            // of an FS endurance's instructions)
            self.m.jacobian_sparse(&inp, &mut self.work, &mut self.jac);
            self.block.iter_mut().for_each(|v| *v = 0.0);
            for k in 0..nz {
                for q in pat.col_ptr[nx + k]..pat.col_ptr[nx + k + 1] {
                    if let Some(r) = pat.row_idx[q].checked_sub(nx) {
                        self.block[k * nz + r] = self.jac[q];
                    }
                }
            }
        } else {
            for k in 0..nz {
                self.jv.iter_mut().for_each(|v| *v = 0.0);
                self.jv[nx + k] = 1.0;
                self.m.jvp(&inp, &self.jv, &mut self.work, &mut self.jo);
                self.block[k * nz..(k + 1) * nz].copy_from_slice(&self.jo[nx..]);
            }
        }
        self.stats.refreshes += 1;
        if self.lu.factor(&self.block).is_err() {
            return Err("the algebraic equations' Jacobian is singular there".into());
        }
        for (c, col) in self.hinv.chunks_exact_mut(nz).enumerate() {
            col.iter_mut().for_each(|v| *v = 0.0);
            col[c] = 1.0;
            self.lu.solve(col);
        }
        self.valid = true;
        Ok(())
    }

    fn newton_step(&mut self) {
        let (nx, nz) = (self.nx, self.nz);
        self.dz.iter_mut().for_each(|v| *v = 0.0);
        for (col, &g) in self.hinv.chunks_exact(nz).zip(&self.out[nx..]) {
            if g != 0.0 {
                for (d, h) in self.dz.iter_mut().zip(col) {
                    *d -= h * g;
                }
            }
        }
    }

    fn broyden(&mut self) {
        let (nx, nz) = (self.nx, self.nz);
        self.hy.iter_mut().for_each(|v| *v = 0.0);
        let g = self.out[nx..].iter().zip(&self.g_old);
        for (col, (new, old)) in self.hinv.chunks_exact(nz).zip(g) {
            let yc = new - old;
            for (h, x) in self.hy.iter_mut().zip(col) {
                *h += x * yc;
            }
        }
        let shy: f64 = self.sz.iter().zip(&self.hy).map(|(a, b)| a * b).sum();
        let sn: f64 = self.sz.iter().map(|v| v * v).sum::<f64>().sqrt();
        let hn: f64 = self.hy.iter().map(|v| v * v).sum::<f64>().sqrt();
        if !(shy.is_finite() && shy.abs() > 1e-12 * sn * hn) {
            return;
        }
        for col in self.hinv.chunks_exact_mut(nz) {
            let sth: f64 = self.sz.iter().zip(col.iter()).map(|(a, b)| a * b).sum();
            if sth == 0.0 {
                continue;
            }
            let f = sth / shy;
            for ((h, s), hy) in col.iter_mut().zip(&self.sz).zip(&self.hy) {
                *h += (s - hy) * f;
            }
        }
    }

    /// `g(x, z, u) = 0` for `z`, from `z` as it is.
    fn solve_z(&mut self) -> Result<(), String> {
        self.residual();
        if self.nz == 0 {
            return Ok(());
        }
        let (nx, nz) = (self.nx, self.nz);
        if !self.valid {
            self.refresh()?;
        }
        let mut prev: Option<f64> = None;
        let mut refreshes = 0;
        for _ in 0..MAX_NEWTON {
            if self.out[nx..].iter().any(|v| !v.is_finite()) {
                return Err("the algebraic equations give a value that is not a number".into());
            }
            self.newton_step();
            let mut norm = 0.0f64;
            let mut away = false;
            for k in 0..nz {
                let a = self.y[nx + k].abs();
                away |= a > RUNAWAY * self.zmag[k];
                norm = norm.max(self.dz[k].abs() / a.max(self.nom[nx + k]));
            }
            if away {
                return Err("its Newton iteration ran away".into());
            }
            if norm <= self.tol {
                return Ok(());
            }
            if let Some(p) = prev
                && norm / p > 0.5
                && refreshes < 8
            {
                self.refresh()?;
                refreshes += 1;
                prev = None;
                continue;
            }
            self.stats.iterations += 1;
            self.g_old.copy_from_slice(&self.out[nx..]);
            let mut lambda = 1.0;
            for _ in 0..40 {
                for k in 0..nz {
                    self.y[nx + k] += lambda * self.dz[k];
                }
                self.residual();
                if self.out.iter().all(|v| v.is_finite()) {
                    break;
                }
                for k in 0..nz {
                    self.y[nx + k] -= lambda * self.dz[k];
                }
                lambda *= 0.5;
            }
            for k in 0..nz {
                self.sz[k] = lambda * self.dz[k];
            }
            self.broyden();
            prev = Some(norm);
        }
        Err(format!("its algebraic equations did not converge in {MAX_NEWTON} Newton iterations"))
    }
}

/// The inputs' values at the prescribed variables' `(value, slope)`.
fn fill_inputs(inputs: &[(usize, u8)], prescribed: &[(f64, f64)], out: &mut [f64]) {
    for (u, &(i, order)) in out.iter_mut().zip(inputs) {
        let (v, s) = prescribed.get(i).copied().unwrap_or((0.0, 0.0));
        *u = match order {
            0 => v,
            1 => s,
            _ => 0.0,
        };
    }
}
