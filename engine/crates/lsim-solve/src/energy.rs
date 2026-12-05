//! The energy books (DESIGN.md, *Energy books*).
//!
//! For every primitive part with physical ports, integrated as quadratures
//! next to the states ([`Integrand`]): the energy that entered it through
//! its ports (∫ Σ across × through dt), the energy it turned into heat
//! (∫ loss dt) and the change of the energy it stores (∫ dE/dt dt, the rate
//! along the solution, `y'` the model's own `x' = f(t, x, z)` for the states
//! and the integrator's rate for the iteration variables), all at the
//! point where the algebraic equations hold: the integrator's states with
//! the iteration variables solved again (`init::ZResolve`), so a part whose
//! balance holds through an algebraic equation does not book what the
//! integrator's Newton iteration leaves of it. The rate is
//! exact: forward-mode differentiation of the declared stored energy in the
//! direction (1, y') through the assignments ([`crate::StoredRates`]), the
//! model's tables with their interpolants' exact derivatives; a stored
//! energy that reaches a derivative or a previous value through them, or
//! whose rate is not finite there (`sqrt` at zero moving), takes a
//! fourth-order central difference instead, its step moving
//! no entry of y by more than 1e-3 of its size or of its nominal scale
//! (round-off in a difference grows as |E| / step: a full fuel tank holds
//! some 1e9 J). Jumps of the stored energy at events are booked
//! separately, from the states just before and just after.
//!
//! The books of the whole model: what the parts without declared storage
//! or losses supplied (ideal sources and other boundaries: the energy that
//! entered the model) must equal what was lost to heat, plus what vanished
//! at events, plus the change of stored energy. The **closure** is the
//! difference, as a share of the energy throughput (half the sum over all
//! parts of ∫ |power in| dt: each joule leaves one part and enters
//! another). Connections conserve power exactly at every instant, so a
//! closure above round-off means a part whose declared loss or stored
//! energy disagrees with its equations: the run names the parts.
//!
//! The **drift** is separate: the stored energy computed from the states at
//! the end minus the books' (integrated) change. It is the integration
//! error of the energies (the solution satisfies its equations only to the
//! tolerance), of the order of rtol; the one-click tighter run shrinks it.

use crate::ad::{self, Dual, DualEnv};
use crate::info::{ChannelEnv, EnergyInfo, RunInfo, StoredRates, VarSource};
use lsim_ir::eval::eval;
use lsim_ir::runtime::{
    BooksCover, BooksKernel, BooksPart, BooksSpec, EvalInput, Layout, ModelFunctions, RateSource,
};
use lsim_ir::{ParamId, VarId};
use std::sync::Arc;

/// Where one part's integrals sit.
#[derive(Clone, Copy, Debug)]
struct Slot {
    /// ∫ power in
    power: usize,
    /// ∫ |power in|
    abs: usize,
    /// ∫ loss
    loss: Option<usize>,
    /// ∫ d(stored)/dt
    stored: Option<usize>,
}

fn slots(info: &EnergyInfo) -> (Vec<Slot>, usize) {
    let mut n = 0;
    let s = info
        .parts
        .iter()
        .map(|p| {
            let mut take = || {
                n += 1;
                n - 1
            };
            Slot {
                power: take(),
                abs: take(),
                loss: p.loss.as_ref().map(|_| take()),
                stored: p.stored.as_ref().map(|_| take()),
            }
        })
        .collect();
    (s, n)
}

