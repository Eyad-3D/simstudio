//! SUNDIALS backend: CVODES for models without iteration variables, IDAS
//! for index-1 DAEs (built in-tree by `lsim-sundials-sys`), with the
//! model's exact Jacobian evaluated by coloured Jacobian-vector products
//! into a dense, band or sparse matrix; the sparse LU is faer's
//! ([`crate::faer_ls`]), since SUNDIALS' own (KLU) is LGPL.
//!
//! * Method: BDF with Newton by default; with [`Method::Auto`] a
//!   power-iteration estimate of the Jacobian's spectral radius, against
//!   the run's length at the start and against the step actually taken at
//!   each restart, selects Adams with fixed-point iteration for plainly
//!   non-stiff models; convergence trouble switches back to BDF.
//! * Energy books: integrated as CVODES/IDAS quadratures next to the
//!   states (optionally under error control).
//! * Initialisation: IDA's iteration variables by damped Newton, then a
//!   homotopy ([`crate::init`]), then `IDACalcIC` for the derivatives.
//! * Errors: SUNDIALS' own messages are captured from the context's error
//!   handler and passed on in [`SolveError`].

use crate::energy::Integrand;
use crate::init::{InitSettings, consistent_z, consistent_z_with};
use crate::jac::JacStructure;
use crate::{
    DenseOutput, Integrator, LinearSolver, Method, OutputGrid, RunInfo, SolveError, SolverOptions,
    SolverStats, Step,
};
use lsim_ir::runtime::{EvalInput, Layout, ModelFunctions};
use lsim_sundials_sys::*;
use std::ffi::{CStr, c_void};
use std::marker::PhantomData;
use std::os::raw::{c_char, c_int, c_long};
use std::ptr;

/// The highest order CVODE's Adams method may take (the order of its
/// dense output's polynomial).
pub(crate) const ADAMS_MAX_ORDER: c_int = 7;

/// The linear solver in use.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lin {
    Dense,
    Band,
    Sparse,
}

/// What the C callbacks reach through their user-data pointer.
struct Problem {
    /// lifetime-erased; valid while the owning [`Sundials`] lives
    model: *const (dyn ModelFunctions + 'static),
    layout: Layout,
    p: Vec<f64>,
    d: Vec<f64>,
    u: Vec<f64>,
    work: Vec<f64>,
    out: Vec<f64>,
    seed: Vec<f64>,
    jout: Vec<f64>,
    jac: JacStructure,
    jvals: Vec<f64>,
    lin: Lin,
    quad: Option<Integrand>,
    /// for each root function: the side an exact zero counts as (+1, -1;
    /// 0: none), so a function resting at zero after its event does not
    /// fire again, and its hold (`Integrator::set_root_sides`); the root
    /// functions not watched (time events the run loop schedules)
    zero: crate::run::ZeroSides,
    /// table guards watched after the model's own root functions
    n_guards: usize,
    /// the energy books' point: the iteration variables solved again
    resolve: crate::init::ZResolve,
    /// (its y)
    books_y: Vec<f64>,
    /// each entry of y's nominal scale
    nominal: Vec<f64>,
}

impl Problem {
    fn model<'a>(&self) -> &'a dyn ModelFunctions {
        // SAFETY: `model` outlives the integrator that owns this problem
        // (`Sundials<'m>` borrows it for 'm, and every use is inside its
        // methods or SUNDIALS calls they make).
        unsafe { &*self.model }
    }