/// The quadrature integrand: for each part ∫ power in, ∫ |power in| and,
/// when it declares them, ∫ loss and ∫ d(stored)/dt.
pub struct Integrand {
    info: Arc<EnergyInfo>,
    rates: Arc<StoredRates>,
    sources: Arc<[VarSource]>,
    nominal: Vec<f64>,
    /// per flat variable: its step in `rates.chain` (usize::MAX: none)
    pos: Vec<usize>,
    jets: Vec<Option<Dual>>,
    vars: Vec<f64>,
    shifted: Vec<f64>,
    stored: Vec<[f64; 4]>,
    /// per part: its rate needs the finite difference at this evaluation
    differ: Vec<bool>,
    slots: Vec<Slot>,
    any_stored: bool,
    n: usize,
    /// the model's compiled kernel of these integrands, its scratch and
    /// what it covers per part (the rest interpreted)
    kernel: Option<Arc<dyn BooksKernel>>,
    kwork: Vec<f64>,
    cover: Vec<BooksCover>,
    /// some exact stored energy's rate is interpreted (it needs the
    /// chain's dual numbers)
    jets_needed: bool,
}

/// A stored energy's variables with their rates along the solution: the
/// leaves from y' (states, iteration variables), the chain's from its
/// steps computed so far.
struct Along<'a> {
    t: f64,
    model: &'a dyn ModelFunctions,
    params: &'a [f64],
    vars: &'a [f64],
    ydot: &'a [f64],
    sources: &'a [VarSource],
    pos: &'a [usize],
    jets: &'a [Option<Dual>],
    upto: usize,
}

impl DualEnv for Along<'_> {
    fn var(&self, v: VarId) -> Result<Dual, ()> {
        let k = v.0 as usize;
        let at = self.pos.get(k).copied().unwrap_or(usize::MAX);
        if at != usize::MAX {
            return match self.jets.get(at) {
                Some(Some(j)) if at < self.upto => Ok(*j),
                _ => Err(()),
            };
        }
        let v = self.vars[k];
        Ok(match self.sources.get(k) {
            Some(VarSource::Y(i)) => Dual { v, d: self.ydot[*i] },
            Some(VarSource::NegY(i)) => Dual { v, d: -self.ydot[*i] },
            Some(VarSource::Computed) | None => return Err(()),
            Some(_) => Dual { v, d: 0.0 },
        })
    }
    fn param(&self, p: ParamId) -> f64 {
        self.params[p.0 as usize]
    }
    fn time(&self) -> Result<Dual, ()> {
        Ok(Dual { v: self.t, d: 1.0 })
    }
    fn table(&self, k: u32, order: &[u8], args: &[f64]) -> Option<(f64, lsim_ir::interp::Rates)> {
        crate::info::table_at(self.model, k, order, args)
    }
}

impl Integrand {
    /// The integrand of `energy`'s books for a model of layout `l` run with
    /// `info`.
    pub fn new(energy: &Arc<EnergyInfo>, info: &RunInfo, l: &Layout) -> Self {
        let (slots, n) = slots(energy);
        let rates = info
            .stored_rates
            .clone()
            .filter(|r| r.exact.len() == energy.parts.len())
            .unwrap_or_else(|| Arc::new(StoredRates::from_sources(energy, &info.var_sources)));
        let mut pos = vec![usize::MAX; l.n_vars];
        for (k, (v, _)) in rates.chain.iter().enumerate() {
            if let Some(p) = pos.get_mut(*v) {
                *p = k;
            }
        }
        Integrand {
            any_stored: energy.parts.iter().any(|p| p.stored.is_some()),
            stored: vec![[0.0; 4]; energy.parts.len()],
            differ: vec![false; energy.parts.len()],
            jets: vec![None; rates.chain.len()],
            pos,
            sources: info.var_sources.clone().into(),
            nominal: (0..l.n_y()).map(|i| info.y_nominal.get(i).copied().unwrap_or(1.0)).collect(),
            rates,
            info: energy.clone(),
            vars: vec![0.0; l.n_vars],
            shifted: vec![0.0; l.n_y()],
            slots,
            n,
            kernel: None,
            kwork: vec![],
            cover: vec![BooksCover::default(); energy.parts.len()],
            jets_needed: true,
        }
    }

    /// The integrands as a model compiles them
    /// ([`ModelFunctions::books_kernel`]).
    pub fn spec(&self) -> BooksSpec {
        let rates = self
            .sources
            .iter()
            .map(|s| match *s {
                VarSource::Y(i) => RateSource::Y(i),
                VarSource::NegY(i) => RateSource::NegY(i),
                VarSource::Computed => RateSource::Computed,
                VarSource::D(_) | VarSource::NegD(_) | VarSource::U(_) | VarSource::Const(_) => {
                    RateSource::Zero
                }
            })
            .collect();
        BooksSpec {
            parts: self
                .info
                .parts
                .iter()
                .zip(&self.slots)
                .zip(&self.rates.exact)
                .map(|((p, s), exact)| BooksPart {
                    power: p.power.clone(),
                    loss: p.loss.clone(),
                    stored: p.stored.clone(),
                    exact: *exact,
                    power_at: s.power,
                    abs_at: s.abs,
                    loss_at: s.loss,
                    stored_at: s.stored,
                })
                .collect(),
            chain: self.rates.chain.clone(),
            rates,
            n_out: self.n,
        }
    }

    /// The integrands as the model `m` compiles them, where it does
    /// ([`ModelFunctions::books_kernel`]: bitwise what [`Self::eval`]
    /// interprets); the rest stay interpreted.
    pub fn compiled_by(mut self, m: &dyn ModelFunctions) -> Self {
        let Some(k) = m.books_kernel(&self.spec()) else { return self };
        self.cover = (0..self.info.parts.len()).map(|j| k.cover(j)).collect();
        self.jets_needed = self
            .info
            .parts
            .iter()
            .zip(&self.cover)
            .zip(&self.rates.exact)
            .any(|((p, c), exact)| p.stored.is_some() && *exact && !c.stored);
        self.kwork = vec![0.0; k.scratch()];
        self.kernel = Some(k);
        self
    }