    /// Fills `jm` with `f(i, j, ∂[x';g]_i/∂y_j)` over the structure.
    ///
    /// # Safety
    /// `jm` must be the matrix created for this problem's linear solver.
    unsafe fn fill(
        &mut self,
        t: f64,
        y: &[f64],
        jm: SUNMatrix,
        f: impl Fn(usize, usize, f64) -> f64,
    ) {
        let m = self.model();
        let inp = EvalInput { t, y, p: &self.p, d: &self.d, u: &self.u };
        self.jac.eval(m, &inp, &mut self.work, &mut self.seed, &mut self.jout, &mut self.jvals);
        let s = &self.jac;
        let n = s.n;
        // SAFETY: the matrix has the type and size `lin` says.
        unsafe {
            match self.lin {
                Lin::Dense => {
                    let data = std::slice::from_raw_parts_mut(SUNDenseMatrix_Data(jm), n * n);
                    data.fill(0.0);
                    for j in 0..n {
                        for k in s.col_ptr[j]..s.col_ptr[j + 1] {
                            let i = s.row_idx[k];
                            data[j * n + i] = f(i, j, self.jvals[k]);
                        }
                    }
                }
                Lin::Band => {
                    SUNMatZero(jm);
                    for j in 0..n {
                        let col = SUNBandMatrix_Column(jm, j as sunindextype);
                        for k in s.col_ptr[j]..s.col_ptr[j + 1] {
                            let i = s.row_idx[k];
                            *col.offset(i as isize - j as isize) = f(i, j, self.jvals[k]);
                        }
                    }
                }
                Lin::Sparse => {
                    let ptr = SUNSparseMatrix_IndexPointers(jm);
                    let idx = SUNSparseMatrix_IndexValues(jm);
                    let val = SUNSparseMatrix_Data(jm);
                    for j in 0..=n {
                        *ptr.add(j) = s.col_ptr[j] as sunindextype;
                    }
                    for j in 0..n {
                        for k in s.col_ptr[j]..s.col_ptr[j + 1] {
                            let i = s.row_idx[k];
                            *idx.add(k) = i as sunindextype;
                            *val.add(k) = f(i, j, self.jvals[k]);
                        }
                    }
                }
            }
        }
    }
}

/// # Safety
/// `v` must be a serial N_Vector of at least `n` values.
unsafe fn slice<'a>(v: N_Vector, n: usize) -> &'a mut [f64] {
    // SAFETY: by the caller's contract.
    unsafe { std::slice::from_raw_parts_mut(N_VGetArrayPointer(v), n) }
}

/// # Safety
/// `ud` must be the `Problem` installed as user data.
unsafe fn problem<'a>(ud: *mut c_void) -> &'a mut Problem {
    // SAFETY: by the caller's contract.
    unsafe { &mut *(ud as *mut Problem) }
}

fn finite(x: &[f64]) -> c_int {
    // a non-finite value is a recoverable failure: the step is cut
    if x.iter().all(|v| v.is_finite()) { 0 } else { 1 }
}

unsafe extern "C" fn cv_rhs(t: f64, y: N_Vector, ydot: N_Vector, ud: *mut c_void) -> c_int {
    // SAFETY: SUNDIALS passes our vectors and user data back.
    unsafe {
        let pr = problem(ud);
        let n = pr.layout.n_y();
        let out = slice(ydot, n);
        let m = pr.model();
        let inp = EvalInput { t, y: slice(y, n), p: &pr.p, d: &pr.d, u: &pr.u };
        m.residual(&inp, &mut pr.work, out);
        finite(out)
    }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn cv_jac(
    t: f64,
    y: N_Vector,
    _fy: N_Vector,
    jm: SUNMatrix,
    ud: *mut c_void,
    _t1: N_Vector,
    _t2: N_Vector,
    _t3: N_Vector,
) -> c_int {
    // SAFETY: as in `cv_rhs`; `jm` is the matrix we created.
    unsafe {
        let pr = problem(ud);
        let n = pr.layout.n_y();
        pr.fill(t, slice(y, n), jm, |_, _, v| v);
    }
    0
}

unsafe extern "C" fn cv_root(t: f64, y: N_Vector, g: *mut f64, ud: *mut c_void) -> c_int {
    // SAFETY: as in `cv_rhs`; `g` has one value per root function.
    unsafe {
        let pr = problem(ud);
        let n = pr.layout.n_y();
        let nr = pr.layout.n_roots;
        let m = pr.model();
        let inp = EvalInput { t, y: slice(y, n), p: &pr.p, d: &pr.d, u: &pr.u };
        let g = std::slice::from_raw_parts_mut(g, nr + pr.n_guards);
        m.roots(&inp, &mut pr.work, &mut g[..nr]);
        if pr.n_guards > 0 {
            m.table_guards(&inp, &mut pr.work, &mut g[nr..]);
        }
        pr.zero.apply(g);
    }
    0
}

unsafe extern "C" fn cv_quad(t: f64, y: N_Vector, yq: N_Vector, ud: *mut c_void) -> c_int {
    // SAFETY: as in `cv_rhs`; `yq` has one value per integral.
    unsafe {
        let pr = problem(ud);
        let n = pr.layout.n_y();
        let m = pr.model();
        let Some(q) = pr.quad.as_mut() else { return 0 };
        let out = slice(yq, q.len());
        let inp = EvalInput { t, y: slice(y, n), p: &pr.p, d: &pr.d, u: &pr.u };
        // y' = f(t, y): an ODE has no iteration variables
        m.residual(&inp, &mut pr.work, &mut pr.out);
        q.eval(m, &inp, &pr.out, &mut pr.work, out);
    }
    0
}

unsafe extern "C" fn ida_res(
    t: f64,
    yy: N_Vector,
    yp: N_Vector,
    rr: N_Vector,
    ud: *mut c_void,
) -> c_int {
    // SAFETY: as in `cv_rhs`.
    unsafe {
        let pr = problem(ud);
        let n = pr.layout.n_y();
        let nx = pr.layout.n_x;
        let m = pr.model();
        let inp = EvalInput { t, y: slice(yy, n), p: &pr.p, d: &pr.d, u: &pr.u };
        m.residual(&inp, &mut pr.work, &mut pr.out);
        let (ypv, r) = (slice(yp, n), slice(rr, n));
        for i in 0..n {
            r[i] = if i < nx { ypv[i] - pr.out[i] } else { pr.out[i] };
        }
        finite(r)
    }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn ida_jac(
    t: f64,
    cj: f64,
    yy: N_Vector,
    _yp: N_Vector,
    _rr: N_Vector,
    jm: SUNMatrix,
    ud: *mut c_void,
    _t1: N_Vector,
    _t2: N_Vector,
    _t3: N_Vector,
) -> c_int {
    // SAFETY: as in `cv_jac`.
    unsafe {
        let pr = problem(ud);
        let n = pr.layout.n_y();
        let nx = pr.layout.n_x;
        pr.fill(
            t,
            slice(yy, n),
            jm,
            |i, j, a| {
                if i < nx { -a + if i == j { cj } else { 0.0 } } else { a }
            },
        );
        // newer values than the books' factorisation of g_z
        pr.resolve.stale = true;
    }
    0
}

unsafe extern "C" fn ida_root(
    t: f64,
    yy: N_Vector,
    _yp: N_Vector,
    g: *mut f64,
    ud: *mut c_void,
) -> c_int {
    // SAFETY: as in `cv_root`.
    unsafe { cv_root(t, yy, g, ud) }
}

unsafe extern "C" fn ida_quad(
    t: f64,
    yy: N_Vector,
    yp: N_Vector,
    yq: N_Vector,
    ud: *mut c_void,
) -> c_int {
    // SAFETY: as in `cv_quad`; IDA passes y' with y.
    unsafe {
        let pr = problem(ud);
        let n = pr.layout.n_y();
        let nx = pr.layout.n_x;
        let m = pr.model();
        if pr.quad.is_none() {
            return 0;
        }
        // the books' point: IDA's states, its iteration variables solved
        // again (`ZResolve`), and there the states' rates from the model
        // itself, x' = f(t, x, z): IDA's own y' differs from them by the
        // residual its Newton iteration leaves, which the books would
        // integrate (times each stored energy's weight: a full fuel tank's
        // heating value); the iteration variables' rates have no formula
        // but IDA's
        pr.books_y.copy_from_slice(slice(yy, n));
        pr.resolve.resolve(
            m,
            &pr.jac,
            &pr.jvals,
            &pr.nominal,
            t,
            &mut pr.books_y,
            &pr.p,
            &pr.d,
            &pr.u,
            &mut pr.work,
            &mut pr.out,
        );
        pr.out[nx..n].copy_from_slice(&slice(yp, n)[nx..n]);
        let Some(q) = pr.quad.as_mut() else { return 0 };
        let out = slice(yq, q.len());
        let inp = EvalInput { t, y: &pr.books_y, p: &pr.p, d: &pr.d, u: &pr.u };
        q.eval(m, &inp, &pr.out, &mut pr.work, out);
    }
    0
}

/// Collects SUNDIALS' error messages.
#[derive(Default)]
struct ErrSink {
    last: String,
}

unsafe extern "C" fn on_error(
    _line: c_int,
    func: *const c_char,
    _file: *const c_char,
    msg: *const c_char,
    code: SUNErrCode,
    ud: *mut c_void,
    _ctx: SUNContext,
) {
    // SAFETY: `ud` is our ErrSink; the strings are SUNDIALS' own.
    unsafe {
        let sink = &mut *(ud as *mut ErrSink);
        let s = |p: *const c_char| {
            if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into() }
        };
        sink.last = format!("{} (in {}, code {code})", s(msg).trim(), s(func));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Cvode,
    Ida,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lmm {
    Bdf,
    Adams,
}

/// CVODES or IDAS, chosen by whether the model has iteration variables.
pub struct Sundials<'m> {
    kind: Kind,
    lmm: Lmm,
    auto: bool,
    mem: *mut c_void,
    ctx: SUNContext,
    y: N_Vector,
    yp: N_Vector,
    tmp: N_Vector,
    id: N_Vector,
    /// IDA's error test's mask where it leaves out the dummy derivatives
    /// alone (1, 0 at each one); null otherwise ([`Sundials::set_id`])
    mask: N_Vector,
    atol: N_Vector,
    ele: N_Vector,
    ewt: N_Vector,
    yq: N_Vector,
    tq: N_Vector,
    n_q: usize,
    a: SUNMatrix,
    ls: SUNLinearSolver,
    nls: SUNNonlinearSolver,
    prob: Box<Problem>,
    err: Box<ErrSink>,
    n: usize,
    n_roots: usize,
    root_dirs: Vec<c_int>,
    t_last: f64,
    t_end: f64,
    opts: SolverOptions,
    info: RunInfo,
    done: SolverStats,
    notes: Vec<String>,
    methods: Vec<(f64, Lmm)>,
    fresh: bool,
    /// Adams struggled on the last step: switch to BDF before the next one
    /// (at its start, or at a restart), so that the step just taken keeps
    /// its memory and with it its dense output; why
    bdf_next: Option<&'static str>,
    /// the points where the error test failed repeatedly and the step
    /// was taken again from a restart there, and the last of them (once
    /// per point)
    error_restarts: u64,
    retried_at: Option<f64>,
    /// the last step's start (the dense output is valid from here to
    /// `t_last`)
    t_step_start: f64,
    /// the last point whose iteration variables were solved: (t, y, d);
    /// a restart there needs no second solve
    z_solved: Option<(f64, Vec<f64>, Vec<f64>)>,
    /// the output points' re-solve's scratch, kept
    z_scratch: crate::init::ZScratch,
    /// scratch of a batched selected dense output: the polynomial, the
    /// lanes' rows
    poly_buf: Vec<f64>,
    lane_buf: Vec<f64>,
    _model: PhantomData<&'m dyn ModelFunctions>,
}

/// Times read together at once (the scratch's rows).
const BLOCK: usize = 64;

/// Scratch rows for the lanes: 13 (CVODE's powers or IDA's
/// coefficients) and one of steps.
const LANE_ROWS: usize = 14;

/// `CVodeGetDky`'s value (k = 0) of each entry at each time, as
/// `lsim_cvode_dky_select` computes it (the C shim, the same operations in
/// the same order: `s = (t − tn) / h`, its powers one from the last, the
/// sum from the highest power down), across the times, each first clamped
/// to `[lo, hi]` (as one by one): `coef[m·(q + 1) + j] = zn[j][idx[m]]`,
/// `info = [tn, h, hu]`; entry after entry, `out[m·ts.len() + i]`; `buf`
/// holds [`LANE_ROWS`]·64 values. False (and `out` unfinished) when a time
/// lies outside the step with `CVodeGetDky`'s fuzz.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn cvode_dky_lanes_body(
    ts: &[f64],
    (lo, hi): (f64, f64),
    coef: &[f64],
    n: usize,
    q: usize,
    info: [f64; 3],
    out: &mut [f64],
    buf: &mut [f64],
) -> bool {
    let [tn, h, hu] = info;
    let uround = f64::EPSILON;
    let mut tfuzz = 100.0 * uround * (tn.abs() + hu.abs());
    if hu < 0.0 {
        tfuzz = -tfuzz;
    }
    let tp = tn - hu - tfuzz;
    let tn1 = tn + tfuzz;
    let (l, nt) = (q + 1, ts.len());
    for c0 in (0..nt).step_by(BLOCK) {
        let k = (nt - c0).min(BLOCK);
        // rows 0..=q: the powers s^j; row 13: s
        let (pw, s) = buf.split_at_mut(13 * BLOCK);
        let s = &mut s[..k];
        for (s, t) in s.iter_mut().zip(&ts[c0..c0 + k]) {
            let t = t.clamp(lo, hi);
            if (t - tp) * (t - tn1) > 0.0 {
                return false;
            }
            *s = (t - tn) / h;
        }
        pw[..k].fill(1.0);
        for j in 1..=q {
            let (done, next) = pw.split_at_mut(j * BLOCK);
            let prev = &done[(j - 1) * BLOCK..][..k];
            for ((p, prev), s) in next[..k].iter_mut().zip(prev).zip(&*s) {
                *p = prev * s;
            }
        }
        for m in 0..n {
            let a = &coef[m * l..][..l];
            let o = &mut out[m * nt + c0..][..k];
            for (x, p) in o.iter_mut().zip(&pw[q * BLOCK..][..k]) {
                *x = p * a[q];
            }
            for j in (0..q).rev() {
                for (x, p) in o.iter_mut().zip(&pw[j * BLOCK..][..k]) {
                    *x += p * a[j];
                }
            }
        }
    }
    true
}

/// `IDAGetDky`'s value (k = 0) of each entry at each time, as
/// `lsim_ida_dky_select` computes it (the same coefficients `c_j = c_{j−1}
/// (t − tn + ψ[j−2]) / ψ[j−1]` and sum, in the same order), across the
/// times, each first clamped to `[lo, hi]`: `coef[m·(k + 1) + j] =
/// φ[j][idx[m]]`, `info = [tn, hused, hh]`; `out[m·ts.len() + i]`. False
/// when a time lies outside the step with `IDAGetDky`'s fuzz.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn ida_dky_lanes_body(
    ts: &[f64],
    (lo, hi): (f64, f64),
    coef: &[f64],
    n: usize,
    kused: usize,
    psi: &[f64],
    info: [f64; 3],
    out: &mut [f64],
    buf: &mut [f64],
) -> bool {
    let [tn, hused, hh] = info;
    let uround = f64::EPSILON;
    let mut tfuzz = 100.0 * uround * (tn.abs() + hh.abs());
    if hh < 0.0 {
        tfuzz = -tfuzz;
    }
    let tp = tn - hused - tfuzz;
    let (l, nt) = (kused + 1, ts.len());
    for c0 in (0..nt).step_by(BLOCK) {
        let k = (nt - c0).min(BLOCK);
        // rows 0..=kused: the coefficients c_j; row 13: t − tn
        let (cjk, delt) = buf.split_at_mut(13 * BLOCK);
        let delt = &mut delt[..k];
        for (d, t) in delt.iter_mut().zip(&ts[c0..c0 + k]) {
            let t = t.clamp(lo, hi);
            if (t - tp) * hh < 0.0 {
                return false;
            }
            *d = t - tn;
        }
        cjk[..k].fill(1.0);
        let mut psij_1 = 0.0;
        for j in 1..=kused {
            let psij = psi[j - 1];
            let (done, next) = cjk.split_at_mut(j * BLOCK);
            let prev = &done[(j - 1) * BLOCK..][..k];
            for ((c, prev), d) in next[..k].iter_mut().zip(prev).zip(&*delt) {
                *c = (prev * (d + psij_1)) / psij;
            }
            psij_1 = psij;
        }
        for m in 0..n {
            let a = &coef[m * l..][..l];
            let o = &mut out[m * nt + c0..][..k];
            for (x, c) in o.iter_mut().zip(&cjk[..k]) {
                *x = c * a[0];
            }
            for (j, &aj) in a.iter().enumerate().skip(1) {
                for (x, c) in o.iter_mut().zip(&cjk[j * BLOCK..][..k]) {
                    *x += c * aj;
                }
            }
        }
    }
    true
}

/// The lanes' loops on the CPU's widest vectors: AVX where the CPU has
/// it (four lanes an instruction, each the same IEEE multiplication,
/// division or addition as with two: the same bits; no fused
/// multiply-adds, which AVX alone does not have).
macro_rules! lanes_dispatch {
    ($name:ident, $avx:ident, $body:ident, ($($arg:ident: $ty:ty),*)) => {
        #[allow(clippy::too_many_arguments)]
        fn $name($($arg: $ty),*) -> bool {
            #[cfg(target_arch = "x86_64")]
            if std::arch::is_x86_feature_detected!("avx") {
                // SAFETY: the CPU has AVX (checked just now).
                return unsafe { $avx($($arg),*) };
            }
            $body($($arg),*)
        }
        #[cfg(target_arch = "x86_64")]
        #[target_feature(enable = "avx")]
        #[allow(clippy::too_many_arguments)]
        fn $avx($($arg: $ty),*) -> bool {
            $body($($arg),*)
        }
    };
}

lanes_dispatch!(cvode_dky_lanes, cvode_dky_lanes_avx, cvode_dky_lanes_body, (
    ts: &[f64],
    span: (f64, f64),
    coef: &[f64],
    n: usize,
    q: usize,
    info: [f64; 3],
    out: &mut [f64],
    buf: &mut [f64]
));

lanes_dispatch!(ida_dky_lanes, ida_dky_lanes_avx, ida_dky_lanes_body, (
    ts: &[f64],
    span: (f64, f64),
    coef: &[f64],
    n: usize,
    k: usize,
    psi: &[f64],
    info: [f64; 3],
    out: &mut [f64],
    buf: &mut [f64]
));

fn flag_error(flag: c_int, what: &str, t: f64, sink: &ErrSink) -> SolveError {
    let detail = if sink.last.is_empty() { String::new() } else { format!(": {}", sink.last) };
    SolveError::Integrator { t, message: format!("{what} failed (SUNDIALS flag {flag}){detail}") }
}

impl<'m> Sundials<'m> {
    /// [`Integrator::interpolate_select`] at each of `ts` (entry after
    /// entry, as [`Integrator::interpolate_select_many`]).
    fn select_one_by_one(
        &mut self,
        ts: &[f64],
        idx: &[usize],
        out: &mut [f64],
    ) -> Result<(), SolveError> {
        let mut one = vec![0.0; idx.len()];
        for (i, &t) in ts.iter().enumerate() {
            self.interpolate_select(t, idx, &mut one)?;
            for (m, v) in one.iter().enumerate() {
                out[m * ts.len() + i] = *v;
            }
        }
        Ok(())
    }