    /// Number of integrals.
    pub fn len(&self) -> usize {
        self.n
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// The integrands at `inp`, where y changes at the rate `ydot`.
    pub fn eval(
        &mut self,
        m: &dyn ModelFunctions,
        inp: &EvalInput<'_>,
        ydot: &[f64],
        work: &mut [f64],
        out: &mut [f64],
    ) {
        m.vars(inp, work, &mut self.vars);
        // what the model's kernel computes, bitwise as interpreted below
        if let Some(k) = &self.kernel {
            k.eval(inp.t, &self.vars, ydot, inp.p, &mut self.kwork, out);
        }
        let env = ChannelEnv { t: inp.t, vars: &self.vars, params: inp.p, model: m };
        for ((part, s), c) in self.info.parts.iter().zip(&self.slots).zip(&self.cover) {
            if !c.power {
                let p = eval(&part.power, &env);
                out[s.power] = p;
                out[s.abs] = p.abs();
            }
            if !c.loss
                && let (Some(il), Some(loss)) = (s.loss, &part.loss)
            {
                out[il] = eval(loss, &env);
            }
        }
        if !self.any_stored {
            return;
        }
        // dE/dt along (1, y'), exactly: the chain's variables, then each
        // stored energy, by forward-mode differentiation
        for k in 0..if self.jets_needed { self.rates.chain.len() } else { 0 } {
            let env = Along {
                t: inp.t,
                model: m,
                params: inp.p,
                vars: &self.vars,
                ydot,
                sources: &self.sources,
                pos: &self.pos,
                jets: &self.jets,
                upto: k,
            };
            self.jets[k] = ad::dual(&self.rates.chain[k].1, &env).ok();
        }
        let mut any_differ = false;
        for (j, (part, s)) in self.info.parts.iter().zip(&self.slots).enumerate() {
            let (Some(is), Some(e)) = (s.stored, &part.stored) else { continue };
            self.differ[j] = true;
            if self.rates.exact[j] && self.cover[j].stored {
                // (the kernel wrote the rate; one that is not finite is
                // left to the difference, as below)
                self.differ[j] = !out[is].is_finite();
            } else if self.rates.exact[j] {
                let env = Along {
                    t: inp.t,
                    model: m,
                    params: inp.p,
                    vars: &self.vars,
                    ydot,
                    sources: &self.sources,
                    pos: &self.pos,
                    jets: &self.jets,
                    upto: self.jets.len(),
                };
                // (a rate that is not finite, as of `sqrt` at zero moving
                // away from it, is left to the difference)
                if let Ok(r) = ad::dual(e, &env)
                    && r.d.is_finite()
                {
                    out[is] = r.d;
                    self.differ[j] = false;
                }
            }
            any_differ |= self.differ[j];
        }
        if !any_differ {
            return;
        }
        // the others: a fourth-order central difference (exact for quadratic
        // stored energies) with a step that moves every entry of y by at
        // most 1e-3 of its size or of its nominal scale: its round-off
        // grows as |E| / step
        let mut h = f64::INFINITY;
        for ((y, yd), nom) in inp.y.iter().zip(ydot).zip(&self.nominal) {
            if *yd != 0.0 {
                h = h.min(1e-3 * y.abs().max(*nom) / yd.abs());
            }
        }
        if !h.is_finite() {
            h = 1e-3 * inp.t.abs().max(1e-3);
        }
        for (k, (sign, mult)) in
            [(1.0, 2.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, 2.0)].iter().enumerate()
        {
            let step = sign * mult * h;
            for ((s, y), yd) in self.shifted.iter_mut().zip(inp.y).zip(ydot) {
                *s = y + step * yd;
            }
            let at = EvalInput { t: inp.t + step, y: &self.shifted, ..*inp };
            m.vars(&at, work, &mut self.vars);
            let env = ChannelEnv { t: at.t, vars: &self.vars, params: inp.p, model: m };
            for (j, part) in self.info.parts.iter().enumerate() {
                if let Some(e) = &part.stored {
                    self.stored[j][k] = eval(e, &env);
                }
            }
        }
        for (j, s) in self.slots.iter().enumerate() {
            if let Some(is) = s.stored
                && self.differ[j]
            {
                let e = &self.stored[j];
                out[is] = (-e[0] + 8.0 * e[1] - 8.0 * e[2] + e[3]) / (12.0 * h);
            }
        }
    }
}

impl Clone for Integrand {
    fn clone(&self) -> Self {
        Integrand {
            info: self.info.clone(),
            rates: self.rates.clone(),
            sources: self.sources.clone(),
            nominal: self.nominal.clone(),
            pos: self.pos.clone(),
            jets: self.jets.clone(),
            differ: self.differ.clone(),
            vars: self.vars.clone(),
            shifted: self.shifted.clone(),
            stored: self.stored.clone(),
            slots: self.slots.clone(),
            any_stored: self.any_stored,
            n: self.n,
            kernel: self.kernel.clone(),
            kwork: self.kwork.clone(),
            cover: self.cover.clone(),
            jets_needed: self.jets_needed,
        }
    }
}

/// One part's books, J.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartBooks {
    /// the part's path
    pub path: String,
    /// how a person names it
    pub name: String,
    /// whether it declares stored energy or losses (otherwise it is a
    /// boundary: an ideal source, a ground, a lossless converter)
    pub declared: bool,
    /// energy that entered through its ports (negative: it delivered)
    pub energy_in: f64,
    /// ∫ |power in| dt
    pub throughput: f64,
    /// energy turned into heat
    pub lost: f64,
    /// change of stored energy over the run, from the states
    pub stored_change: f64,
    /// change of stored energy at events, from the states before and after
    pub event_change: f64,
    /// change of stored energy between events, integrated (∫ dE/dt dt)
    pub stored_integral: f64,
    /// the kinetic energy rigid engagements took at events (part of what
    /// the model lost at events): an engaging part (a gearbox at its
    /// shifts) books what its rigid coupling lost as the inertias it ties
    /// together met; a coupling declared to pass the impulse on, when it
    /// alone did, what its relaxation to its relative velocity before the
    /// event lost
    pub impulse_lost: f64,
    /// energy_in - lost - stored_integral: zero when the part's declared
    /// books agree with its equations (declared parts only)
    pub closure: f64,
    /// stored_change - event_change - stored_integral: the integration
    /// error of its energy
    pub drift: f64,
    /// on the output grid: energy in so far
    pub energy_in_t: Vec<f64>,
    /// on the output grid: energy lost so far
    pub lost_t: Vec<f64>,
    /// on the output grid: stored energy from the states (0 when it
    /// declares none)
    pub stored_t: Vec<f64>,
}

/// The whole model's books, J.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnergyBooks {
    /// every primitive part with physical ports
    pub parts: Vec<PartBooks>,
    /// net energy the boundary parts (sources) delivered into the model
    pub supplied: f64,
    /// energy lost to heat
    pub lost: f64,
    /// energy that vanished at events (stored energy before minus after)
    pub event_loss: f64,
    /// of it, what rigid engagements took (gear shifts: the kinetic energy
    /// an impulse that keeps the momentum loses)
    pub impulse_loss: f64,
    /// of that, what the couplings declared to pass the impulse on lost as
    /// they relaxed (booked to the coupling when one did, to the event when
    /// several did); the rest is the engaging parts' (the gearboxes')
    pub impulse_link_loss: f64,
    /// change of the stored energy between events, integrated
    pub stored_integral: f64,
    /// change of the stored energy over the run, from the states
    pub stored_change: f64,
    /// half the sum of every part's ∫ |power in| dt
    pub throughput: f64,
    /// supplied - lost - stored_integral: zero up to round-off when every
    /// part's books agree with its equations
    pub closure: f64,
    /// |closure| / throughput
    pub relative_closure: f64,
    /// stored_change - event change - stored_integral: the integration
    /// error of the energies
    pub drift: f64,
    /// |drift| / throughput
    pub relative_drift: f64,
    /// the integrals were under the integrator's error control
    /// ([`crate::SolverOptions::energy_error_control`]); without it they
    /// ride on the states' steps and can be far off (the drift says how
    /// far), while the closure, which compares them with each other, can
    /// still be zero
    pub error_controlled: bool,
    /// the points the books were evaluated at (one per step), and of them
    /// those whose iteration variables were not solved again to the
    /// tolerance ([`crate::SolverStats::books_not_resolved`]): there the
    /// books integrate what is left of the integrator's Newton iteration
    pub points: u64,
    /// (see `points`)
    pub points_not_resolved: u64,
}

impl EnergyBooks {
    /// The parts whose books close worst, worst first.
    pub fn worst_parts(&self, n: usize) -> Vec<&PartBooks> {
        let mut p: Vec<&PartBooks> = self.parts.iter().filter(|p| p.declared).collect();
        p.sort_by(|a, b| b.closure.abs().total_cmp(&a.closure.abs()));
        p.truncate(n);
        p
    }

    /// A sentence for the report.
    pub fn summary(&self) -> String {
        let control = if self.error_controlled {
            ""
        } else {
            " (integrals without error control: they ride on the states' steps, the drift says how far off they are)"
        };
        let unsolved = if self.points_not_resolved > 0 {
            format!(
                " ({} of the books' {} points not solved again to the tolerance)",
                self.points_not_resolved, self.points
            )
        } else {
            String::new()
        };
        format!(
            "energy books: supplied {:.6e} J = lost {:.6e} J + lost at events {:.6e} J (at gear shifts and other engagements {:.6e} J, {:.6e} J of it in the couplings that passed the impulse on) + stored {:+.6e} J; \
             closure {:.1e} of the throughput {:.6e} J{unsolved}; integration drift {:.1e}{control}",
            self.supplied,
            self.lost,
            self.event_loss,
            self.impulse_loss,
            self.impulse_link_loss,
            self.stored_integral,
            self.relative_closure,
            self.throughput,
            self.relative_drift
        )
    }
}