    fn check(&self, flag: c_int, what: &str, t: f64) -> Result<c_int, SolveError> {
        if flag < 0 { Err(flag_error(flag, what, t, &self.err)) } else { Ok(flag) }
    }

    /// Sets up the integrator at the grid's start with `y0` (iteration
    /// variables are made consistent), the discrete values `d0`, the inputs
    /// `u` and the energy integrand `quad`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        model: &'m dyn ModelFunctions,
        info: &RunInfo,
        opts: &SolverOptions,
        grid: OutputGrid,
        y0: &[f64],
        d0: Vec<f64>,
        u: Vec<f64>,
        quad: Option<Integrand>,
    ) -> Result<Self, SolveError> {
        let layout = *model.layout();
        let n = layout.n_y();
        let kind = if layout.n_z == 0 { Kind::Cvode } else { Kind::Ida };
        let t0 = grid.t0;
        // SAFETY: erases the borrow's lifetime; `Sundials<'m>` keeps 'm alive
        // for as long as the callbacks can run (they run only inside its
        // methods), so the pointer never dangles.
        let model_ptr: *const (dyn ModelFunctions + 'static) = unsafe {
            std::mem::transmute::<&'m dyn ModelFunctions, &'static dyn ModelFunctions>(model)
        };
        // the Jacobian's structure, checked against the model at the start
        let mut jac = JacStructure::for_model(model, info.pattern.as_ref(), n);
        let mut notes = vec![];
        if (info.pattern.is_some() || jac.uses_model_jacobian()) && n <= 3000 && n > 0 {
            let inp = EvalInput { t: t0, y: y0, p: &info.params, d: &d0, u: &u };
            let mut work = vec![0.0; layout.n_work];
            let miss = jac.missing(model, &inp, &mut work);
            if !miss.is_empty() {
                notes.push(format!(
                    "the Jacobian structure missed {} entries at the start; added",
                    miss.len()
                ));
                jac.extend(&miss);
            }
        }
        let lin = match (opts.linear_solver, n) {
            (LinearSolver::Dense, _) => Lin::Dense,
            (LinearSolver::Band, _) => Lin::Band,
            (LinearSolver::Sparse, _) => Lin::Sparse,
            (LinearSolver::Auto, n) if n <= 40 => Lin::Dense,
            (LinearSolver::Auto, _) if jac.ml + jac.mu <= 20 => Lin::Band,
            (LinearSolver::Auto, _) => Lin::Sparse,
        };
        let how = if jac.uses_model_jacobian() {
            "the model's own sparse Jacobian".to_string()
        } else {
            format!("{} coloured Jacobian-vector products", jac.colours.len())
        };
        notes.push(match lin {
            Lin::Dense => format!("dense LU on {n} unknowns; Jacobian from {how}"),
            Lin::Band => format!(
                "band LU on {n} unknowns (widths {} below, {} above); Jacobian from {how}",
                jac.ml, jac.mu
            ),
            Lin::Sparse => format!(
                "sparse LU (faer) on {n} unknowns, {} non-zeros; Jacobian from {how}",
                jac.nnz()
            ),
        });
        let n_q = quad.as_ref().map(|q| q.len()).unwrap_or(0);
        let prob = Box::new(Problem {
            model: model_ptr,
            layout,
            p: info.params.clone(),
            d: d0,
            u,
            work: vec![0.0; layout.n_work],
            out: vec![0.0; n],
            seed: vec![0.0; n],
            jout: vec![0.0; n],
            jvals: vec![0.0; jac.nnz()],
            jac,
            lin,
            quad,
            zero: crate::run::ZeroSides::new(layout.n_roots + model.table_guard_list().len()),
            n_guards: model.table_guard_list().len(),
            resolve: Default::default(),
            books_y: vec![0.0; n],
            nominal: info.y_nominal.clone(),
        });
        // SAFETY: plain SUNDIALS set-up; every object is freed in `Drop`.
        unsafe {
            let mut ctx: SUNContext = ptr::null_mut();
            if SUNContext_Create(SUN_COMM_NULL, &mut ctx) < 0 {
                return Err(SolveError::Integrator { t: t0, message: "SUNContext_Create".into() });
            }
            let mut err = Box::new(ErrSink::default());
            SUNContext_ClearErrHandlers(ctx);
            SUNContext_PushErrHandler(
                ctx,
                Some(on_error),
                &mut *err as *mut ErrSink as *mut c_void,
            );
            let len = n.max(1) as sunindextype;
            let vec = || N_VNew_Serial(len, ctx);
            let (y, yp, tmp, id, atol, ele, ewt) =
                (vec(), vec(), vec(), vec(), vec(), vec(), vec());
            let (yq, tq) = if n_q > 0 {
                let a = N_VNew_Serial(n_q as sunindextype, ctx);
                slice(a, n_q).fill(0.0);
                (a, N_VNew_Serial(n_q as sunindextype, ctx))
            } else {
                (ptr::null_mut(), ptr::null_mut())
            };
            slice(y, n).copy_from_slice(y0);
            slice(yp, n).fill(0.0);
            for i in 0..n {
                slice(atol, n)[i] = opts.atol * info.y_nominal[i];
                slice(id, n)[i] = if i < layout.n_x { 1.0 } else { 0.0 };
            }
            // the dummy derivatives alone out of the error test: its mask
            let mask = if !opts.suppress_algebraic_error
                && opts.suppress_dummy_derivative_error
                && info.y_dummy.iter().any(|&d| d)
            {
                let m = vec();
                for i in 0..n {
                    slice(m, n)[i] = if info.y_dummy[i] { 0.0 } else { 1.0 };
                }
                m
            } else {
                ptr::null_mut()
            };
            let jac = &prob.jac;
            let a = match lin {
                Lin::Dense => SUNDenseMatrix(len, len, ctx),
                Lin::Band => {
                    SUNBandMatrix(len, jac.mu as sunindextype, jac.ml as sunindextype, ctx)
                }
                Lin::Sparse => {
                    SUNSparseMatrix(len, len, jac.nnz().max(1) as sunindextype, CSC_MAT, ctx)
                }
            };
            let ls = match lin {
                Lin::Dense => SUNLinSol_Dense(y, a, ctx),
                Lin::Band => SUNLinSol_Band(y, a, ctx),
                Lin::Sparse => crate::faer_ls::new(ctx),
            };
            let mut s = Sundials {
                kind,
                lmm: Lmm::Bdf,
                auto: opts.method == Method::Auto && kind == Kind::Cvode,
                mem: ptr::null_mut(),
                ctx,
                y,
                yp,
                tmp,
                id,
                mask,
                atol,
                ele,
                ewt,
                yq,
                tq,
                n_q,
                a,
                ls,
                nls: ptr::null_mut(),
                prob,
                err,
                n,
                n_roots: layout.n_roots + model.table_guard_list().len(),
                root_dirs: info
                    .root_dirs
                    .iter()
                    .map(|&x| x as c_int)
                    .chain(std::iter::repeat_n(0, model.table_guard_list().len()))
                    .collect(),
                t_last: t0,
                t_end: grid.t_end,
                opts: opts.clone(),
                info: info.clone(),
                done: SolverStats::default(),
                notes,
                methods: vec![],
                fresh: true,
                bdf_next: None,
                error_restarts: 0,
                retried_at: None,
                poly_buf: vec![],
                lane_buf: vec![],
                t_step_start: t0,
                z_solved: None,
                z_scratch: Default::default(),
                _model: PhantomData,
            };
            match kind {
                Kind::Cvode => {
                    let lmm = match opts.method {
                        Method::Bdf => Lmm::Bdf,
                        Method::Adams => Lmm::Adams,
                        Method::Auto => {
                            let rho = s.spectral_radius(t0);
                            let span = grid.t_end - t0;
                            let non_stiff = rho * span <= 100.0;
                            s.notes.push(format!(
                                "method: {} (spectral radius of the Jacobian {rho:.3e} 1/s over a {span} s run: {})",
                                if non_stiff { "Adams" } else { "BDF" },
                                if non_stiff { "non-stiff" } else { "stiff" }
                            ));
                            if non_stiff { Lmm::Adams } else { Lmm::Bdf }
                        }
                    };
                    s.create_cvode(lmm, t0)?;
                }
                Kind::Ida => {
                    s.mem = IDACreate(ctx);
                    let ud = &mut *s.prob as *mut Problem as *mut c_void;
                    s.check(IDAInit(s.mem, Some(ida_res), t0, y, yp), "IDAInit", t0)?;
                    s.check(IDASVtolerances(s.mem, opts.rtol, atol), "IDASVtolerances", t0)?;
                    s.check(IDASetUserData(s.mem, ud), "IDASetUserData", t0)?;
                    s.check(IDASetLinearSolver(s.mem, ls, a), "IDASetLinearSolver", t0)?;
                    s.check(IDASetJacFn(s.mem, Some(ida_jac)), "IDASetJacFn", t0)?;
                    s.check(IDASetId(s.mem, id), "IDASetId", t0)?;
                    s.check(
                        IDASetMaxNumSteps(s.mem, opts.max_steps as c_long),
                        "IDASetMaxNumSteps",
                        t0,
                    )?;
                    if opts.max_step > 0.0 {
                        s.check(IDASetMaxStep(s.mem, opts.max_step), "IDASetMaxStep", t0)?;
                    }
                    if opts.suppress_algebraic_error || !s.mask.is_null() {
                        s.check(IDASetSuppressAlg(s.mem, 1), "IDASetSuppressAlg", t0)?;
                    }
                    if n_q > 0 {
                        s.check(IDAQuadInit(s.mem, Some(ida_quad), yq), "IDAQuadInit", t0)?;
                        s.quad_tolerances(t0)?;
                    }
                    s.init_roots()?;
                    s.methods.push((t0, Lmm::Bdf));
                    let what = s.consistent(t0, None)?;
                    s.notes.push(format!("initialisation: {what}"));
                }
            }
            Ok(s)
        }
    }