/// The run loop's side of the books: stored energies at the start, the
/// jumps at events, and the series on the output grid.
pub(crate) struct Ledger<'m> {
    /// (for its tables)
    model: &'m dyn ModelFunctions,
    info: Arc<EnergyInfo>,
    slots: Vec<Slot>,
    stored0: Vec<f64>,
    jumps: Vec<f64>,
    scratch: Vec<f64>,
    pub q: Vec<f64>,
    books: Vec<PartBooks>,
    /// what impulses lost with no part to book it to
    impulse_unbooked: f64,
    /// what the couplings that passed impulses on took
    impulse_links: f64,
}

/// What the rigid engagements at an event lost, and where
/// ([`Ledger::after_event`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Engagement {
    /// (energy part, J lost there, whether it is a link that passed the
    /// impulse on): the engaging parts' stage, the links' relaxation; the
    /// coupled parts' stored energies before and after each, nothing else
    pub losses: Vec<(Option<usize>, f64, bool)>,
    /// how many projections moved states
    pub count: u64,
}

impl Engagement {
    /// Another projection at the same event.
    pub fn merge(&mut self, o: Engagement) {
        self.losses.extend(o.losses);
        self.count += o.count;
    }
}

impl<'m> Ledger<'m> {
    pub fn new(info: &Arc<EnergyInfo>, model: &'m dyn ModelFunctions) -> Self {
        let info = info.clone();
        let (slots, n_q) = slots(&info);
        let n = info.parts.len();
        Ledger {
            books: info
                .parts
                .iter()
                .map(|p| PartBooks {
                    path: p.path.clone(),
                    name: p.name.clone(),
                    declared: p.loss.is_some() || p.stored.is_some(),
                    ..Default::default()
                })
                .collect(),
            model,
            info,
            slots,
            stored0: vec![0.0; n],
            jumps: vec![0.0; n],
            scratch: vec![0.0; n],
            q: vec![0.0; n_q],
            impulse_unbooked: 0.0,
            impulse_links: 0.0,
        }
    }

    fn stored(&mut self, t: f64, vars: &[f64], params: &[f64]) {
        let env = ChannelEnv { t, vars, params, model: self.model };
        for (k, p) in self.info.parts.iter().enumerate() {
            self.scratch[k] = p.stored.as_ref().map(|e| eval(e, &env)).unwrap_or(0.0);
        }
    }

    /// Makes room for each part's series at `points` grid points: an
    /// error, not an abort, when they do not fit in memory.
    pub fn reserve(&mut self, points: usize) -> Result<(), crate::SolveError> {
        let parts = self.books.len();
        let what = || format!("the energy books of {parts} parts at {points} output times");
        for b in &mut self.books {
            crate::try_room(&mut b.energy_in_t, points, what)?;
            crate::try_room(&mut b.lost_t, points, what)?;
            crate::try_room(&mut b.stored_t, points, what)?;
        }
        Ok(())
    }

    /// The same books read on through another model (the run's states
    /// chosen again, [`crate::choice`]): `info` its parts, which must be
    /// these books' parts (the same names, each declaring the same); false
    /// (nothing changed) where they are not.
    pub fn rebind(&mut self, info: &Arc<EnergyInfo>, model: &'m dyn ModelFunctions) -> bool {
        let same = self.can_rebind(info);
        if same {
            self.info = info.clone();
            self.model = model;
        }
        same
    }

    /// Whether [`Ledger::rebind`] can read the books on through a model
    /// whose parts are `info`'s.
    pub fn can_rebind(&self, info: &EnergyInfo) -> bool {
        info.parts.len() == self.info.parts.len()
            && info.parts.iter().zip(&self.info.parts).all(|(a, b)| {
                a.name == b.name
                    && a.path == b.path
                    && a.loss.is_some() == b.loss.is_some()
                    && a.stored.is_some() == b.stored.is_some()
            })
    }