    fn quad_tolerances(&mut self, t: f64) -> Result<(), SolveError> {
        let on = self.opts.energy_error_control;
        // SAFETY: `mem` is live with quadratures initialised.
        unsafe {
            match self.kind {
                Kind::Cvode => {
                    self.check(CVodeSetQuadErrCon(self.mem, on as c_int), "CVodeSetQuadErrCon", t)?;
                    if on {
                        self.check(
                            CVodeQuadSStolerances(self.mem, self.opts.rtol, self.opts.atol),
                            "CVodeQuadSStolerances",
                            t,
                        )?;
                    }
                }
                Kind::Ida => {
                    self.check(IDASetQuadErrCon(self.mem, on as c_int), "IDASetQuadErrCon", t)?;
                    if on {
                        self.check(
                            IDAQuadSStolerances(self.mem, self.opts.rtol, self.opts.atol),
                            "IDAQuadSStolerances",
                            t,
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    /// (Re)creates the CVODE memory with method `lmm` at `t` from `self.y`
    /// (and the integrals in `self.yq`).
    fn create_cvode(&mut self, lmm: Lmm, t: f64) -> Result<(), SolveError> {
        let opts = self.opts.clone();
        // SAFETY: plain SUNDIALS set-up on our live objects.
        unsafe {
            if !self.mem.is_null() {
                self.done += self.counters();
                CVodeFree(&mut self.mem);
            }
            self.mem = CVodeCreate(if lmm == Lmm::Adams { CV_ADAMS } else { CV_BDF }, self.ctx);
            let ud = &mut *self.prob as *mut Problem as *mut c_void;
            self.check(CVodeInit(self.mem, Some(cv_rhs), t, self.y), "CVodeInit", t)?;
            self.check(CVodeSVtolerances(self.mem, opts.rtol, self.atol), "CVodeSVtolerances", t)?;
            self.check(CVodeSetUserData(self.mem, ud), "CVodeSetUserData", t)?;
            match lmm {
                Lmm::Bdf => {
                    self.check(
                        CVodeSetLinearSolver(self.mem, self.ls, self.a),
                        "CVodeSetLinearSolver",
                        t,
                    )?;
                    self.check(CVodeSetJacFn(self.mem, Some(cv_jac)), "CVodeSetJacFn", t)?;
                }
                Lmm::Adams => {
                    // order 7 at most (CVODE's default is 12): the dense
                    // output is then a polynomial of degree 7 at most, which
                    // the mixed conditions' check takes as it is. On smooth
                    // problems the order rarely passes 5; on a slow cosine at
                    // rtol 1e-12, which reaches 11 uncapped, the cap takes
                    // 272 steps instead of 194, with half the error.
                    self.check(CVodeSetMaxOrd(self.mem, ADAMS_MAX_ORDER), "CVodeSetMaxOrd", t)?;
                    if self.nls.is_null() {
                        self.nls = SUNNonlinSol_FixedPoint(self.y, 0, self.ctx);
                    }
                    self.check(
                        CVodeSetNonlinearSolver(self.mem, self.nls),
                        "CVodeSetNonlinearSolver",
                        t,
                    )?;
                }
            }
            self.check(
                CVodeSetMaxNumSteps(self.mem, opts.max_steps as c_long),
                "CVodeSetMaxNumSteps",
                t,
            )?;
            if opts.max_step > 0.0 {
                self.check(CVodeSetMaxStep(self.mem, opts.max_step), "CVodeSetMaxStep", t)?;
            }
            if self.n_q > 0 {
                self.check(CVodeQuadInit(self.mem, Some(cv_quad), self.yq), "CVodeQuadInit", t)?;
                self.quad_tolerances(t)?;
            }
        }
        self.lmm = lmm;
        self.methods.push((t, lmm));
        self.fresh = true;
        self.init_roots()
    }

    fn init_roots(&mut self) -> Result<(), SolveError> {
        if self.n_roots == 0 {
            return Ok(());
        }
        let t = self.t_last;
        let dirs = self.root_dirs.as_mut_ptr();
        // SAFETY: `mem` is live; the directions array has one entry per root.
        unsafe {
            match self.kind {
                Kind::Cvode => {
                    self.check(
                        CVodeRootInit(self.mem, self.n_roots as c_int, Some(cv_root)),
                        "CVodeRootInit",
                        t,
                    )?;
                    self.check(CVodeSetRootDirection(self.mem, dirs), "CVodeSetRootDirection", t)?;
                }
                Kind::Ida => {
                    self.check(
                        IDARootInit(self.mem, self.n_roots as c_int, Some(ida_root)),
                        "IDARootInit",
                        t,
                    )?;
                    self.check(IDASetRootDirection(self.mem, dirs), "IDASetRootDirection", t)?;
                }
            }
        }
        Ok(())
    }

    /// An estimate of the largest magnitude of the Jacobian's eigenvalues
    /// (power iteration with Jacobian-vector products), 1/s.
    fn spectral_radius(&mut self, t: f64) -> f64 {
        let n = self.n;
        if n == 0 {
            return 0.0;
        }
        let pr = &mut *self.prob;
        let m = pr.model();
        // SAFETY: y is our serial vector of n values.
        let y = unsafe { slice(self.y, n) }.to_vec();
        let inp = EvalInput { t, y: &y, p: &pr.p, d: &pr.d, u: &pr.u };
        let mut v: Vec<f64> =
            (0..n).map(|i| 1.0 + 0.37 * lsim_ir::math::sin((i as f64) * 1.7)).collect();
        let norm = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
        let nv = norm(&v);
        v.iter_mut().for_each(|x| *x /= nv);
        let mut w = vec![0.0; n];
        let mut rho = 0.0f64;
        for k in 0..40 {
            m.jvp(&inp, &v, &mut pr.work, &mut w);
            let nw = norm(&w);
            if !nw.is_finite() || nw == 0.0 {
                break;
            }
            // complex pairs make the ratio oscillate: keep the largest of
            // the last iterations
            rho = if k >= 25 { rho.max(nw) } else { nw };
            for i in 0..n {
                v[i] = w[i] / nw;
            }
        }
        rho
    }

    /// IDA: makes z consistent (Newton, then homotopy) and y' with it (x'
    /// from the model, z' from the algebraic equations differentiated along
    /// the solution). At the start IDA's own `IDACalcIC` refines the point;
    /// at a restart (`h0`: the step IDA had planned) it is consistent
    /// already, and the first step starts from `h0`, not from IDA's
    /// default of a step that moves y by half a tolerance unit.
    fn consistent(&mut self, t: f64, h0: Option<f64>) -> Result<String, SolveError> {
        let n = self.n;
        let pr = &mut *self.prob;
        // SAFETY: y is our serial vector of n values.
        let y = unsafe { slice(self.y, n) };
        let solved = self
            .z_solved
            .take()
            .is_some_and(|(ts, ys, ds)| ts == t && ys.as_slice() == &y[..] && ds == pr.d);
        let outcome = if solved {
            crate::init::InitOutcome::default()
        } else {
            consistent_z(
                pr.model(),
                &self.info,
                &pr.jac,
                t,
                y,
                &pr.p,
                &pr.d,
                &pr.u,
                &InitSettings { rtol: self.opts.rtol, atol: self.opts.atol, max_iterations: 50 },
            )?
        };
        // y' at the consistent point
        // SAFETY: yp is our serial vector of n values.
        let yp = unsafe { slice(self.yp, n) };
        crate::init::rates(pr.model(), &pr.jac, t, y, &pr.p, &pr.d, &pr.u, yp, &mut pr.work);
        // SAFETY: `mem` is a live IDA memory; y and yp are its vectors.
        unsafe {
            self.check(IDAReInit(self.mem, t, self.y, self.yp), "IDAReInit", t)?;
            if self.n_q > 0 {
                self.check(IDAQuadReInit(self.mem, self.yq), "IDAQuadReInit", t)?;
            }
            match h0 {
                None => {
                    let h = (1e-3 * (self.t_end - t).abs()).max(1e-9);
                    self.set_id(false, t)?;
                    let calc = self.check(
                        IDACalcIC(self.mem, IDA_YA_YDP_INIT, t + h),
                        "the consistent initialisation (IDACalcIC)",
                        t,
                    );
                    // iteration variables their equations do not decide at
                    // the start (a singular Jacobian there, the start values
                    // solving them exactly): told as the start's failure
                    if let (Err(SolveError::Integrator { message, .. }), Some(u)) =
                        (&calc, &outcome.undecided)
                    {
                        let n_x = self.prob.layout.n_x;
                        let why = u.describe(
                            |k| {
                                self.info
                                    .residual_labels
                                    .get(k)
                                    .cloned()
                                    .unwrap_or_else(|| format!("residual {k}"))
                            },
                            |k| self.info.y_names.get(n_x + k).cloned().unwrap_or_default(),
                        );
                        return Err(SolveError::Initialisation {
                            t,
                            message: format!(
                                "{why}, and the integrator could not start from them \
                                 ({message}). Give start values that the equations decide, or \
                                 leave out the equation that depends on the others"
                            ),
                        });
                    }
                    calc?;
                    self.check(
                        IDAGetConsistentIC(self.mem, self.y, self.yp),
                        "IDAGetConsistentIC",
                        t,
                    )?;
                    self.set_id(true, t)?;
                }
                Some(h) => {
                    let pr = &mut *self.prob;
                    let h0 = crate::init::first_step(
                        pr.model(),
                        t,
                        slice(self.y, n),
                        slice(self.yp, n),
                        &pr.p,
                        &pr.d,
                        &pr.u,
                        &InitSettings {
                            rtol: self.opts.rtol,
                            atol: self.opts.atol,
                            max_iterations: 0,
                        },
                        &self.info.y_nominal,
                        h,
                        &mut pr.work,
                    );
                    self.check(IDASetInitStep(self.mem, h0), "IDASetInitStep", t)?;
                }
            }
        }
        self.fresh = true;
        Ok(outcome.describe())
    }

    /// IDA's id vector, which `IDACalcIC` reads to tell the states (1)
    /// from the iteration variables (0) and the error test reads as its
    /// mask under `IDASetSuppressAlg` (and nothing else in IDAS reads):
    /// where the dummy derivatives alone are left out of the test
    /// (`mask`), the mask (`masked`) stands in for the id at every step and
    /// the true id only for `IDACalcIC`.
    fn set_id(&mut self, masked: bool, t: f64) -> Result<(), SolveError> {
        if self.mask.is_null() {
            return Ok(());
        }
        let v = if masked { self.mask } else { self.id };
        // SAFETY: `mem` is a live IDA memory; `v` one of our vectors of n
        // values (IDASetId copies it).
        unsafe { self.check(IDASetId(self.mem, v), "IDASetId", t).map(|_| ()) }
    }

    fn counters(&self) -> SolverStats {
        let mut s = SolverStats::default();
        let mut x: c_long = 0;
        if self.mem.is_null() {
            return s;
        }
        // SAFETY: `mem` is live; these only read counters.
        unsafe {
            match self.kind {
                Kind::Cvode => {
                    CVodeGetNumSteps(self.mem, &mut x);
                    s.steps = x as u64;
                    CVodeGetNumRhsEvals(self.mem, &mut x);
                    s.rhs_evals = x as u64;
                    if self.lmm == Lmm::Bdf {
                        CVodeGetNumJacEvals(self.mem, &mut x);
                        s.jac_evals = x as u64;
                        CVodeGetNumLinSolvSetups(self.mem, &mut x);
                        s.lin_setups = x as u64;
                    }
                    CVodeGetNumErrTestFails(self.mem, &mut x);
                    s.err_test_fails = x as u64;
                    CVodeGetNumNonlinSolvConvFails(self.mem, &mut x);
                    s.nonlin_fails = x as u64;
                }
                Kind::Ida => {
                    IDAGetNumSteps(self.mem, &mut x);
                    s.steps = x as u64;
                    IDAGetNumResEvals(self.mem, &mut x);
                    s.rhs_evals = x as u64;
                    IDAGetNumJacEvals(self.mem, &mut x);
                    s.jac_evals = x as u64;
                    IDAGetNumLinSolvSetups(self.mem, &mut x);
                    s.lin_setups = x as u64;
                    IDAGetNumErrTestFails(self.mem, &mut x);
                    s.err_test_fails = x as u64;
                    IDAGetNumNonlinSolvConvFails(self.mem, &mut x);
                    s.nonlin_fails = x as u64;
                }
            }
        }
        s
    }

    /// The last step's start (the dense output is valid on [start, t_last]).
    fn last_step_start(&self) -> f64 {
        if self.fresh {
            return self.t_last;
        }
        let mut h = 0.0;
        // SAFETY: `mem` is live.
        unsafe {
            match self.kind {
                Kind::Cvode => CVodeGetLastStep(self.mem, &mut h),
                Kind::Ida => IDAGetLastStep(self.mem, &mut h),
            };
        }
        self.t_last - h
    }

    /// Adams in trouble: back to BDF from the current point.
    /// From Adams to BDF at `t` (the last step's end), `why`: a new memory,
    /// the integrals carried over (read at `t` before the old memory goes).
    fn switch_to_bdf(&mut self, t: f64, why: &str) -> Result<(), SolveError> {
        self.notes.push(format!("switched from Adams to BDF at t = {t:.6} s ({why})"));
        if self.n_q > 0 {
            let mut q = vec![0.0; self.n_q];
            self.quadrature(t, &mut q)?;
            // SAFETY: yq holds n_q values.
            unsafe { slice(self.yq, self.n_q).copy_from_slice(&q) };
        }
        self.create_cvode(Lmm::Bdf, t)
    }

    fn adams_struggles(&self) -> bool {
        let c = self.counters();
        c.nonlin_fails >= 10 && c.nonlin_fails * 10 >= c.steps
    }
}

impl Integrator for Sundials<'_> {
    fn name(&self) -> &'static str {
        match (self.kind, self.lmm) {
            (Kind::Cvode, Lmm::Bdf) => "SUNDIALS CVODE (BDF)",
            (Kind::Cvode, Lmm::Adams) => "SUNDIALS CVODE (Adams)",
            (Kind::Ida, _) => "SUNDIALS IDA (BDF, DAE)",
        }
    }

    fn step(&mut self, t_stop: f64) -> Result<Step, SolveError> {
        // a switch the last step asked for, now that the run loop is done
        // with that step (its dense output, its integrals)
        if let Some(why) = self.bdf_next.take() {
            self.switch_to_bdf(self.t_last, why)?;
        }
        let mut t = self.t_last;
        // SAFETY: `mem` is live; y/yp are its vectors.
        let flag = unsafe {
            match self.kind {
                Kind::Cvode => {
                    self.check(CVodeSetStopTime(self.mem, t_stop), "CVodeSetStopTime", t)?;
                    CVode(self.mem, t_stop, self.y, &mut t, CV_ONE_STEP)
                }
                Kind::Ida => {
                    self.check(IDASetStopTime(self.mem, t_stop), "IDASetStopTime", t)?;
                    IDASolve(self.mem, t_stop, &mut t, self.y, self.yp, IDA_ONE_STEP)
                }
            }
        };
        if flag < 0 {
            // Adams that cannot converge: the model is stiff here after all
            // (the failed attempt leaves the memory at the last step's end:
            // its state, its integrals)
            if self.kind == Kind::Cvode && self.lmm == Lmm::Adams && self.auto {
                self.switch_to_bdf(self.t_last, "the fixed-point iteration failed")?;
                return self.step(t_stop);
            }
            // IDA's error test failing repeatedly (ten times, IDAS's
            // MXNEF, the step cut by four from the second on): what lies
            // ahead is a kink the history (its order, its differences)
            // cannot cross, such as a breakpoint of a table read along time
            // that the run stops at without a restart, where an iteration
            // variable that is a derivative (`der(fd.w_out)`, from index
            // reduction) changes its slope after a long steady stretch. A
            // fresh start from the last step's end, its rates from the
            // model, crosses it (`tests/error_test.rs`). Once per point: a
            // second failure there is the model's. Not CVODE's: from its
            // fourth failure it lowers the order by one at each (CVODES'
            // MXNEF1) and at order 1 reloads its history from the model,
            // stopping at the seventh (MXNEF), so the reload comes only
            // from order 3 or lower (an Adams step at order 12 meets the
            // seventh failure at order 9), and an ODE's error at such a
            // kink falls with the step;
            // it crosses one after a smooth stretch at a high order (the
            // same test) and reached its limit in none of 132 probe runs
            // with kinks and jumps (Adams and BDF, rtol 1e-4 … 1e-12)
            if self.kind == Kind::Ida
                && flag == IDA_ERR_FAIL
                && !self.fresh
                && self.retried_at != Some(self.t_last)
            {
                self.retried_at = Some(self.t_last);
                self.error_restarts += 1;
                let y = self.y().to_vec();
                self.restart(self.t_last, &y)?;
                return self.step(t_stop);
            }
            let what = match self.kind {
                Kind::Cvode => "CVODE",
                Kind::Ida => "IDA",
            };
            return Err(flag_error(flag, what, self.t_last, &self.err));
        }
        self.t_last = t;
        self.fresh = false;
        self.t_step_start = self.last_step_start();
        // Adams struggling (it got there, with many convergence failures):
        // BDF from here on, but only from the next step, so that this one
        // keeps its dense output and is reported as it ended (at a root, at
        // the stop time)
        if self.kind == Kind::Cvode && self.lmm == Lmm::Adams && self.auto && self.adams_struggles()
        {
            self.bdf_next = Some("repeated convergence failures");
        }
        Ok(match (self.kind, flag) {
            (Kind::Cvode, CV_ROOT_RETURN) | (Kind::Ida, IDA_ROOT_RETURN) => {
                let mut info = vec![0 as c_int; self.n_roots];
                // SAFETY: `info` has one entry per root.
                unsafe {
                    match self.kind {
                        Kind::Cvode => CVodeGetRootInfo(self.mem, info.as_mut_ptr()),
                        Kind::Ida => IDAGetRootInfo(self.mem, info.as_mut_ptr()),
                    };
                }
                Step::Root(t, info)
            }
            (Kind::Cvode, CV_TSTOP_RETURN) | (Kind::Ida, IDA_TSTOP_RETURN) => Step::Stopped(t),
            _ => Step::Internal(t),
        })
    }

    fn y(&self) -> &[f64] {
        // SAFETY: y is our serial vector of n values.
        unsafe { slice(self.y, self.n) }
    }

    fn interpolate(&mut self, t: f64, out: &mut [f64]) -> Result<(), SolveError> {
        if t == self.t_last || self.fresh {
            out.copy_from_slice(self.y());
            return Ok(());
        }
        let t = t.clamp(self.t_step_start, self.t_last);
        // SAFETY: `mem` is live; tmp is a vector of n values.
        unsafe {
            let flag = match self.kind {
                Kind::Cvode => CVodeGetDky(self.mem, t, 0, self.tmp),
                Kind::Ida => IDAGetDky(self.mem, t, 0, self.tmp),
            };
            self.check(flag, "the dense output", t)?;
            out.copy_from_slice(slice(self.tmp, self.n));
        }
        Ok(())
    }

    fn interpolate_select(
        &mut self,
        t: f64,
        idx: &[usize],
        out: &mut [f64],
    ) -> Result<(), SolveError> {
        if t == self.t_last || self.fresh {
            let y = self.y();
            for (o, i) in out.iter_mut().zip(idx) {
                *o = y[*i];
            }
            return Ok(());
        }
        let t = t.clamp(self.t_step_start, self.t_last);
        // usize and sunindextype (i64) have the same layout on the 64-bit
        // targets the engine builds for, and the indices are small
        const _: () = assert!(size_of::<usize>() == size_of::<sunindextype>());
        let sel = idx.as_ptr() as *const sunindextype;
        // SAFETY: `mem` is live; `idx` and `out` have the same length.
        let flag = unsafe {
            match self.kind {
                Kind::Cvode => {
                    lsim_cvode_dky_select(self.mem, t, idx.len() as c_int, sel, out.as_mut_ptr())
                }
                Kind::Ida => {
                    lsim_ida_dky_select(self.mem, t, idx.len() as c_int, sel, out.as_mut_ptr())
                }
            }
        };
        self.check(flag, "the dense output", t)?;
        Ok(())
    }

    fn interpolate_select_many(
        &mut self,
        ts: &[f64],
        idx: &[usize],
        out: &mut [f64],
    ) -> Result<(), SolveError> {
        let n = idx.len();
        debug_assert_eq!(out.len(), ts.len() * n);
        if n == 0 {
            return Ok(());
        }
        const _: () = assert!(size_of::<usize>() == size_of::<sunindextype>());
        // (the cases interpolate_select answers without the history, one
        // by one)
        if self.fresh || ts.contains(&self.t_last) {
            return self.select_one_by_one(ts, idx, out);
        }
        // the step's polynomial for the entries asked for, as the
        // integrator holds it (as `dense_output` reads it)
        const MOST: usize = 13;
        let mut coef = std::mem::take(&mut self.poly_buf);
        coef.resize(n * MOST, 0.0);
        let sel = idx.as_ptr() as *const sunindextype;
        let mut info = [0.0; 3];
        let mut psi = [0.0; MOST];
        let mut q: c_int = 0;
        // SAFETY: `mem` is live; `coef` holds `n · MOST` values, `info` 3,
        // `psi` MOST.
        let flag = unsafe {
            match self.kind {
                Kind::Cvode => lsim_cvode_dense_select(
                    self.mem,
                    n as c_int,
                    sel,
                    coef.len() as c_int,
                    coef.as_mut_ptr(),
                    info.as_mut_ptr(),
                    &mut q,
                ),
                Kind::Ida => lsim_ida_dense_select(
                    self.mem,
                    n as c_int,
                    sel,
                    coef.len() as c_int,
                    coef.as_mut_ptr(),
                    psi.as_mut_ptr(),
                    info.as_mut_ptr(),
                    &mut q,
                ),
            }
        };
        if flag < 0 {
            self.poly_buf = coef;
            return self.select_one_by_one(ts, idx, out);
        }
        let span = (self.t_step_start, self.t_last);
        let mut buf = std::mem::take(&mut self.lane_buf);
        buf.resize(LANE_ROWS * BLOCK, 0.0);
        let ok = match self.kind {
            Kind::Cvode => cvode_dky_lanes(ts, span, &coef, n, q as usize, info, out, &mut buf),
            Kind::Ida => ida_dky_lanes(ts, span, &coef, n, q as usize, &psi, info, out, &mut buf),
        };
        self.poly_buf = coef;
        self.lane_buf = buf;
        if !ok {
            // a time outside the step: named as interpolate_select names it
            return self.select_one_by_one(ts, idx, out);
        }
        Ok(())
    }

    fn dense_output(
        &mut self,
        t0: f64,
        idx: &[usize],
        out: &mut DenseOutput,
    ) -> Result<bool, SolveError> {
        if self.fresh {
            // no step since the start or a restart: the state, constant
            let y = self.y();
            let ys: Vec<f64> = idx.iter().map(|i| y[*i]).collect();
            out.constant(self.t_last, ys.into_iter());
            return Ok(true);
        }
        // CVODE's Nordsieck array holds up to 13 vectors, IDA's divided
        // differences up to 6 (the shims write q + 1 per entry)
        const MOST: usize = 13;
        let n = idx.len();
        let mut coef = std::mem::take(&mut out.coef);
        if coef.len() < n * MOST {
            coef.resize(n * MOST, 0.0);
        }
        const _: () = assert!(size_of::<usize>() == size_of::<sunindextype>());
        let sel = idx.as_ptr() as *const sunindextype;
        let mut info = [0.0; 3];
        let mut psi = [0.0; MOST];
        let mut q: c_int = 0;
        // SAFETY: `mem` is live; `coef` holds at least `n · MOST` values,
        // `info` 3, `psi` MOST.
        let flag = unsafe {
            match self.kind {
                Kind::Cvode => lsim_cvode_dense_select(
                    self.mem,
                    n as c_int,
                    sel,
                    coef.len() as c_int,
                    coef.as_mut_ptr(),
                    info.as_mut_ptr(),
                    &mut q,
                ),
                Kind::Ida => lsim_ida_dense_select(
                    self.mem,
                    n as c_int,
                    sel,
                    coef.len() as c_int,
                    coef.as_mut_ptr(),
                    psi.as_mut_ptr(),
                    info.as_mut_ptr(),
                    &mut q,
                ),
            }
        };
        self.check(flag, "the dense output's polynomial", self.t_last)?;
        let q = q as usize;
        let (tn, step) = match self.kind {
            Kind::Cvode => (info[0], info[2]),
            Kind::Ida => (info[0], info[1]),
        };
        // the part of the step asked for must lie inside the last step
        let fuzz = 100.0 * f64::EPSILON * (tn.abs() + step.abs());
        if t0 < tn - step.abs() - fuzz {
            out.coef = coef;
            return Ok(false);
        }
        out.origin = tn;
        out.nodes.resize(q, 0.0);
        out.scales.resize(q, 0.0);
        match self.kind {
            Kind::Cvode => {
                out.nodes.fill(0.0);
                out.scales.fill(info[1]);
            }
            Kind::Ida => {
                for (i, (x, s)) in out.nodes.iter_mut().zip(&mut out.scales).enumerate() {
                    *x = if i == 0 { 0.0 } else { -psi[i - 1] };
                    *s = psi[i];
                }
            }
        }
        // (the values past the last entry's are left: not cleared, nor
        // filled again on the next step)
        out.coef = coef;
        out.err.resize(n, 0.0);
        out.err.fill(0.0);
        Ok(true)
    }

    fn discrete_mut(&mut self) -> &mut [f64] {
        &mut self.prob.d
    }

    fn set_params(&mut self, p: &[f64]) -> bool {
        if p.len() != self.prob.p.len() {
            return false;
        }
        self.prob.p.copy_from_slice(p);
        true
    }

    fn set_root_sides(&mut self, sides: &[f64], holds: &[f64]) {
        self.prob.zero.set(sides, holds);
    }

    fn set_root_mask(&mut self, mask: &[bool]) -> bool {
        self.prob.zero.mask(mask);
        true
    }

    fn restart(&mut self, t: f64, y: &[f64]) -> Result<(), SolveError> {
        // the integrals at t before the memory is reset
        if self.n_q > 0 {
            let mut q = vec![0.0; self.n_q];
            self.quadrature(t, &mut q)?;
            // SAFETY: yq is our vector of n_q values.
            unsafe { slice(self.yq, self.n_q).copy_from_slice(&q) };
        }
        let h_last = (self.t_last - self.last_step_start()).abs();
        // the step the integrator had planned next (0 before its first
        // step: then it chooses)
        let mut h_next = 0.0;
        if !self.fresh {
            // SAFETY: `mem` is live.
            unsafe {
                match self.kind {
                    Kind::Cvode => CVodeGetCurrentStep(self.mem, &mut h_next),
                    Kind::Ida => IDAGetCurrentStep(self.mem, &mut h_next),
                };
            }
        }
        let h_next = h_next.abs();
        self.done.restarts += 1;
        // SAFETY: y is our serial vector of n values.
        unsafe { slice(self.y, self.n).copy_from_slice(y) };
        match self.kind {
            Kind::Cvode => {
                // re-check the method where the dynamics may have changed
                let mut lmm = self.lmm;
                if let Some(why) = self.bdf_next.take() {
                    // the last step asked for BDF
                    self.notes.push(format!("switched from Adams to BDF at t = {t:.6} s ({why})"));
                    lmm = Lmm::Bdf;
                } else if self.auto {
                    let rho = self.spectral_radius(t);
                    let want = if self.lmm == Lmm::Bdf && h_last > 0.0 && rho * h_last < 0.2 {
                        Lmm::Adams
                    } else if self.lmm == Lmm::Adams && rho * h_last > 1.5 {
                        Lmm::Bdf
                    } else {
                        self.lmm
                    };
                    if want != self.lmm {
                        self.notes.push(format!(
                            "switched to {} at t = {t:.6} s (spectral radius {rho:.3e} 1/s, last step {h_last:.3e} s)",
                            if want == Lmm::Adams { "Adams" } else { "BDF" }
                        ));
                        lmm = want;
                    }
                }
                self.t_last = t;
                if lmm != self.lmm {
                    // a new memory (the old one's counters are banked there)
                    self.create_cvode(lmm, t)?;
                } else {
                    self.done += self.counters();
                    // SAFETY: `mem` is live; y is its vector.
                    unsafe {
                        self.check(CVodeReInit(self.mem, t, self.y), "CVodeReInit", t)?;
                        if self.n_q > 0 {
                            self.check(CVodeQuadReInit(self.mem, self.yq), "CVodeQuadReInit", t)?;
                        }
                    }
                    self.fresh = true;
                    self.init_roots()?;
                }
                let h0 = if h_next > 0.0 {
                    let pr = &mut *self.prob;
                    let mut yp = vec![0.0; self.n];
                    crate::init::rates(
                        pr.model(),
                        &pr.jac,
                        t,
                        y,
                        &pr.p,
                        &pr.d,
                        &pr.u,
                        &mut yp,
                        &mut pr.work,
                    );
                    crate::init::first_step(
                        pr.model(),
                        t,
                        y,
                        &yp,
                        &pr.p,
                        &pr.d,
                        &pr.u,
                        &InitSettings {
                            rtol: self.opts.rtol,
                            atol: self.opts.atol,
                            max_iterations: 0,
                        },
                        &self.info.y_nominal,
                        h_next,
                        &mut pr.work,
                    )
                } else {
                    0.0
                };
                // SAFETY: `mem` is live.
                unsafe { self.check(CVodeSetInitStep(self.mem, h0), "CVodeSetInitStep", t)? };
            }
            Kind::Ida => {
                self.done += self.counters();
                self.t_last = t;
                self.init_roots()?;
                self.consistent(t, Some(h_next))?;
            }
        }
        Ok(())
    }

    fn resume(&mut self, t: f64) -> bool {
        // the discrete values are the problem's already; the history stays
        !self.fresh && t == self.t_last
    }

    fn planned_step(&self) -> f64 {
        if self.fresh {
            return 0.0;
        }
        let mut h = 0.0;
        // SAFETY: `mem` is live.
        unsafe {
            match self.kind {
                Kind::Cvode => CVodeGetCurrentStep(self.mem, &mut h),
                Kind::Ida => IDAGetCurrentStep(self.mem, &mut h),
            };
        }
        h.abs()
    }

    fn consistent_z(&mut self, t: f64, y: &mut [f64], d: &[f64]) -> Result<(), SolveError> {
        if self.prob.layout.n_z == 0 {
            return Ok(());
        }
        self.consistent_z_aside(t, y, d)?;
        self.z_solved = Some((t, y.to_vec(), d.to_vec()));
        Ok(())
    }

    fn consistent_z_aside(&mut self, t: f64, y: &mut [f64], d: &[f64]) -> Result<(), SolveError> {
        if self.prob.layout.n_z == 0 {
            return Ok(());
        }
        let pr = &*self.prob;
        consistent_z_with(
            pr.model(),
            &self.info,
            &pr.jac,
            t,
            y,
            &pr.p,
            d,
            &pr.u,
            &InitSettings { rtol: self.opts.rtol, atol: self.opts.atol, max_iterations: 50 },
            &mut self.z_scratch,
        )?;
        Ok(())
    }

    fn stats(&self) -> SolverStats {
        let mut s = self.done;
        s += self.counters();
        let r = &self.prob.resolve;
        s.books_points += r.points;
        s.books_not_resolved += r.not_resolved;
        s.books_updates += r.updates;
        s.books_factorisations += r.factorisations;
        s
    }

    fn set_quadratures(&mut self, q: &[f64]) -> Result<bool, SolveError> {
        if q.len() != self.n_q || !self.fresh {
            return Ok(false);
        }
        if self.n_q == 0 {
            return Ok(true);
        }
        let t = self.t_last;
        // SAFETY: yq is our vector of n_q values; `mem` is live with
        // quadratures initialised and has not stepped since its start.
        unsafe {
            slice(self.yq, self.n_q).copy_from_slice(q);
            match self.kind {
                Kind::Cvode => {
                    self.check(CVodeQuadReInit(self.mem, self.yq), "CVodeQuadReInit", t)?;
                }
                Kind::Ida => {
                    self.check(IDAQuadReInit(self.mem, self.yq), "IDAQuadReInit", t)?;
                }
            }
        }
        Ok(true)
    }

    fn quadrature(&mut self, t: f64, out: &mut [f64]) -> Result<(), SolveError> {
        if self.n_q == 0 {
            return Ok(());
        }
        if self.fresh {
            // right after a (re)start, before any step: the values set then
            // SAFETY: yq holds n_q values.
            out.copy_from_slice(unsafe { slice(self.yq, self.n_q) });
            return Ok(());
        }
        // SAFETY: `mem` is live with quadratures; tq is a vector of n_q.
        unsafe {
            let flag = if t == self.t_last {
                let mut tret = 0.0;
                match self.kind {
                    Kind::Cvode => CVodeGetQuad(self.mem, &mut tret, self.tq),
                    Kind::Ida => IDAGetQuad(self.mem, &mut tret, self.tq),
                }
            } else {
                let t = t.clamp(self.last_step_start(), self.t_last);
                match self.kind {
                    Kind::Cvode => CVodeGetQuadDky(self.mem, t, 0, self.tq),
                    Kind::Ida => IDAGetQuadDky(self.mem, t, 0, self.tq),
                }
            };
            self.check(flag, "the energy integrals", t)?;
            out.copy_from_slice(slice(self.tq, self.n_q));
        }
        Ok(())
    }

    fn local_error(&mut self, out: &mut [f64]) -> bool {
        if self.fresh {
            return false;
        }
        // SAFETY: `mem` is live; ele and ewt are vectors of n values.
        unsafe {
            let (a, b) = match self.kind {
                Kind::Cvode => (
                    CVodeGetEstLocalErrors(self.mem, self.ele),
                    CVodeGetErrWeights(self.mem, self.ewt),
                ),
                Kind::Ida => {
                    (IDAGetEstLocalErrors(self.mem, self.ele), IDAGetErrWeights(self.mem, self.ewt))
                }
            };
            if a < 0 || b < 0 {
                return false;
            }
            let (e, w) = (slice(self.ele, self.n), slice(self.ewt, self.n));
            for i in 0..self.n {
                out[i] = (e[i] * w[i]).abs();
            }
        }
        true
    }

    fn method(&self) -> String {
        let name = |l: Lmm| if l == Lmm::Adams { "Adams" } else { "BDF" };
        let mut parts: Vec<String> = vec![];
        for (k, (t, l)) in self.methods.iter().enumerate() {
            if k == 0 {
                parts.push(name(*l).into());
            } else if self.methods[k - 1].1 != *l {
                parts.push(format!("{} from t = {t:.6} s", name(*l)));
            }
        }
        parts.join(", then ")
    }

    fn setup_notes(&self) -> Vec<String> {
        let mut n = self.notes.clone();
        if self.error_restarts > 0 {
            n.push(format!(
                "the error test failed repeatedly at {} point{}: the integrator restarted at the \
                 last step's end each time and went on (a kink its history could not cross)",
                self.error_restarts,
                if self.error_restarts == 1 { "" } else { "s" }
            ));
        }
        if self.prob.lin == Lin::Sparse {
            // SAFETY: `ls` is our faer solver.
            let st = unsafe { crate::faer_ls::stats(self.ls) };
            n.push(format!(
                "sparse LU: {} symbolic analyses, {} factorisations, {} solves",
                st.symbolic, st.numeric, st.solves
            ));
        }
        n
    }
}

impl Drop for Sundials<'_> {
    fn drop(&mut self) {
        // SAFETY: frees what `new` created, once.
        unsafe {
            match self.kind {
                Kind::Cvode => CVodeFree(&mut self.mem),
                Kind::Ida => IDAFree(&mut self.mem),
            }
            SUNLinSolFree(self.ls);
            if !self.nls.is_null() {
                SUNNonlinSolFree(self.nls);
            }
            SUNMatDestroy(self.a);
            for v in [self.y, self.yp, self.tmp, self.id, self.atol, self.ele, self.ewt] {
                N_VDestroy(v);
            }
            for v in [self.yq, self.tq, self.mask] {
                if !v.is_null() {
                    N_VDestroy(v);
                }
            }
            SUNContext_Free(&mut self.ctx);
        }
    }
}