    /// At the start (the first grid point).
    pub fn start(&mut self, t: f64, vars: &[f64], params: &[f64]) {
        self.stored(t, vars, params);
        self.stored0.copy_from_slice(&self.scratch);
        self.q.iter_mut().for_each(|x| *x = 0.0);
        self.grid_point(t, vars, params);
    }

    /// Stored energy just before an event; [`Self::after_event`] takes the
    /// difference.
    pub fn before_event(&mut self, t: f64, vars: &[f64], params: &[f64]) -> Vec<f64> {
        self.stored(t, vars, params);
        self.scratch.clone()
    }

    /// Stored energy just after an event: the jump is booked. When rigid
    /// engagements moved the states (`impulse`), what they lost is booked
    /// to the engaging parts and the links, as the projection measured it
    /// on the coupled parts' stored energies (other jumps at the same
    /// instant are not theirs).
    pub fn after_event(
        &mut self,
        t: f64,
        vars: &[f64],
        params: &[f64],
        before: &[f64],
        impulse: Option<&Engagement>,
    ) {
        self.stored(t, vars, params);
        for ((j, now), was) in self.jumps.iter_mut().zip(&self.scratch).zip(before) {
            *j += now - was;
        }
        if let Some(e) = impulse {
            for &(part, lost, link) in &e.losses {
                match part {
                    Some(k) => self.books[k].impulse_lost += lost,
                    None => self.impulse_unbooked += lost,
                }
                if link {
                    self.impulse_links += lost;
                }
            }
        }
    }

    /// A grid point: `self.q` must hold the integrals at `t`.
    pub fn grid_point(&mut self, t: f64, vars: &[f64], params: &[f64]) {
        self.stored(t, vars, params);
        for (k, b) in self.books.iter_mut().enumerate() {
            let s = self.slots[k];
            b.energy_in_t.push(self.q[s.power]);
            b.lost_t.push(s.loss.map(|i| self.q[i]).unwrap_or(0.0));
            b.stored_t.push(self.scratch[k]);
        }
    }

    /// The books at the end: `self.q` must hold the integrals at `t`.
    pub fn finish(mut self, t: f64, vars: &[f64], params: &[f64]) -> EnergyBooks {
        self.stored(t, vars, params);
        let mut e = EnergyBooks {
            impulse_loss: self.impulse_unbooked,
            impulse_link_loss: self.impulse_links,
            ..Default::default()
        };
        let mut twice_throughput = 0.0;
        for (k, mut b) in self.books.into_iter().enumerate() {
            let s = self.slots[k];
            b.energy_in = self.q[s.power];
            b.throughput = self.q[s.abs];
            b.lost = s.loss.map(|i| self.q[i]).unwrap_or(0.0);
            b.stored_integral = s.stored.map(|i| self.q[i]).unwrap_or(0.0);
            b.stored_change = self.scratch[k] - self.stored0[k];
            b.event_change = self.jumps[k];
            b.drift = b.stored_change - b.event_change - b.stored_integral;
            twice_throughput += b.throughput;
            e.impulse_loss += b.impulse_lost;
            if b.declared {
                b.closure = b.energy_in - b.lost - b.stored_integral;
                e.lost += b.lost;
                e.stored_integral += b.stored_integral;
                e.stored_change += b.stored_change;
                e.event_loss -= b.event_change;
                e.drift += b.drift;
            } else {
                e.supplied -= b.energy_in;
            }
            e.parts.push(b);
        }
        e.throughput = 0.5 * twice_throughput;
        e.closure = e.supplied - e.lost - e.stored_integral;
        let scale = e.throughput.max(e.supplied.abs()).max(e.lost).max(e.stored_change.abs());
        e.relative_closure = if scale > 0.0 { e.closure.abs() / scale } else { 0.0 };
        e.relative_drift = if scale > 0.0 { e.drift.abs() / scale } else { 0.0 };
        e
    }
}
