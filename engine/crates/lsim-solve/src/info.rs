//! What the run loop needs to know about a model besides its compiled
//! functions: names, scales, events, modes, sampled blocks, the Jacobian's
//! structure and the energy books. [`RunInfo::from_prepared`] gathers it
//! from a prepared model; tests and other front ends may fill it by hand.

use lsim_ir::eval::Env;
use lsim_ir::prepared::{AliasTarget, Direction, PreparedModel};
use lsim_ir::runtime::{ModelFunctions, SparsityPattern};
use lsim_ir::{Expr, ParamId, Slot, VarId};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// A mode: a discrete Boolean held between events, set from the sign of
/// one zero-crossing function (`d[discrete] = 1` while `roots[crossing] >
/// 0`, else 0). The equations read the held value, so the integrator never
/// sees the discontinuity; at each crossing the run loop flips it and
/// re-evaluates every mode and `when` condition until nothing changes
/// (event iteration). The function may itself depend on the mode (a
/// stick/slip friction whose crossing is the speed while slipping and the
/// torque margin while stuck).
#[derive(Clone, Debug, PartialEq)]
pub struct ModeInfo {
    /// index into the zero-crossing functions
    pub crossing: usize,
    /// index into the discrete variables
    pub discrete: usize,
    /// what it is, naming the part (`'Clutch': locked`)
    pub label: String,
}

/// A zero-crossing function that depends on time only, between events:
/// `rate · (t − at)` with a constant rate and `at` an expression of
/// parameters and discrete variables (a `when time >= t_shift`, a mode of
/// `if time > t_on`). The run loop schedules it as a time event at `at`,
/// reached exactly as a stop time, instead of locating it by root finding
/// (which lands a few ulps after it, so an output at exactly `at` would
/// show the value before the event).
#[derive(Clone, Debug, PartialEq)]
pub struct TimeCrossing {
    /// when it crosses zero (flat scope: parameters, discrete variables)
    pub at: Expr,
    /// it rises through zero as time passes (its rate is positive)
    pub rising: bool,
}

/// A zero-crossing function that reads time beyond `c · time + b`
/// ([`RunInfo::time_functions`]): `sin(2π time / T) > 0.95`, a pulse
/// narrower than the steps the integrator takes while nothing it
/// integrates moves. Root finding sees a condition only by its sign at
/// step ends and would step over it.
#[derive(Clone, Debug, PartialEq)]
pub enum TimeFunction {
    /// It reads time, parameters and discrete values only (the computed
    /// variables that read time replaced by their definitions): the run
    /// loop finds its sign changes ahead without integrating and reaches
    /// each exactly, as a time crossing.
    Pure(Expr),
    /// It reads continuous variables too: the computed variables it reads
    /// (`chain`: each with its definition, in evaluation order, through
    /// the assignments and aliases) and the function `g` over them; what
    /// neither defines is a leaf: time, parameters, discrete values,
    /// states, iteration variables, inputs. Root finding watches it, and
    /// the run loop makes sure no step holds a sign change root finding
    /// cannot see (two inside one step): a cheap certificate that the
    /// function keeps its sign over a time window and a box of the states,
    /// or the step taken along the integrator's dense output; the step
    /// ends at the first such change. (One whose value moves only where a
    /// `noEvent` comparison flips is left to root finding.)
    Mixed {
        /// (computed variable, its definition), in evaluation order
        chain: Vec<(usize, Expr)>,
        /// the zero-crossing function
        g: Expr,
    },
    /// It reads time in a way the run loop cannot search ahead (the run
    /// warns, and leaves it to root finding).
    Unhandled,
}

/// What the impulse projection at a rigid engagement needs to know about a
/// model (DESIGN.md, *Events*): the rigid engagements, the couplings that
/// pass an impulse on, the parts' stored energies, how every variable they
/// read follows from the states (the model's assignments, which the
/// projection interprets with exact derivatives) and the states `reinit`
/// restarts.
///
/// When an engagement's `changes` takes a new value at an event (a
/// gearbox's selected ratio), the speeds its rigid coupling ties together
/// jump as an instantaneous, rigid engagement makes them, in two stages.
/// First the rigidly coupled inertias meet: their momentum is kept, and
/// the kinetic energy that loses is the engaging part's. Then each
/// coupling a model declares stiff and unbounded ([`ImpulseLink`]) whose
/// `active` holds at the state the first stage left relaxes to the
/// relative velocity it had before the event, passing momentum on: the
/// kinetic energy that loses is that coupling's (the event's, when several
/// share it). A coupling with bounded forces (a tyre, within or at its
/// grip; a slipping clutch) passes nothing in zero time: the integrator
/// follows it after the event. Nothing else starts a projection (a stored energy that
/// merely depends on a discrete value does not), and what a `reinit` set at
/// the event stays where it put it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImpulseInfo {
    /// per energy part with a stored energy: (its index in
    /// [`EnergyInfo::parts`], the flat variables its stored energy reads)
    pub parts: Vec<(usize, Vec<usize>)>,
    /// the rigid engagements
    pub engagements: Vec<EngagementInfo>,
    /// couplings that keep a relative velocity through an impulse
    pub links: Vec<ImpulseLink>,
    /// how each computed variable the stored energies, the links and the
    /// engagements read follows from y, d and u: (flat variable, whether it
    /// is the variable's derivative, its expression), in evaluation order
    pub chain: Vec<(usize, bool, Expr)>,
    /// per variable a `reinit` restarts: (its continuous part's entry of y,
    /// its jump's entry of d)
    pub restarts: Vec<(usize, usize)>,
    /// what each flat variable depends on (derived)
    deps: HashMap<usize, Deps>,
    /// per link: the flat variables `keep` reads (derived)
    link_vars: Vec<Vec<usize>>,
    /// every flat variable the stored energies and links read (derived)
    vars: Vec<usize>,
    /// per state: the variables of `vars` that depend on it (derived)
    by_state: HashMap<usize, Vec<usize>>,
    /// the chain step that computes each variable, and what each step
    /// reads (derived)
    step_of: HashMap<(usize, bool), usize>,
    step_reads: Vec<Vec<(usize, bool)>>,
    /// the discrete values the engagements depend on, and whether one
    /// depends on an iteration variable (derived)
    eng_discretes: BTreeSet<usize>,
    eng_reads_z: bool,
}

/// What a flat variable depends on, through the assignments.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Deps {
    /// states (entries of y)
    pub states: BTreeSet<usize>,
    /// discrete values (entries of d)
    pub discretes: BTreeSet<usize>,
    /// an iteration variable
    pub z: bool,
}

/// A rigid engagement a part makes ([`lsim_ir::EngagementDecl`], in flat
/// scope).
#[derive(Clone, Debug, PartialEq)]
pub struct EngagementInfo {
    /// what takes a new value at an engagement (a gear's selected ratio)
    pub changes: Expr,
    /// the energy part (index in [`EnergyInfo::parts`]) of the instance
    /// that declares it: the kinetic energy its engagement loses is booked
    /// to it
    pub part: Option<usize>,
}

/// A coupling a model declares stiff and unbounded (in the rigid limit):
/// at an engagement it passes the impulse on, its relative velocity `keep`
/// relaxing back to its value before the event, while `active` holds at
/// the state the rigid engagement leaves (or comes to hold as the other
/// links relax). A coupling with bounded forces (a tyre, a slipping
/// clutch) declares none. In flat scope.
#[derive(Clone, Debug, PartialEq)]
pub struct ImpulseLink {
    /// the relative velocity kept
    pub keep: Expr,
    /// while this holds (a truth value)
    pub active: Expr,
    /// the energy part (index in [`EnergyInfo::parts`]) of the instance
    /// that declares it: the kinetic energy its relaxation loses is booked
    /// to it
    pub part: Option<usize>,
}

impl ImpulseInfo {
    /// The projection's structure from its parts: the stored energies (and
    /// the variables they read), the engagements, the links, how the
    /// computed variables follow from y, d and u (`chain`, in evaluation
    /// order), the restarted states, where each variable comes from
    /// (`sources`) and the number of states.
    pub fn new(
        parts: Vec<(usize, Vec<usize>)>,
        engagements: Vec<EngagementInfo>,
        links: Vec<ImpulseLink>,
        chain: Vec<(usize, bool, Expr)>,
        restarts: Vec<(usize, usize)>,
        sources: &[VarSource],
        n_x: usize,
    ) -> ImpulseInfo {
        let leaf = |v: usize| -> Option<Deps> {
            let mut d = Deps::default();
            match sources.get(v).copied()? {
                VarSource::Y(i) | VarSource::NegY(i) => {
                    if i < n_x {
                        d.states.insert(i);
                    } else {
                        d.z = true;
                    }
                }
                VarSource::D(i) | VarSource::NegD(i) => {
                    d.discretes.insert(i);
                }
                VarSource::U(_) | VarSource::Const(_) => {}
                VarSource::Computed => return None,
            }
            Some(d)
        };
        let mut deps: HashMap<(usize, bool), Deps> = HashMap::new();
        let mut step_of = HashMap::new();
        let mut step_reads = vec![];
        for (k, (v, der, e)) in chain.iter().enumerate() {
            let mut d = Deps::default();
            let mut reads = vec![];
            e.walk(&mut |x| {
                let key = match x {
                    Expr::Var(w) => (w.0 as usize, false),
                    Expr::Der(w) => (w.0 as usize, true),
                    _ => return,
                };
                reads.push(key);
                let from = deps.get(&key).cloned().or_else(|| {
                    if key.1 {
                        // a derivative the chain does not compute: an
                        // iteration variable
                        Some(Deps { z: true, ..Default::default() })
                    } else {
                        leaf(key.0)
                    }
                });
                if let Some(f) = from {
                    d.states.extend(f.states);
                    d.discretes.extend(f.discretes);
                    d.z |= f.z;
                }
            });
            deps.insert((*v, *der), d);
            step_of.insert((*v, *der), k);
            step_reads.push(reads);
        }
        let read = |e: &Expr| {
            let mut out = BTreeSet::new();
            e.walk(&mut |x| {
                if let Expr::Var(v) = x {
                    out.insert(v.0 as usize);
                }
            });
            out
        };
        let link_vars: Vec<Vec<usize>> =
            links.iter().map(|l| read(&l.keep).into_iter().collect()).collect();
        let mut all: BTreeSet<usize> = BTreeSet::new();
        for (_, at) in &parts {
            all.extend(at.iter().copied());
        }
        for lv in &link_vars {
            all.extend(lv.iter().copied());
        }
        for en in &engagements {
            all.extend(read(&en.changes));
        }
        let mut var_deps: HashMap<usize, Deps> = HashMap::new();
        for &v in &all {
            let d = deps.get(&(v, false)).cloned().or_else(|| leaf(v)).unwrap_or_default();
            var_deps.insert(v, d);
        }
        for ((v, der), d) in &deps {
            if !der {
                var_deps.entry(*v).or_insert_with(|| d.clone());
            }
        }
        let vars: Vec<usize> = {
            let mut s: BTreeSet<usize> = BTreeSet::new();
            for (_, at) in &parts {
                s.extend(at.iter().copied());
            }
            for lv in &link_vars {
                s.extend(lv.iter().copied());
            }
            s.into_iter().collect()
        };
        let mut by_state: HashMap<usize, Vec<usize>> = HashMap::new();
        for &u in &vars {
            for &s in &var_deps[&u].states {
                by_state.entry(s).or_default().push(u);
            }
        }
        let (mut eng_discretes, mut eng_reads_z) = (BTreeSet::new(), false);
        for en in &engagements {
            for v in read(&en.changes) {
                if let Some(d) = var_deps.get(&v) {
                    eng_discretes.extend(d.discretes.iter().copied());
                    eng_reads_z |= d.z;
                }
            }
        }
        ImpulseInfo {
            parts,
            engagements,
            links,
            chain,
            restarts,
            deps: var_deps,
            link_vars,
            vars,
            by_state,
            step_of,
            step_reads,
            eng_discretes,
            eng_reads_z,
        }
    }

    /// Whether an engagement can have changed between the discrete values
    /// `before` and `d` (one it depends on changed).
    pub(crate) fn may_engage(&self, d: &[f64], before: &[f64]) -> bool {
        !self.engagements.is_empty()
            && (self.eng_reads_z || self.eng_discretes.iter().any(|&k| d[k] != before[k]))
    }

    /// What flat variable `v` depends on.
    pub(crate) fn deps(&self, v: usize) -> Deps {
        self.deps.get(&v).cloned().unwrap_or_default()
    }

    /// The discrete values an expression depends on.
    pub(crate) fn expr_discretes(&self, e: &Expr) -> BTreeSet<usize> {
        let mut out = BTreeSet::new();
        e.walk(&mut |x| {
            if let Expr::Var(v) = x
                && let Some(d) = self.deps.get(&(v.0 as usize))
            {
                out.extend(d.discretes.iter().copied());
            }
        });
        out
    }

    /// Every flat variable the stored energies and the links read.
    pub(crate) fn vars(&self) -> &[usize] {
        &self.vars
    }

    /// The flat variables link `l`'s `keep` reads.
    pub(crate) fn link_vars(&self, l: usize) -> &[usize] {
        &self.link_vars[l]
    }

    /// Whether a variable of the energies or links depends on an
    /// iteration variable.
    pub(crate) fn reads_z(&self) -> bool {
        self.vars.iter().any(|v| self.deps.get(v).is_some_and(|d| d.z))
    }

    /// What `start` is rigidly coupled to: through the states the
    /// variables depend on (and every variable that depends on those
    /// states), and through the links in `links` (all their variables
    /// move together). The variables and the states.
    pub(crate) fn coupled(
        &self,
        start: &[usize],
        links: &[usize],
    ) -> (BTreeSet<usize>, BTreeSet<usize>) {
        let mut vars: BTreeSet<usize> = BTreeSet::new();
        let mut states: BTreeSet<usize> = BTreeSet::new();
        let mut todo: Vec<usize> = start.to_vec();
        while let Some(u) = todo.pop() {
            if !vars.insert(u) {
                continue;
            }
            if let Some(d) = self.deps.get(&u) {
                for &s in &d.states {
                    if states.insert(s) {
                        todo.extend(self.by_state.get(&s).into_iter().flatten().copied());
                    }
                }
            }
            for &lk in links {
                if self.link_vars[lk].contains(&u) {
                    todo.extend(self.link_vars[lk].iter().copied());
                }
            }
        }
        (vars, states)
    }

    /// The energy parts whose stored energy reads one of `vars`.
    pub(crate) fn parts_touching(&self, vars: &BTreeSet<usize>) -> Vec<usize> {
        (0..self.parts.len())
            .filter(|&k| self.parts[k].1.iter().any(|v| vars.contains(v)))
            .collect()
    }

    /// The chain's steps that compute `vars` (with what they read), in
    /// evaluation order.
    pub(crate) fn steps_for(&self, vars: &BTreeSet<usize>) -> Vec<usize> {
        let mut need: BTreeSet<usize> = BTreeSet::new();
        let mut todo: Vec<(usize, bool)> = vars.iter().map(|v| (*v, false)).collect();
        while let Some(key) = todo.pop() {
            if let Some(&k) = self.step_of.get(&key)
                && need.insert(k)
            {
                todo.extend(self.step_reads[k].iter().copied());
            }
        }
        need.into_iter().collect()
    }
}

/// Where a sampled block (a [`lsim_ir::DiscreteBlock`]) reads and writes.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockInfo {
    /// the block's name in messages
    pub name: String,
    /// the flat variables it reads at each tick (indices into the channels)
    pub inputs: Vec<usize>,
    /// the discrete variables it sets (indices into `d`)
    pub outputs: Vec<usize>,
    /// its period, s, as prepared (the host's [`lsim_ir::DiscreteBlock::period`]
    /// is the one used)
    pub period: f64,
    /// for each input the model computes: the assignments it depends on,
    /// so a tick evaluates that input alone instead of every channel
    /// (`None`: read it from the channels)
    pub chains: Vec<Option<InputChain>>,
}

/// A computed channel evaluated on its own: the assignments it depends on,
/// in evaluation order, interpreted.
#[derive(Clone, Debug, PartialEq)]
pub struct InputChain {
    /// the flat variable that is the input (an alias resolved) and its sign
    pub result: (usize, f64),
    /// (target flat variable, whether it is the variable's derivative, its
    /// expression) in evaluation order
    pub steps: Vec<(usize, bool, Expr)>,
    /// flat variables read from y: (variable, derivative?, entry of y)
    pub from_y: Vec<(usize, bool, usize)>,
    /// flat variables read from the discrete values: (variable, entry of d)
    pub from_d: Vec<(usize, usize)>,
    /// flat variables read from the inputs: (variable, entry of u)
    pub from_u: Vec<(usize, usize)>,
}

/// How a channel's value can be had without evaluating the whole model:
/// what a sampled block's tick reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VarSource {
    /// `y[i]` (a state or an iteration variable)
    Y(usize),
    /// `-y[i]`
    NegY(usize),
    /// `d[i]`
    D(usize),
    /// `-d[i]`
    NegD(usize),
    /// `u[i]`
    U(usize),
    /// a constant
    Const(f64),
    /// computed by the model's assignments (needs [`lsim_ir::ModelFunctions::vars`])
    Computed,
}

/// One part's energy books, in flat scope (every reference is a flat
/// variable, a parameter or time).
#[derive(Clone, Debug, PartialEq)]
pub struct EnergyPart {
    /// the instance's path (`battery.r0`)
    pub path: String,
    /// how a person names it (`'HV Battery'.r0`, or its label)
    pub name: String,
    /// the power into it through all its ports, W
    pub power: Expr,
    /// the power it turns into heat, W
    pub loss: Option<Expr>,
    /// the energy it stores, J
    pub stored: Option<Expr>,
}

/// A condition that must hold while the model runs (a component's
/// `assert`), in flat scope.
#[derive(Clone, Debug, PartialEq)]
pub struct AssertInfo {
    /// what must hold (a truth value: non-zero is true)
    pub condition: Expr,
    /// what to tell the user, naming the part
    pub message: String,
    /// true: stop the run; false: warn once and go on
    pub error: bool,
}

/// The energy books of every primitive part with physical ports.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnergyInfo {
    /// one entry per primitive part
    pub parts: Vec<EnergyPart>,
}

/// Each table guard's table and argument, in code generation's order
/// (lsim-codegen's `table_sites`): the table reads (of their values, not
/// their derivatives) of the assignments, then of the residuals, each read
/// before the reads inside its arguments, an entry per axis.
/// For each table guard (in [`table_args`]' order), the branches its
/// read sits in: each enclosing `if`'s condition and the side it is on
/// (true: the `then` branch). Empty: read wherever its expression is.
fn table_when(m: &PreparedModel) -> Vec<Vec<(Expr, bool)>> {
    fn walk(e: &Expr, path: &mut Vec<(Expr, bool)>, out: &mut Vec<Vec<(Expr, bool)>>) {
        if let Expr::Table { args, order, .. } = e
            && lsim_ir::expr::is_value(order)
        {
            out.extend(args.iter().map(|_| path.clone()));
        }
        if let Expr::If(c, a, b) = e {
            walk(c, path, out);
            for (side, branch) in [(true, a), (false, b)] {
                path.push(((**c).clone(), side));
                walk(branch, path, out);
                path.pop();
            }
            return;
        }
        for c in e.children() {
            walk(c, path, out);
        }
    }
    let mut out = vec![];
    for e in m.assignments.iter().map(|a| &a.expr).chain(m.residuals.iter().map(|r| &r.expr)) {
        walk(e, &mut vec![], &mut out);
    }
    out
}

fn table_args(m: &PreparedModel) -> Vec<(u32, Expr)> {
    fn walk(e: &Expr, out: &mut Vec<(u32, Expr)>) {
        if let Expr::Table { table, args, order } = e
            && lsim_ir::expr::is_value(order)
        {
            out.extend(args.iter().map(|a| (*table, a.clone())));
        }
        for c in e.children() {
            walk(c, out);
        }
    }
    let mut out = vec![];
    for e in m.assignments.iter().map(|a| &a.expr).chain(m.residuals.iter().map(|r| &r.expr)) {
        walk(e, &mut out);
    }
    out
}

/// What the run loop needs to know about a model besides its functions.
#[derive(Clone, Debug)]
pub struct RunInfo {
    /// each flat variable's name (the channel names)
    pub var_names: Vec<String>,
    /// nominal magnitude of each entry of y (absolute tolerance scale)
    pub y_nominal: Vec<f64>,
    /// for each `when` clause: its zero crossing and direction
    pub whens: Vec<(usize, Direction)>,
    /// the direction each zero crossing is watched in: +1, -1 or 0 (both)
    pub root_dirs: Vec<i32>,
    /// for each `when` clause: what it is, in words
    pub when_labels: Vec<String>,
    /// for each `when` clause: its condition is strict (`x > 0`: an exact
    /// zero does not hold; empty: none is)
    pub when_strict: Vec<bool>,
    /// parameter values, SI
    pub params: Vec<f64>,
    /// each entry of y by name (states, then iteration variables)
    pub y_names: Vec<String>,
    /// each entry of y: whether it is a dummy derivative (an iteration
    /// variable index reduction made, [`lsim_ir::PreparedModel::
    /// dummy_derivatives`]) or an iteration variable that is a state's
    /// derivative itself (the state's rate assigned from it alone, `der(x)
    /// := z`: a declared acceleration `a = der(v)`), which the error test
    /// leaves out by default
    /// ([`crate::SolverOptions::suppress_dummy_derivative_error`])
    pub y_dummy: Vec<bool>,
    /// for each residual g: the equation it is, naming the part
    pub residual_labels: Vec<String>,
    /// the modes
    pub modes: Vec<ModeInfo>,
    /// times at which the integrator must stop and restart exactly
    /// (breakpoints of prescribed inputs), increasing
    pub time_events: Vec<f64>,
    /// the sampled blocks, in the order the host passes them to `simulate`
    pub blocks: Vec<BlockInfo>,
    /// the structure of `∂[x'; g]/∂y`; `None`: treat it as dense
    pub pattern: Option<SparsityPattern>,
    /// how each channel can be had cheaply (for sampled blocks' inputs)
    pub var_sources: Vec<VarSource>,
    /// the energy books; `None`: no books are kept
    pub energy: Option<Arc<EnergyInfo>>,
    /// the conditions checked at every accepted step
    pub asserts: Vec<AssertInfo>,
    /// each table's name (index: the table's number in the flat system),
    /// for the table guards' messages
    pub table_names: Vec<String>,
    /// per table guard, in the order code generation lists them
    /// ([`lsim_ir::runtime::ModelFunctions::table_guard_list`]: each table
    /// read of the assignments, then of the residuals, depth first, one
    /// guard per axis): the table and that axis's argument, so the run can
    /// tell how far past its data a table was read; empty: not known
    pub table_args: Vec<(u32, Expr)>,
    /// per table guard, as `table_args`: the branches of `if`s its read
    /// sits in (each condition and its side), so a read whose value its
    /// expression does not use at a point does not stop the run on an
    /// Error axis there (today's engine reads a table only where it uses
    /// it); empty: not known
    pub table_when: Vec<Vec<(Expr, bool)>>,
    /// for each residual of the initialisation system: the equation it is
    pub init_labels: Vec<String>,
    /// for each unknown of the initialisation system: the variable it is
    pub init_unknowns: Vec<String>,
    /// what the impulse projection at a rigid engagement needs; `None`: no
    /// projection (a model that declares no rigid engagement)
    pub impulse: Option<Arc<ImpulseInfo>>,
    /// for each zero-crossing function that depends on time only between
    /// events: when it crosses (empty, or `None` for the others: located
    /// by root finding)
    pub time_crossings: Vec<Option<TimeCrossing>>,
    /// whether a zero-crossing function, a mode's relation or a `when`'s
    /// assigned value reads an iteration variable (through the
    /// assignments): event iteration then solves the iteration variables
    /// again whenever a discrete value changes, before it re-checks the
    /// conditions
    pub events_read_z: bool,
    /// per discrete value: whether it reaches what the integrator
    /// integrates or watches (a state's derivative, a residual of the
    /// iteration variables, an energy integrand, a zero-crossing function,
    /// a table's argument) through the assignments. A sample tick that
    /// changes only values that do not leaves the solution exactly as it
    /// is: the step stands, no restart. Empty: every discrete value counts
    /// as reaching them
    pub dynamic_discretes: Vec<bool>,
    /// per discrete value: whether it reaches the residuals that determine
    /// the iteration variables (through the assignments): a sampled block
    /// that reads an iteration variable at an instant where another block
    /// changed one of these reads it solved again. Empty: every discrete
    /// value counts as reaching them
    pub z_discretes: Vec<bool>,
    /// how the energy books take each stored energy's rate exactly (the
    /// assignments to differentiate along the solution); `None`: from the
    /// variables' sources alone ([`StoredRates::from_sources`])
    pub stored_rates: Option<Arc<StoredRates>>,
    /// the tables read along time (a driving cycle's speed by time): the
    /// integrator stops at each of their breakpoints
    pub time_tables: Vec<TimeTable>,
    /// for each zero-crossing function that reads time and is not a time
    /// crossing: how the run loop keeps a pulse in time from being stepped
    /// over (empty, or `None` for the others)
    pub time_functions: Vec<Option<TimeFunction>>,
    /// per table: the breakpoints of a 1-D table (empty: more axes, or
    /// not known), for the enclosures of the time functions that read it
    pub table_breaks: Vec<Vec<f64>>,
    /// per table of two axes or more: its axes' breakpoints, one list per
    /// axis (empty: 1-D, or not known), for the same (a 2-D table's grid)
    /// and the held reads' cells
    pub table_axes: Vec<Vec<Vec<f64>>>,
    /// per table: its axes' names (empty: unnamed), for messages
    pub table_axis_names: Vec<Vec<String>>,
    /// the choices index reduction made among states, which the run
    /// watches ([`crate::states`])
    pub state_sets: Vec<StateSetInfo>,
    /// where the run gets the model with the states chosen again where
    /// those it has degrade (dynamic state selection, [`crate::choice`]);
    /// `None`: the run stops there instead, naming the constraint
    pub choices: Option<crate::choice::Choices>,
    /// the table reads held in their cells during every step
    pub held: Vec<HeldInfo>,
    /// every table read at an argument that moves with the states, held or
    /// stepped over: a run that stops at one of their breakpoints names the
    /// read and the option that holds it ([`crate::held::at_breakpoint`])
    pub state_reads: Vec<StateRead>,
    /// the expressions the hold rule reads (its rounding bound's running-
    /// error magnitudes); `None` in [`RunInfo::bare`], where the rounding
    /// bound keeps its terms in the iteration variables only
    pub mag: Option<Arc<MagInfo>>,
}

/// What [`RunInfo::mag`] holds: the prepared model's expressions.
#[derive(Clone, Debug, Default)]
pub struct MagInfo {
    /// the assignments, in order
    pub assign: Vec<(Slot, Expr)>,
    /// the residuals of the iteration variables, in order
    pub resid: Vec<Expr>,
    /// the root functions (the model's zero crossings)
    pub roots: Vec<Expr>,
    /// y's slots: the states, then the iteration variables
    pub y_slots: Vec<Slot>,
    /// the discrete variables, in order
    pub d_vars: Vec<VarId>,
    /// the inputs, in order
    pub u_vars: Vec<VarId>,
}

impl MagInfo {
    /// Per state (the first `n_x` of y): whether its equations keep it at or
    /// above zero once it starts there. That holds for the states of a set
    /// whose rate is never negative where the state is zero and the set's
    /// other states are not negative, whatever the rest (iteration
    /// variables, discrete values, inputs, time) is: the region where the
    /// set is not negative is then one the solution cannot leave (a
    /// quasi-positive system, as chemical kinetics is). Each rate is
    /// bounded by interval arithmetic rounded outwards over the
    /// assignments, with the parameters `p` as they are: a proof, not a
    /// sample. The set starts from the states that start at or above zero
    /// (`start`): a state that starts below may take the others with it. A
    /// state whose rate comes from the residuals, or whose bound reaches
    /// below zero, is not kept; the set shrinks until the rest hold.
    ///
    /// `members`: assigned variables taken as not negative too (each bound
    /// cut at zero), such as Robertson's third species written as
    /// `1 - y1 - y2`, which no interval over the states keeps at or above
    /// zero. The states kept are then kept only while those stay at or
    /// above zero: the run watches them ([`MagInfo::affine_members`]).
    pub fn kept_nonnegative(
        &self,
        n_x: usize,
        p: &[f64],
        start: &[bool],
        members: &[VarId],
    ) -> Vec<bool> {
        use lsim_ir::interval::{ALL, Iv, J2, ZERO, binary_j2, call_j2};
        fn bound(e: &Expr, env: &HashMap<VarId, Iv>, p: &[f64]) -> Iv {
            let k = |e: &Expr| J2::konst(bound(e, env, p));
            match e {
                Expr::Const(v) => Iv::point(*v),
                Expr::Param(q) => p.get(q.0 as usize).map_or(ALL, |v| Iv::point(*v)),
                Expr::Var(v) => env.get(v).copied().unwrap_or(ALL),
                Expr::Neg(a) => bound(a, env, p).neg(),
                Expr::NoEvent(a) => bound(a, env, p),
                Expr::Binary(op, a, b) => binary_j2(*op, k(a), k(b)).v,
                Expr::If(_, a, b) => bound(a, env, p).hull(bound(b, env, p)),
                Expr::Call(f, args) => call_j2(*f, &args.iter().map(k).collect::<Vec<_>>()).v,
                // (time, derivatives, discrete values before an event,
                // tables, truth values: anything)
                _ => ALL,
            }
        }
        let states: Vec<VarId> = self.y_slots[..n_x.min(self.y_slots.len())]
            .iter()
            .map(|s| match *s {
                Slot::Var(v) | Slot::Der(v) => v,
            })
            .collect();
        let members: std::collections::HashSet<VarId> = members.iter().copied().collect();
        let mut kept: Vec<bool> =
            (0..states.len()).map(|i| start.get(i).copied().unwrap_or(false)).collect();
        loop {
            let mut dropped = false;
            for i in 0..states.len() {
                if !kept[i] {
                    continue;
                }
                let mut env: HashMap<VarId, Iv> = HashMap::new();
                for (j, v) in states.iter().enumerate() {
                    let b = if j == i {
                        ZERO
                    } else if kept[j] {
                        Iv::new(0.0, f64::INFINITY)
                    } else {
                        ALL
                    };
                    env.insert(*v, b);
                }
                let mut rate = None;
                for (target, e) in &self.assign {
                    match *target {
                        Slot::Der(v) if v == states[i] => {
                            rate = Some(bound(e, &env, p));
                            break;
                        }
                        Slot::Var(v) => {
                            let mut b = bound(e, &env, p);
                            if b.hi >= 0.0 && members.contains(&v) {
                                // (the region assumed: the member is not
                                // negative there)
                                b = Iv::new(b.lo.max(0.0), b.hi);
                            }
                            env.insert(v, b);
                        }
                        Slot::Der(_) => {}
                    }
                }
                if !rate.is_some_and(|r| r.lo >= 0.0) {
                    kept[i] = false;
                    dropped = true;
                }
            }
            if !dropped {
                return kept;
            }
        }
    }

    /// The assigned variables that are a constant plus a weighted sum of
    /// the states (the first `n_x` of y), with the parameters `p` as they
    /// are: a balance such as `y3 = 1 - y1 - y2`. The run reads them from
    /// the states at each step's end.
    pub fn affine_members(&self, n_x: usize, p: &[f64]) -> Vec<Affine> {
        use lsim_ir::expr::BinaryOp;
        type Form = (f64, Vec<(usize, f64)>);
        // ponytail: forms of more terms are dropped (a long chain of sums
        // would cost quadratic time); raise it if a balance needs more
        const MAX_TERMS: usize = 64;
        fn add(mut a: Form, b: Form, s: f64) -> Option<Form> {
            a.0 += s * b.0;
            for (j, w) in b.1 {
                match a.1.iter_mut().find(|t| t.0 == j) {
                    Some(t) => t.1 += s * w,
                    None => a.1.push((j, s * w)),
                }
            }
            (a.1.len() <= MAX_TERMS).then_some(a)
        }
        fn scale(a: Form, s: f64) -> Form {
            (a.0 * s, a.1.into_iter().map(|(j, w)| (j, w * s)).collect())
        }
        fn form(e: &Expr, known: &HashMap<VarId, Form>, p: &[f64]) -> Option<Form> {
            match e {
                Expr::Const(v) => Some((*v, vec![])),
                Expr::Param(q) => p.get(q.0 as usize).map(|v| (*v, vec![])),
                Expr::Var(v) => known.get(v).cloned(),
                Expr::Neg(a) => form(a, known, p).map(|f| scale(f, -1.0)),
                Expr::NoEvent(a) => form(a, known, p),
                Expr::Binary(op, a, b) => {
                    let (fa, fb) = (form(a, known, p)?, form(b, known, p)?);
                    match op {
                        BinaryOp::Add => add(fa, fb, 1.0),
                        BinaryOp::Sub => add(fa, fb, -1.0),
                        BinaryOp::Mul if fa.1.is_empty() => Some(scale(fb, fa.0)),
                        BinaryOp::Mul if fb.1.is_empty() => Some(scale(fa, fb.0)),
                        BinaryOp::Div if fb.1.is_empty() => Some(scale(fa, 1.0 / fb.0)),
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        let mut known: HashMap<VarId, Form> = HashMap::new();
        for (i, s) in self.y_slots.iter().take(n_x).enumerate() {
            if let Slot::Var(v) = *s {
                known.insert(v, (0.0, vec![(i, 1.0)]));
            }
        }
        let mut out = vec![];
        for (target, e) in &self.assign {
            if let Slot::Var(v) = *target
                && let Some(f) = form(e, &known, p)
            {
                if f.0.is_finite() && f.1.iter().all(|t| t.1.is_finite()) && !f.1.is_empty() {
                    out.push(Affine { var: v, c: f.0, terms: f.1.clone() });
                }
                known.insert(v, f);
            }
        }
        out
    }
}

/// An assigned variable that is a constant plus a weighted sum of the
/// states ([`MagInfo::affine_members`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Affine {
    /// the variable
    pub var: VarId,
    /// the constant
    pub c: f64,
    /// (state index, weight)
    pub terms: Vec<(usize, f64)>,
}

impl Affine {
    /// Its value from the states `y`.
    pub fn value(&self, y: &[f64]) -> f64 {
        self.c + self.terms.iter().map(|&(j, w)| w * y[j]).sum::<f64>()
    }
}

/// A table read at an argument that moves with the states (DESIGN.md
/// §8.2), held in its cells or stepped over.
#[derive(Clone, Debug, PartialEq)]
pub struct StateRead {
    /// the table
    pub table: u32,
    /// the derivative of it the model reads, one order per argument (all
    /// 0: its value)
    pub order: Vec<u8>,
    /// its arguments, of the model's variables (as its channels) and
    /// parameters
    pub args: Vec<Expr>,
    /// the table's name
    pub label: String,
    /// per argument: the table's smoothness inside its data and at its
    /// data's edges (`C^c`; `u32::MAX`: no breakpoint there,
    /// [`lsim_ir::interp::AxisSmoothness`])
    pub smooth: Vec<(u32, u32)>,
    /// the held read it is ([`RunInfo::held`]), if it is held
    pub held: Option<usize>,
}

/// A choice index reduction made among states ([`lsim_ir::StateSet`]), as
/// the run watches it ([`crate::states`]).
#[derive(Clone, Debug, PartialEq)]
pub struct StateSetInfo {
    /// rows × columns: each constraint's derivative by each candidate
    /// (flat scope, read from the channels)
    pub entries: Vec<Vec<Expr>>,
    /// per row, the column chosen for it
    pub pivots: Vec<usize>,
    /// the columns left out of the choice
    pub masked: Vec<bool>,
    /// what the entries read
    pub reads: SetReads,
    /// each row's equation, in words (`'pendulum' (the rod keeps its
    /// length)`)
    pub rows: Vec<String>,
    /// the diagram parts they belong to
    pub parts: Vec<String>,
    /// the candidates: the variable whose derivative each column is
    pub candidates: Vec<String>,
    /// per column: the model marks it to be kept as a state (`prefer`,
    /// `always`, a restarted state)
    pub kept: Vec<bool>,
    /// which set it is ([`lsim_ir::StateSet::eqs`],
    /// [`lsim_ir::StateSet::nodes`]): the same in every preparation of the
    /// model, whatever states it chose (empty: not known)
    pub eqs: Vec<usize>,
    /// (its candidates: with `eqs`, which set it is)
    pub nodes: Vec<usize>,
    /// the equations its rows were differentiated from
    /// ([`lsim_ir::StateSet::roots`]): the sets that share one are chosen
    /// again together
    pub roots: Vec<usize>,
}

/// What a state set's entries read, and so when its pivots can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SetReads {
    /// constants only: the pivots never change
    Constants,
    /// parameters and tables: checked at the start of each run
    Parameters,
    /// variables or time: checked at every step
    Variables,
    /// a derivative the channels do not hold: not watched
    Unreadable,
}

impl StateSetInfo {
    /// From a prepared model's state set.
    pub fn new(s: &lsim_ir::StateSet) -> StateSetInfo {
        let mut reads = SetReads::Constants;
        for row in &s.entries {
            for e in row {
                e.walk(&mut |x| {
                    let r = match x {
                        Expr::Der(_) | Expr::Pre(_) | Expr::Name(_) => SetReads::Unreadable,
                        Expr::Var(_) | Expr::Time => SetReads::Variables,
                        Expr::Param(_) | Expr::Table { .. } => SetReads::Parameters,
                        _ => SetReads::Constants,
                    };
                    reads = reads.max(r);
                });
            }
        }
        StateSetInfo {
            entries: s.entries.clone(),
            pivots: s.pivots.clone(),
            masked: s.masked.clone(),
            reads,
            rows: s.words.clone(),
            parts: s.parts.clone(),
            candidates: s.candidates.clone(),
            kept: s.kept.clone(),
            eqs: s.eqs.clone(),
            nodes: s.nodes.clone(),
            roots: s.roots.clone(),
        }
    }

    /// Whether `other` is this set at another of index reduction's levels,
    /// or this one: they share an equation they were differentiated from.
    pub fn same_chain(&self, other: &StateSetInfo) -> bool {
        self.roots.iter().any(|r| other.roots.contains(r))
    }

    /// Whether `other` is the same set (of another preparation of the
    /// model), whatever its choice.
    pub fn same_set(&self, other: &StateSetInfo) -> bool {
        !self.eqs.is_empty() && self.eqs == other.eqs && self.nodes == other.nodes
    }

    /// Whether `other` is the same set with the same choice: the same
    /// columns decided (in any order of its rows) and left out.
    pub fn same_choice(&self, other: &StateSetInfo) -> bool {
        let sorted = |p: &[usize]| {
            let mut v = p.to_vec();
            v.sort_unstable();
            v
        };
        self.same_set(other)
            && sorted(&self.pivots) == sorted(&other.pivots)
            && self.masked == other.masked
    }

    /// This set's choice, to keep where a run chooses its states again
    /// ([`lsim_ir::choice::KeepSet`]); `None` where the set is not known.
    pub fn keep(&self) -> Option<lsim_ir::choice::KeepSet> {
        (!self.eqs.is_empty()).then(|| lsim_ir::choice::KeepSet {
            eqs: self.eqs.clone(),
            nodes: self.nodes.clone(),
            pivots: self.pivots.clone(),
            masked: self.masked.clone(),
        })
    }
}

/// A table read held in its cell during every step ([`lsim_ir::HeldRead`],
/// DESIGN.md §8.2, *Tables read at a state*), as the run sets it
/// ([`crate::held`]): at the start, and at every event where its argument
/// left the cell (its zero crossing `a − lo` or `hi − a` fell below zero),
/// the cell its argument lies in, the point of it the polynomial is written
/// at, the cell's edges and the polynomials' coefficients, from the table
/// the model interpolates.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldInfo {
    /// the table
    pub table: u32,
    /// the derivative of it the model reads, one order per argument (all
    /// 0: its value)
    pub order: Vec<u8>,
    /// the polynomials' degree along each argument
    pub degree: Vec<u8>,
    /// per argument: where its cell is held
    pub axes: Vec<HeldAxisInfo>,
    /// the coefficients (indices into the discrete variables), as
    /// [`lsim_ir::HeldRead::coef`]
    pub coef: Vec<usize>,
    /// where the cells' edges are: `None` at every breakpoint
    /// ([`lsim_ir::HeldCells::Points`]), else at the data's edges only
    pub edges: Option<HeldEdgesInfo>,
    /// the table's name
    pub label: String,
    /// 1 once released, 0 while held (index into the discrete variables,
    /// [`lsim_ir::HeldRead::released`])
    pub released: usize,
    /// its group: the reads of one table at the same arguments, held and
    /// released together ([`lsim_ir::HeldRead::group`])
    pub group: usize,
    /// whether it jumps itself where it is held ([`lsim_ir::HeldRead::jumps`])
    pub jumps: bool,
}

/// The discrete variables of a read held between its data's edges
/// ([`lsim_ir::HeldEdges`]), as indices into the discrete variables.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldEdgesInfo {
    /// where the table is read: from
    pub from: usize,
    /// to
    pub to: usize,
    /// what is added to it
    pub offset: usize,
    /// the point of the last data cell's polynomial
    pub anchor_end: usize,
}

/// An argument of a [`HeldInfo`]: indices into the discrete variables and
/// the zero crossings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldAxisInfo {
    /// the cell's number ([`lsim_ir::HeldAxis::cell`])
    pub cell: usize,
    /// the point of the cell the polynomial is written at
    pub anchor: usize,
    /// the cell's lower edge
    pub lo: usize,
    /// its upper edge
    pub hi: usize,
    /// the zero crossing `a − lo`
    pub below: usize,
    /// the zero crossing `hi − a`
    pub above: usize,
}

/// A table read at a position that moves with time alone, `c · time + b`
/// (`b` of parameters and discrete values): its breakpoints are stop
/// times, so no step spans one. A condition such a table drives (a
/// controller's command from a driving cycle's target) is checked at least
/// at every breakpoint even when nothing the integrator integrates moves
/// (a car at rest), and the table's kinks fall on step ends.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeTable {
    /// the table
    pub table: u32,
    /// the axis read along time
    pub axis: usize,
    /// the breakpoints along that axis
    pub at: Vec<f64>,
    /// `c`, per second
    pub c: f64,
    /// `b`
    pub b: Expr,
    /// the model reads a derivative of the table (index reduction through
    /// it) that jumps at its breakpoints (a linear table's slope, a
    /// cubic's second derivative; judged by the prepared data's rules):
    /// what the integrator integrates has a kink at each, so the run stops
    /// where the cell before the breakpoint still holds (the step that
    /// reaches it reads that cell) and restarts the integrator there (no
    /// step's history spans the kink)
    pub kink: bool,
}

/// How the energy books take each stored energy's rate, `dE/dt` along the
/// solution, exactly: by forward-mode differentiation in the direction
/// `(1, y')` through the assignments that compute the variables the
/// stored energies read (the time's rate is one; a table's derivatives
/// are those of the model's interpolant, [`ModelFunctions::eval_table`]).
/// A stored energy whose variables reach a derivative or a previous value
/// through them is left to a finite difference.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoredRates {
    /// (variable, its expression), in evaluation order
    pub chain: Vec<(usize, Expr)>,
    /// per energy part ([`EnergyInfo::parts`]): whether its stored
    /// energy's rate is taken exactly
    pub exact: Vec<bool>,
}

impl StoredRates {
    /// Without the model's assignments: exact for the stored energies that
    /// read only states, discrete values, inputs and constants.
    pub fn from_sources(energy: &EnergyInfo, sources: &[VarSource]) -> StoredRates {
        let exact = energy
            .parts
            .iter()
            .map(|p| {
                p.stored.as_ref().is_some_and(|e| {
                    let mut ok = !reaches_unknown(e);
                    e.walk(&mut |x| {
                        if let Expr::Var(v) = x
                            && sources.get(v.0 as usize).is_none_or(|s| *s == VarSource::Computed)
                        {
                            ok = false;
                        }
                    });
                    ok
                })
            })
            .collect();
        StoredRates { chain: vec![], exact }
    }
}

/// Whether `e` reads what a rate along the solution cannot take exactly
/// here: a derivative, a previous value, a name.
fn reaches_unknown(e: &Expr) -> bool {
    let mut bad = false;
    e.walk(&mut |x| {
        if matches!(x, Expr::Der(_) | Expr::Pre(_) | Expr::Name(_)) {
            bad = true;
        }
    });
    bad
}

/// The assignments the stored energies' rates need (see [`StoredRates`]).
fn stored_rates(m: &PreparedModel, energy: &EnergyInfo, sources: &[VarSource]) -> StoredRates {
    let assigned: HashMap<Slot, usize> =
        m.assignments.iter().enumerate().map(|(k, a)| (a.target, k)).collect();
    let alias: HashMap<VarId, AliasTarget> = m.aliases.iter().map(|a| (a.var, a.target)).collect();
    let mut steps: BTreeSet<usize> = BTreeSet::new();
    let mut alias_steps: Vec<(usize, Expr)> = vec![];
    let mut exact = vec![];
    for p in &energy.parts {
        let Some(e) = &p.stored else {
            exact.push(false);
            continue;
        };
        let mut ok = !reaches_unknown(e);
        let (mut mine, mut my_aliases) = (BTreeSet::new(), vec![]);
        let mut seen: BTreeSet<VarId> = BTreeSet::new();
        let mut todo: Vec<VarId> = vec![];
        e.walk(&mut |x| {
            if let Expr::Var(v) = x {
                todo.push(*v);
            }
        });
        while ok && let Some(v) = todo.pop() {
            if !seen.insert(v) {
                continue;
            }
            if let Some(&k) = assigned.get(&Slot::Var(v)) {
                let a = &m.assignments[k].expr;
                if reaches_unknown(a) {
                    ok = false;
                }
                mine.insert(k);
                a.walk(&mut |x| {
                    if let Expr::Var(r) = x {
                        todo.push(*r);
                    }
                });
            } else if sources.get(v.0 as usize) == Some(&VarSource::Computed) {
                match alias.get(&v) {
                    Some(AliasTarget::Var { var, negated }) => {
                        let t = if *negated { -Expr::Var(*var) } else { Expr::Var(*var) };
                        my_aliases.push((v.0 as usize, t));
                        todo.push(*var);
                    }
                    _ => ok = false,
                }
            }
        }
        if ok {
            steps.extend(mine);
            for a in my_aliases {
                if !alias_steps.iter().any(|(v, _)| *v == a.0) {
                    alias_steps.push(a);
                }
            }
        }
        exact.push(ok);
    }
    let mut chain: Vec<(usize, Expr)> = steps
        .into_iter()
        .map(|k| {
            let a = &m.assignments[k];
            let (Slot::Var(w) | Slot::Der(w)) = a.target;
            (w.0 as usize, a.expr.clone())
        })
        .collect();
    // aliases after what they copy (an alias of an alias after its target)
    alias_steps.reverse();
    chain.extend(alias_steps);
    StoredRates { chain, exact }
}

impl RunInfo {
    /// The minimal run information for a model of `n_y` unknowns whose
    /// functions are written by hand (tests, test doubles): no names beyond
    /// numbers, unit nominal values, no events, no books.
    pub fn bare(n_y: usize, n_vars: usize, params: Vec<f64>) -> RunInfo {
        RunInfo {
            var_names: (0..n_vars).map(|i| format!("v{i}")).collect(),
            y_nominal: vec![1.0; n_y],
            whens: vec![],
            root_dirs: vec![],
            when_labels: vec![],
            when_strict: vec![],
            params,
            y_names: (0..n_y).map(|i| format!("y{i}")).collect(),
            y_dummy: vec![false; n_y],
            residual_labels: vec![],
            modes: vec![],
            time_events: vec![],
            blocks: vec![],
            pattern: None,
            var_sources: vec![VarSource::Computed; n_vars],
            energy: None,
            asserts: vec![],
            table_names: vec![],
            table_args: vec![],
            table_when: vec![],
            init_labels: vec![],
            init_unknowns: vec![],
            impulse: None,
            time_crossings: vec![],
            events_read_z: true,
            dynamic_discretes: vec![],
            z_discretes: vec![],
            stored_rates: None,
            time_tables: vec![],
            time_functions: vec![],
            table_breaks: vec![],
            table_axes: vec![],
            table_axis_names: vec![],
            state_sets: vec![],
            choices: None,
            held: vec![],
            state_reads: vec![],
            mag: None,
        }
    }

    /// Gathers the run information from a prepared model.
    pub fn from_prepared(m: &PreparedModel) -> RunInfo {
        let flat = &m.flat;
        let nominal = |v: VarId| flat.var(v).nominal.abs().max(1e-30);
        let mut y_nominal: Vec<f64> = m.states.iter().map(|v| nominal(*v)).collect();
        let mut y_names: Vec<String> = m.states.iter().map(|v| flat.var(*v).name.clone()).collect();
        for s in &m.algebraics {
            let (Slot::Var(v) | Slot::Der(v)) = *s;
            y_nominal.push(nominal(v));
            y_names.push(match s {
                Slot::Var(_) => flat.var(v).name.clone(),
                Slot::Der(_) => format!("der({})", flat.var(v).name),
            });
        }
        let mut root_dirs = vec![0; m.zero_crossings.len()];
        for w in &m.whens {
            root_dirs[w.crossing] = match w.direction {
                Direction::Rising => 1,
                Direction::Falling => -1,
                Direction::Both => 0,
            };
        }
        // a held read's edges: positive inside its cell, watched as they
        // fall (the argument leaves the cell)
        for a in m.held.iter().flat_map(|h| &h.axes) {
            for c in [a.below, a.above] {
                if c < root_dirs.len() {
                    root_dirs[c] = -1;
                }
            }
        }
        let labelled = |o: &lsim_ir::Origin| {
            let who = flat.instance_name(o.instance);
            match &o.label {
                Some(l) => format!("{who}: {l}"),
                None => who,
            }
        };
        // an equation without a label of its own (a model written in the
        // text format): its text, where it is the only flat equation of its
        // instance's equation (`the model: x * x + y * y = L * L`, not `the
        // model`)
        let mut written: HashMap<(lsim_ir::InstanceId, usize), Option<usize>> = HashMap::new();
        let all = flat.equations.iter().chain(&flat.initial_equations);
        for (k, e) in all.clone().enumerate() {
            if let (lsim_ir::flat::OriginKind::Component { index }, None) =
                (&e.origin.kind, &e.origin.label)
            {
                written
                    .entry((e.origin.instance, *index))
                    .and_modify(|one| *one = None)
                    .or_insert(Some(k));
            }
        }
        let equation = |o: &lsim_ir::Origin| {
            let text = match (&o.kind, &o.label) {
                (lsim_ir::flat::OriginKind::Component { index }, None) => {
                    written.get(&(o.instance, *index)).copied().flatten()
                }
                _ => None,
            };
            match text.and_then(|k| all.clone().nth(k)) {
                Some(e) => format!(
                    "{}: {} = {}",
                    flat.instance_name(o.instance),
                    named(flat, &e.lhs),
                    named(flat, &e.rhs)
                ),
                None => labelled(o),
            }
        };
        let d_index: HashMap<VarId, usize> =
            m.discretes.iter().enumerate().map(|(k, v)| (*v, k)).collect();
        let sources = var_sources(m);
        let energy = energy_info(m);
        let dynamic_discretes = dynamic_discretes(m, &energy);
        let z_discretes = z_discretes(m);
        let impulse = impulse_info(m, &energy, &sources).map(Arc::new);
        let stored_rates = Some(Arc::new(stored_rates(m, &energy, &sources)));
        let time_crossings: Vec<Option<TimeCrossing>> = {
            let discrete: std::collections::HashSet<VarId> = m.discretes.iter().copied().collect();
            m.zero_crossings.iter().map(|z| time_crossing(&z.expr, &discrete)).collect()
        };
        let blocks = m
            .external
            .iter()
            .map(|b| BlockInfo {
                name: flat.instance_name(b.instance),
                inputs: b.inputs.iter().map(|v| v.0 as usize).collect(),
                outputs: b.outputs.iter().filter_map(|v| d_index.get(v).copied()).collect(),
                period: b.period,
                chains: b
                    .inputs
                    .iter()
                    .map(|v| match sources[v.0 as usize] {
                        VarSource::Computed => input_chain(m, *v),
                        _ => None,
                    })
                    .collect(),
            })
            .collect();
        // the iteration variables a state's rate is assigned from alone: the
        // derivative of what is integrated, as a dummy derivative is
        let rate_of_state: BTreeSet<VarId> = m
            .assignments
            .iter()
            .filter_map(|a| match (&a.target, &a.expr) {
                (Slot::Der(_), Expr::Var(v)) => Some(*v),
                _ => None,
            })
            .collect();
        RunInfo {
            var_names: flat.vars.iter().map(|v| v.name.clone()).collect(),
            y_nominal,
            whens: m.whens.iter().map(|w| (w.crossing, w.direction)).collect(),
            root_dirs,
            when_labels: m.whens.iter().map(|w| labelled(&w.origin)).collect(),
            when_strict: m.whens.iter().map(|w| w.strict).collect(),
            params: flat.params.iter().map(|p| p.value).collect(),
            y_names,
            y_dummy: m
                .states
                .iter()
                .map(|_| false)
                .chain(m.algebraics.iter().map(|s| {
                    matches!(s, Slot::Var(v) if m.dummy_derivatives.contains(v)
                        || rate_of_state.contains(v))
                }))
                .collect(),
            residual_labels: m.residuals.iter().map(|r| equation(&r.origin)).collect(),
            modes: m
                .modes
                .iter()
                .filter_map(|md| {
                    Some(ModeInfo {
                        crossing: md.crossing,
                        discrete: *d_index.get(&md.var)?,
                        label: labelled(&md.origin),
                    })
                })
                .collect(),
            time_events: vec![],
            blocks,
            pattern: Some(
                if m.jac_pattern.n > 0 && m.jac_pattern.col_ptr.len() == m.jac_pattern.n + 1 {
                    m.jac_pattern.clone()
                } else {
                    structural_pattern(m)
                },
            ),
            energy: Some(Arc::new(energy)),
            asserts: flat
                .asserts
                .iter()
                .map(|a| AssertInfo {
                    condition: a.condition.clone(),
                    message: format!("{}: {}", labelled(&a.origin), a.message),
                    error: a.error,
                })
                .collect(),
            table_names: flat.tables.iter().map(|t| t.name.clone()).collect(),
            table_args: table_args(m),
            table_when: table_when(m),
            init_labels: m.init.residuals.iter().map(|r| equation(&r.origin)).collect(),
            init_unknowns: m
                .init
                .unknowns
                .iter()
                .map(|s| match *s {
                    Slot::Var(v) => flat.var(v).name.clone(),
                    Slot::Der(v) => format!("der({})", flat.var(v).name),
                })
                .collect(),
            impulse,
            time_functions: time_functions(m, &sources, &time_crossings),
            table_breaks: flat
                .tables
                .iter()
                .map(|t| if t.data.dims() == 1 { t.data.points(0).to_vec() } else { vec![] })
                .collect(),
            table_axes: flat
                .tables
                .iter()
                .map(|t| {
                    if t.data.dims() >= 2 {
                        t.data.axes.iter().map(|a| a.points.clone()).collect()
                    } else {
                        vec![]
                    }
                })
                .collect(),
            table_axis_names: flat
                .tables
                .iter()
                .map(|t| t.data.axes.iter().map(|a| a.name.clone()).collect())
                .collect(),
            var_sources: sources,
            time_crossings,
            events_read_z: events_read_z(m),
            dynamic_discretes,
            z_discretes,
            stored_rates,
            time_tables: time_tables(m),
            state_sets: m.state_sets.iter().map(StateSetInfo::new).collect(),
            choices: None,
            held: m
                .held
                .iter()
                .map(|h| {
                    let at =
                        |v: &VarId| *d_index.get(v).expect("a held read's variables are discrete");
                    let (table, order) = match &h.read {
                        Expr::Table { table, order, .. } => (*table, order),
                        _ => unreachable!("a held read is a table read"),
                    };
                    HeldInfo {
                        table,
                        order: padded(order, h.degree.len()),
                        degree: h.degree.clone(),
                        axes: h
                            .axes
                            .iter()
                            .map(|a| HeldAxisInfo {
                                cell: at(&a.cell),
                                anchor: at(&a.anchor),
                                lo: at(&a.lo),
                                hi: at(&a.hi),
                                below: a.below,
                                above: a.above,
                            })
                            .collect(),
                        coef: h.coef.iter().map(at).collect(),
                        edges: match &h.cells {
                            lsim_ir::HeldCells::Points => None,
                            lsim_ir::HeldCells::Edges(e) => Some(HeldEdgesInfo {
                                from: at(&e.from),
                                to: at(&e.to),
                                offset: at(&e.offset),
                                anchor_end: at(&e.anchor_end),
                            }),
                        },
                        label: flat.tables[table as usize].name.clone(),
                        released: at(&h.released),
                        group: h.group as usize,
                        jumps: h.jumps,
                    }
                })
                .collect(),
            state_reads: state_reads(m),
            mag: Some(Arc::new(MagInfo {
                assign: m.assignments.iter().map(|a| (a.target, a.expr.clone())).collect(),
                resid: m.residuals.iter().map(|r| r.expr.clone()).collect(),
                roots: m.zero_crossings.iter().map(|z| z.expr.clone()).collect(),
                y_slots: m
                    .states
                    .iter()
                    .map(|v| Slot::Var(*v))
                    .chain(m.algebraics.iter().copied())
                    .collect(),
                d_vars: m.discretes.clone(),
                u_vars: m.inputs.clone(),
            })),
        }
    }

    /// How a message names axis `axis` of table `k`: `first`, `second` …,
    /// with its name when it has one (`first (Speed)`).
    pub fn axis_words(&self, k: u32, axis: u32) -> String {
        let name = self
            .table_axis_names
            .get(k as usize)
            .and_then(|n| n.get(axis as usize))
            .filter(|n| !n.is_empty());
        let ord = lsim_ir::table::ordinal(axis as usize);
        name.map_or(ord.clone(), |n| format!("{ord} ({n})"))
    }

    /// Table guard `k`'s axis's first and last data point where its read
    /// is, `eval` giving the value of each argument of the read: where the
    /// axis's data cover different ranges, the range the read's points
    /// cover ([`lsim_ir::interp::Table::range_at`]), else its first and
    /// last point. `None` where the run does not know them.
    pub fn guard_range(
        &self,
        model: &dyn lsim_ir::runtime::ModelFunctions,
        k: usize,
        mut eval: impl FnMut(&lsim_ir::Expr) -> f64,
    ) -> Option<(f64, f64)> {
        let guards = model.table_guard_list();
        let (g, (table, _)) = (guards.get(k)?, self.table_args.get(k)?);
        if self.table_args.len() != guards.len() || *table != g.table {
            return None;
        }
        let points = self.table_points(g.table, g.axis as usize);
        let whole = (*points.first()?, *points.last()?);
        let axis = g.axis as usize;
        let Some(t) = model.table_interp(g.table).filter(|t| t.has_own(axis)) else {
            return Some(whole);
        };
        // (the read's guards are one per axis, in order: those before it
        // give the arguments before it)
        let first = k.checked_sub(axis)?;
        let mut args = Vec::with_capacity(axis + 1);
        for j in 0..=axis {
            let (gj, (tj, a)) = (guards.get(first + j)?, self.table_args.get(first + j)?);
            if *tj != g.table || gj.axis as usize != j {
                return Some(whole);
            }
            args.push(eval(a));
        }
        Some(t.range_at(axis, &args))
    }

    /// The breakpoints of table `k` along `axis`, as the run has them (the
    /// model's own where they differ from the prepared ones:
    /// [`RunInfo::with_model_tables`]).
    pub fn table_points(&self, k: u32, axis: usize) -> &[f64] {
        let k = k as usize;
        match self.table_axes.get(k) {
            Some(a) if !a.is_empty() => a.get(axis).map_or(&[], |p| p.as_slice()),
            _ => self.table_breaks.get(k).map_or(&[], |b| b.as_slice()),
        }
    }

    /// The run with the tables `model` gives, when they differ from the
    /// prepared ones (`None`: they do not, or the model does not give its
    /// tables' breakpoints, [`ModelFunctions::table_axes`]): a compiled
    /// model's tables may be swapped after preparation, and the
    /// enclosures of the conditions on functions of time, and the stops at
    /// the breakpoints of the tables read along time, must follow the data
    /// the model interpolates.
    pub fn with_model_tables(&self, model: &dyn ModelFunctions) -> Option<RunInfo> {
        let n = self.table_names.len().max(self.table_breaks.len()).max(self.table_axes.len());
        let mut changed: Vec<(usize, Vec<Vec<f64>>)> = vec![];
        for k in 0..n {
            let Some(all) = model.table_axes(k as u32) else { continue };
            let (breaks, axes) =
                if all.len() == 1 { (all[0].clone(), vec![]) } else { (vec![], all.clone()) };
            // (a table the run has no entry for: no breakpoints, no axes)
            let same = self.table_breaks.get(k).map_or(breaks.is_empty(), |b| *b == breaks)
                && self.table_axes.get(k).map_or(axes.is_empty(), |a| *a == axes);
            if !same {
                changed.push((k, all));
            }
        }
        if changed.is_empty() {
            return None;
        }
        let mut info = self.clone();
        info.table_breaks.resize(n, vec![]);
        info.table_axes.resize(n, vec![]);
        for (k, all) in changed {
            if all.len() == 1 {
                info.table_breaks[k] = all[0].clone();
                info.table_axes[k] = vec![];
            } else {
                info.table_breaks[k] = vec![];
                info.table_axes[k] = all.clone();
            }
            for tt in info.time_tables.iter_mut().filter(|tt| tt.table as usize == k) {
                tt.at = all.get(tt.axis).cloned().unwrap_or_default();
            }
        }
        Some(info)
    }

    /// The same run with other parameter values (a sweep's set). Bound
    /// parameters are not re-evaluated here: the caller passes a complete,
    /// consistent vector.
    pub fn with_params(&self, params: &[f64]) -> RunInfo {
        RunInfo { params: params.to_vec(), ..self.clone() }
    }
}

/// The impulse projection's structure ([`ImpulseInfo`]); `None` when the
/// model declares no rigid engagement.
fn impulse_info(
    m: &PreparedModel,
    energy: &EnergyInfo,
    sources: &[VarSource],
) -> Option<ImpulseInfo> {
    if m.flat.engagements.is_empty() {
        return None;
    }
    let part_of = |i: lsim_ir::InstanceId| {
        let path = &m.flat.instance(i).path;
        energy.parts.iter().position(|p| &p.path == path)
    };
    let read = |e: &Expr, out: &mut BTreeSet<usize>| {
        e.walk(&mut |x| {
            if let Expr::Var(v) = x {
                out.insert(v.0 as usize);
            }
        })
    };
    let mut parts = vec![];
    let mut wanted: BTreeSet<usize> = BTreeSet::new();
    for (k, p) in energy.parts.iter().enumerate() {
        let Some(e) = &p.stored else { continue };
        let mut at = BTreeSet::new();
        read(e, &mut at);
        wanted.extend(at.iter().copied());
        parts.push((k, at.into_iter().collect()));
    }
    let links: Vec<ImpulseLink> = m
        .flat
        .impulse
        .iter()
        .map(|l| {
            read(&l.keep, &mut wanted);
            ImpulseLink {
                keep: l.keep.clone(),
                active: l.active.clone(),
                part: part_of(l.origin.instance),
            }
        })
        .collect();
    let engagements: Vec<EngagementInfo> = m
        .flat
        .engagements
        .iter()
        .map(|en| {
            read(&en.changes, &mut wanted);
            EngagementInfo { changes: en.changes.clone(), part: part_of(en.origin.instance) }
        })
        .collect();
    // the assignments these variables need, in evaluation order; aliases
    // of computed variables after them
    let assigned: HashMap<Slot, usize> =
        m.assignments.iter().enumerate().map(|(k, a)| (a.target, k)).collect();
    let alias: HashMap<VarId, AliasTarget> = m.aliases.iter().map(|a| (a.var, a.target)).collect();
    let mut need: BTreeSet<usize> = BTreeSet::new();
    let mut alias_steps: Vec<(usize, bool, Expr)> = vec![];
    let mut seen: BTreeSet<Slot> = BTreeSet::new();
    let mut todo: Vec<Slot> = wanted.iter().map(|v| Slot::Var(VarId(*v as u32))).collect();
    while let Some(slot) = todo.pop() {
        if !seen.insert(slot) {
            continue;
        }
        if let Some(&k) = assigned.get(&slot) {
            need.insert(k);
            m.assignments[k].expr.walk(&mut |x| match x {
                Expr::Var(r) => todo.push(Slot::Var(*r)),
                Expr::Der(r) => todo.push(Slot::Der(*r)),
                _ => {}
            });
        } else if let Slot::Var(v) = slot
            && sources.get(v.0 as usize) == Some(&VarSource::Computed)
            && let Some(AliasTarget::Var { var, negated }) = alias.get(&v)
        {
            let e = if *negated { -Expr::Var(*var) } else { Expr::Var(*var) };
            alias_steps.push((v.0 as usize, false, e));
            todo.push(Slot::Var(*var));
        }
    }
    let mut chain: Vec<(usize, bool, Expr)> = need
        .into_iter()
        .map(|k| {
            let a = &m.assignments[k];
            let (Slot::Var(w) | Slot::Der(w)) = a.target;
            (w.0 as usize, matches!(a.target, Slot::Der(_)), a.expr.clone())
        })
        .collect();
    chain.extend(alias_steps.into_iter().rev());
    let y_of: HashMap<VarId, usize> = m.states.iter().enumerate().map(|(i, v)| (*v, i)).collect();
    let d_of: HashMap<VarId, usize> =
        m.discretes.iter().enumerate().map(|(k, v)| (*v, k)).collect();
    let restarts = m
        .flat
        .restarts
        .iter()
        .filter_map(|r| Some((*y_of.get(&r.continuous)?, *d_of.get(&r.jump)?)))
        .collect();
    Some(ImpulseInfo::new(parts, engagements, links, chain, restarts, sources, m.states.len()))
}

/// The tables read at a position affine in time ([`TimeTable`]), through
/// the assignments that compute it.
fn time_tables(m: &PreparedModel) -> Vec<TimeTable> {
    let discrete: std::collections::HashSet<VarId> = m.discretes.iter().copied().collect();
    let assigned: HashMap<VarId, &Expr> = m
        .assignments
        .iter()
        .filter_map(|a| match a.target {
            Slot::Var(v) => Some((v, &a.expr)),
            Slot::Der(_) => None,
        })
        .collect();
    // a computed variable that moves with time alone, as `c · time + b`
    // (memoised; None: it reads a state or an iteration variable)
    fn affine_var(
        v: VarId,
        assigned: &HashMap<VarId, &Expr>,
        discrete: &std::collections::HashSet<VarId>,
        memo: &mut HashMap<VarId, Option<Expr>>,
        depth: usize,
    ) -> Option<Expr> {
        if let Some(m) = memo.get(&v) {
            return m.clone();
        }
        let def = *assigned.get(&v)?;
        if depth > 64 {
            return None;
        }
        let r = resolve(def, assigned, discrete, memo, depth + 1).and_then(|e| {
            let (c, b) = time_affine(&e, discrete)?;
            Some(Expr::Const(c) * Expr::Time + b)
        });
        memo.insert(v, r.clone());
        r
    }
    // `e` with its computed variables replaced by their forms in time
    fn resolve(
        e: &Expr,
        assigned: &HashMap<VarId, &Expr>,
        discrete: &std::collections::HashSet<VarId>,
        memo: &mut HashMap<VarId, Option<Expr>>,
        depth: usize,
    ) -> Option<Expr> {
        let mut ok = true;
        let out = e.clone().rewrite(&mut |x| match x {
            Expr::Var(v) if assigned.contains_key(&v) => {
                affine_var(v, assigned, discrete, memo, depth).unwrap_or_else(|| {
                    ok = false;
                    Expr::Var(v)
                })
            }
            other => other,
        });
        ok.then_some(out)
    }
    let mut memo: HashMap<VarId, Option<Expr>> = HashMap::new();
    let mut seen: BTreeSet<(u32, usize, String)> = BTreeSet::new();
    let mut out = vec![];
    let mut visit = |e: &Expr| {
        e.walk(&mut |x| {
            let Expr::Table { table, args, .. } = x else { return };
            for (axis, arg) in args.iter().enumerate() {
                let Some(pos) = resolve(arg, &assigned, &discrete, &mut memo, 0) else { continue };
                let Some((c, b)) = time_affine(&pos, &discrete) else { continue };
                if c == 0.0 || !c.is_finite() {
                    continue;
                }
                let Some(t) = m.flat.tables.get(*table as usize) else { continue };
                let at = t.data.axes.get(axis).map(|a| a.points.clone()).unwrap_or_default();
                if at.is_empty() || !seen.insert((*table, axis, format!("{c} {b}"))) {
                    continue;
                }
                out.push(TimeTable { table: *table, axis, at, c, b, kink: false });
            }
        })
    };
    for a in &m.assignments {
        visit(&a.expr);
    }
    for r in &m.residuals {
        visit(&r.expr);
    }
    for z in &m.zero_crossings {
        visit(&z.expr);
    }
    // the tables a derivative is read of where it jumps: a read of total
    // order one more than the table is continuously differentiable (a
    // linear table's slope, a cubic's second derivative, a held table's
    // slope at its edges); a cubic's slope is continuous and needs nothing
    let mut kinked = BTreeSet::new();
    for e in m.assignments.iter().map(|a| &a.expr).chain(m.residuals.iter().map(|r| &r.expr)) {
        e.walk(&mut |x| {
            if let Expr::Table { table, order, .. } = x
                && !lsim_ir::expr::is_value(order)
                && let Some(t) = m.flat.tables.get(*table as usize)
            {
                let r: u32 = order.iter().map(|&o| u32::from(o)).sum();
                if r > lsim_ir::interp::continuity(&t.data) {
                    kinked.insert(*table);
                }
            }
        });
    }
    for tt in &mut out {
        tt.kink = kinked.contains(&tt.table);
    }
    out
}

/// How each zero-crossing function that reads time, and is not a time
/// crossing, is kept from being stepped over ([`TimeFunction`]): the
/// computed variables that read time are replaced by their definitions
/// (through the assignments and aliases); what is left reads time,
/// parameters and constant values (discrete values, and computed values
/// of them), or continuous variables too.
fn time_functions(
    m: &PreparedModel,
    sources: &[VarSource],
    crossings: &[Option<TimeCrossing>],
) -> Vec<Option<TimeFunction>> {
    let assigned: HashMap<VarId, &Expr> = m
        .assignments
        .iter()
        .filter_map(|a| match a.target {
            Slot::Var(v) => Some((v, &a.expr)),
            Slot::Der(_) => None,
        })
        .collect();
    let alias: HashMap<VarId, AliasTarget> = m.aliases.iter().map(|a| (a.var, a.target)).collect();
    let mut r = Resolver { assigned, alias, sources, memo: HashMap::new() };
    // (a pure function grown past this many nodes is not searched)
    const MAX_NODES: usize = 20_000;
    // a held table read's cell edges are left to root finding: their
    // argument moves with the states (two crossings inside one step, out
    // of a cell and back, are the known limit of conditions on states)
    let held: BTreeSet<usize> =
        m.held.iter().flat_map(|h| &h.axes).flat_map(|a| [a.below, a.above]).collect();
    m.zero_crossings
        .iter()
        .enumerate()
        .map(|(k, z)| {
            if crossings.get(k).is_some_and(|c| c.is_some()) || held.contains(&k) {
                return None;
            }
            // (what it reads through its definitions: a mixed function is
            // scanned on its own expression and chain, so the size of its
            // definitions resolved, which only a pure function uses, does
            // not bound it)
            let (time, cont) = r.reads(&z.expr, 0);
            if !time {
                return None;
            }
            if cont {
                return match r.chain_of(&z.expr) {
                    Some(chain) => Some(TimeFunction::Mixed { chain, g: z.expr.clone() }),
                    None => Some(TimeFunction::Unhandled),
                };
            }
            let Some(g) = r.resolve(&z.expr, 0) else {
                return Some(TimeFunction::Unhandled);
            };
            let mut nodes = 0;
            g.walk(&mut |_| nodes += 1);
            if nodes > MAX_NODES {
                return Some(TimeFunction::Unhandled);
            }
            Some(TimeFunction::Pure(g))
        })
        .collect()
}

/// Resolves the computed variables that read time ([`time_functions`]).
struct Resolver<'a> {
    assigned: HashMap<VarId, &'a Expr>,
    alias: HashMap<VarId, AliasTarget>,
    sources: &'a [VarSource],
    /// per variable: (reads time, reads continuous variables)
    memo: HashMap<VarId, (bool, bool)>,
}

impl Resolver<'_> {
    /// Whether variable `v` reads time, and continuous variables (states,
    /// iteration variables, inputs, anything not known).
    fn var(&mut self, v: VarId, depth: usize) -> (bool, bool) {
        if let Some(c) = self.memo.get(&v) {
            return *c;
        }
        let out = match self.sources.get(v.0 as usize) {
            Some(VarSource::D(_) | VarSource::NegD(_) | VarSource::Const(_)) => (false, false),
            Some(VarSource::Computed) if depth < 64 => {
                if let Some(e) = self.assigned.get(&v).copied() {
                    self.reads(e, depth + 1)
                } else {
                    match self.alias.get(&v).copied() {
                        Some(AliasTarget::Var { var, .. }) => self.var(var, depth + 1),
                        Some(AliasTarget::Const(_)) => (false, false),
                        None => (false, true),
                    }
                }
            }
            _ => (false, true),
        };
        self.memo.insert(v, out);
        out
    }

    /// Whether `e` reads time, and continuous variables.
    fn reads(&mut self, e: &Expr, depth: usize) -> (bool, bool) {
        let mut vars = vec![];
        let (mut time, mut cont) = (false, false);
        e.walk(&mut |x| match x {
            Expr::Time => time = true,
            Expr::Der(_) | Expr::Name(_) => cont = true,
            Expr::Var(v) | Expr::Pre(v) => vars.push(*v),
            _ => {}
        });
        for v in vars {
            let (t, c) = self.var(v, depth);
            time |= t;
            cont |= c;
        }
        (time, cont)
    }

    /// `e` with the computed variables that read time replaced by their
    /// definitions (`None`: too deep).
    fn resolve(&mut self, e: &Expr, depth: usize) -> Option<Expr> {
        if depth > 64 {
            return None;
        }
        let mut ok = true;
        let out = e.clone().rewrite(&mut |x| match x {
            Expr::Var(v) if self.var(v, depth).0 => {
                let def = match self.assigned.get(&v).copied() {
                    Some(def) => self.resolve(def, depth + 1),
                    None => match self.alias.get(&v).copied() {
                        Some(AliasTarget::Var { var, negated }) => {
                            let t = self.resolve(&Expr::Var(var), depth + 1);
                            if negated { t.map(|t| -t) } else { t }
                        }
                        _ => None,
                    },
                };
                def.unwrap_or_else(|| {
                    ok = false;
                    Expr::Var(v)
                })
            }
            other => other,
        });
        ok.then_some(out)
    }

    /// The computed variables `e` reads, through the assignments and
    /// aliases, each with its definition, in evaluation order (`None`: one
    /// that nothing defines, a definition that reads itself, or past
    /// 100,000 of them).
    fn chain_of(&self, e: &Expr) -> Option<Vec<(usize, Expr)>> {
        let mut out: Vec<(usize, Expr)> = vec![];
        let mut done: std::collections::HashSet<VarId> = Default::default();
        let mut open: std::collections::HashSet<VarId> = Default::default();
        // depth first, a variable after what it reads (an explicit stack:
        // (variable, its definition's reads pushed already))
        let reads = |x: &Expr| {
            let mut v = vec![];
            x.walk(&mut |y| {
                if let Expr::Var(w) | Expr::Pre(w) = y {
                    v.push(*w);
                }
            });
            v
        };
        let mut stack: Vec<(VarId, bool)> =
            reads(e).into_iter().rev().map(|v| (v, false)).collect();
        while let Some((v, expanded)) = stack.pop() {
            if done.contains(&v) || self.sources.get(v.0 as usize) != Some(&VarSource::Computed) {
                continue;
            }
            if !expanded && !open.insert(v) {
                // reached again before its definition is done: a loop
                return None;
            }
            let def = match self.assigned.get(&v).copied() {
                Some(d) => d.clone(),
                None => match self.alias.get(&v).copied() {
                    Some(AliasTarget::Var { var, negated }) => {
                        if negated {
                            -Expr::Var(var)
                        } else {
                            Expr::Var(var)
                        }
                    }
                    Some(AliasTarget::Const(c)) => Expr::Const(c),
                    None => return None,
                },
            };
            if expanded {
                done.insert(v);
                open.remove(&v);
                out.push((v.0 as usize, def));
            } else {
                stack.push((v, true));
                for w in reads(&def).into_iter().rev() {
                    if !done.contains(&w) {
                        stack.push((w, false));
                    }
                }
            }
            if out.len() > 100_000 {
                return None;
            }
        }
        Some(out)
    }
}

/// The crossing time of `f` when it is `c · time + b` with a constant
/// `c ≠ 0` and `b` free of time and of continuous variables: `at = −b / c`
/// (written so that `time − t1` gives `t1` exactly).
pub fn time_crossing(
    f: &Expr,
    discrete: &std::collections::HashSet<VarId>,
) -> Option<TimeCrossing> {
    let (c, b) = time_affine(f, discrete)?;
    if c == 0.0 || !c.is_finite() {
        return None;
    }
    let at = if c == 1.0 {
        neg(b)
    } else if c == -1.0 {
        b
    } else {
        Expr::Binary(lsim_ir::expr::BinaryOp::Div, Box::new(neg(b)), Box::new(Expr::Const(c)))
    };
    Some(TimeCrossing { at, rising: c > 0.0 })
}

fn neg(e: Expr) -> Expr {
    match e {
        Expr::Neg(a) => *a,
        Expr::Const(v) => Expr::Const(-v),
        e => Expr::Neg(Box::new(e)),
    }
}

/// `e` as `c · time + b` (c a constant, b free of time and of continuous
/// variables), if it is one.
fn time_affine(e: &Expr, discrete: &std::collections::HashSet<VarId>) -> Option<(f64, Expr)> {
    use lsim_ir::expr::BinaryOp::*;
    let timeless = |e: &Expr| {
        !e.any(&mut |x| match x {
            Expr::Time | Expr::Der(_) | Expr::Name(_) => true,
            Expr::Var(v) | Expr::Pre(v) => !discrete.contains(v),
            _ => false,
        })
    };
    if timeless(e) {
        return Some((0.0, e.clone()));
    }
    let add = |a: Expr, b: Expr, minus: bool| -> Expr {
        match (a, b) {
            (a, Expr::Const(0.0)) => a,
            (Expr::Const(0.0), b) => {
                if minus {
                    neg(b)
                } else {
                    b
                }
            }
            (a, b) => Expr::Binary(if minus { Sub } else { Add }, Box::new(a), Box::new(b)),
        }
    };
    match e {
        Expr::Time => Some((1.0, Expr::Const(0.0))),
        Expr::Neg(a) => {
            let (c, b) = time_affine(a, discrete)?;
            Some((-c, neg(b)))
        }
        Expr::Binary(op @ (Add | Sub), a, b) => {
            let (ca, ea) = time_affine(a, discrete)?;
            let (cb, eb) = time_affine(b, discrete)?;
            let minus = *op == Sub;
            Some((if minus { ca - cb } else { ca + cb }, add(ea, eb, minus)))
        }
        Expr::Binary(Mul, a, b) => {
            let (ca, ea) = time_affine(a, discrete)?;
            let (cb, eb) = time_affine(b, discrete)?;
            match (ca == 0.0, cb == 0.0, &ea, &eb) {
                (true, false, Expr::Const(k), _) => {
                    Some((k * cb, Expr::Binary(Mul, Box::new(Expr::Const(*k)), Box::new(eb))))
                }
                (false, true, _, Expr::Const(k)) => {
                    Some((ca * k, Expr::Binary(Mul, Box::new(ea), Box::new(Expr::Const(*k)))))
                }
                _ => None,
            }
        }
        Expr::Binary(Div, a, b) => {
            let (ca, ea) = time_affine(a, discrete)?;
            match time_affine(b, discrete)? {
                (cb, Expr::Const(k)) if cb == 0.0 && k != 0.0 => {
                    Some((ca / k, Expr::Binary(Div, Box::new(ea), Box::new(Expr::Const(k)))))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Per discrete value: whether it reaches a state's derivative, a residual,
/// an energy integrand, a zero-crossing function or a table's argument
/// through the assignments ([`RunInfo::dynamic_discretes`]).
fn dynamic_discretes(m: &PreparedModel, energy: &EnergyInfo) -> Vec<bool> {
    let mut deps: HashMap<Slot, BTreeSet<usize>> = HashMap::new();
    for (k, v) in m.discretes.iter().enumerate() {
        deps.insert(Slot::Var(*v), [k].into());
    }
    let read = |e: &Expr, deps: &HashMap<Slot, BTreeSet<usize>>| {
        let mut out = BTreeSet::new();
        e.walk(&mut |x| {
            let s = match x {
                Expr::Var(v) | Expr::Pre(v) => Slot::Var(*v),
                Expr::Der(v) => Slot::Der(*v),
                _ => return,
            };
            if let Some(d) = deps.get(&s) {
                out.extend(d.iter().copied());
            }
        });
        out
    };
    for a in &m.assignments {
        let s = read(&a.expr, &deps);
        deps.insert(a.target, s);
    }
    // an alias reads what its target reads
    for a in &m.aliases {
        if let AliasTarget::Var { var, .. } = a.target
            && let Some(s) = deps.get(&Slot::Var(var)).cloned()
        {
            deps.insert(Slot::Var(a.var), s);
        }
    }
    let mut dynamic = vec![false; m.discretes.len()];
    let mut mark = |s: &BTreeSet<usize>| {
        for k in s {
            dynamic[*k] = true;
        }
    };
    for v in &m.states {
        if let Some(s) = deps.get(&Slot::Der(*v)) {
            mark(s);
        }
    }
    for r in &m.residuals {
        mark(&read(&r.expr, &deps));
    }
    for z in &m.zero_crossings {
        mark(&read(&z.expr, &deps));
    }
    // (a table's guard watches its arguments)
    for a in &m.assignments {
        if a.expr.any(&mut |x| matches!(x, Expr::Table { .. })) {
            mark(&read(&a.expr, &deps));
        }
    }
    for p in &energy.parts {
        for e in [Some(&p.power), p.loss.as_ref(), p.stored.as_ref()].into_iter().flatten() {
            mark(&read(e, &deps));
        }
    }
    dynamic
}

/// Per discrete value: whether it reaches a residual of the iteration
/// variables through the assignments ([`RunInfo::z_discretes`]).
fn z_discretes(m: &PreparedModel) -> Vec<bool> {
    let mut deps: HashMap<Slot, BTreeSet<usize>> = HashMap::new();
    for (k, v) in m.discretes.iter().enumerate() {
        deps.insert(Slot::Var(*v), [k].into());
    }
    let read = |e: &Expr, deps: &HashMap<Slot, BTreeSet<usize>>| {
        let mut out = BTreeSet::new();
        e.walk(&mut |x| {
            let s = match x {
                Expr::Var(v) | Expr::Pre(v) => Slot::Var(*v),
                Expr::Der(v) => Slot::Der(*v),
                _ => return,
            };
            if let Some(d) = deps.get(&s) {
                out.extend(d.iter().copied());
            }
        });
        out
    };
    for a in &m.assignments {
        let s = read(&a.expr, &deps);
        deps.insert(a.target, s);
    }
    for a in &m.aliases {
        if let AliasTarget::Var { var, .. } = a.target
            && let Some(s) = deps.get(&Slot::Var(var)).cloned()
        {
            deps.insert(Slot::Var(a.var), s);
        }
    }
    let mut out = vec![false; m.discretes.len()];
    for r in &m.residuals {
        for k in read(&r.expr, &deps) {
            out[k] = true;
        }
    }
    out
}

/// Whether an event's condition or assigned value reads an iteration
/// variable, through the assignments ([`RunInfo::events_read_z`]).
fn events_read_z(m: &PreparedModel) -> bool {
    if m.algebraics.is_empty() {
        return false;
    }
    let mut reads: HashMap<Slot, bool> = m.algebraics.iter().map(|s| (*s, true)).collect();
    let depends = |e: &Expr, reads: &HashMap<Slot, bool>| {
        e.any(&mut |x| match x {
            Expr::Var(v) | Expr::Pre(v) => reads.get(&Slot::Var(*v)).copied().unwrap_or(false),
            Expr::Der(v) => reads.get(&Slot::Der(*v)).copied().unwrap_or(false),
            _ => false,
        })
    };
    for a in &m.assignments {
        let r = depends(&a.expr, &reads);
        reads.insert(a.target, r);
    }
    // an alias reads what its target reads
    for a in &m.aliases {
        if let AliasTarget::Var { var, .. } = a.target
            && reads.get(&Slot::Var(var)).copied().unwrap_or(false)
        {
            reads.insert(Slot::Var(a.var), true);
        }
    }
    let reads_expr = |e: &Expr| depends(e, &reads);
    m.zero_crossings.iter().any(|z| reads_expr(&z.expr))
        || m.modes.iter().any(|md| reads_expr(&md.relation))
        || m.whens.iter().any(|w| w.assign.iter().any(|(_, e)| reads_expr(e)))
}

/// The structure of `∂[x'; g]/∂y` from the prepared model: which entries
/// of y each state derivative and each residual depends on, through the
/// explicit assignments. Structural (an entry is kept even where its value
/// happens to be zero), so it holds at every point and in every mode.
pub fn structural_pattern(m: &PreparedModel) -> SparsityPattern {
    let n_x = m.states.len();
    let n = n_x + m.algebraics.len();
    let mut y_index: HashMap<Slot, usize> = HashMap::new();
    for (i, v) in m.states.iter().enumerate() {
        y_index.insert(Slot::Var(*v), i);
    }
    for (k, s) in m.algebraics.iter().enumerate() {
        y_index.insert(*s, n_x + k);
    }
    let mut deps: HashMap<Slot, BTreeSet<usize>> = HashMap::new();
    fn expr_deps(
        e: &Expr,
        y_index: &HashMap<Slot, usize>,
        deps: &HashMap<Slot, BTreeSet<usize>>,
        out: &mut BTreeSet<usize>,
    ) {
        e.walk(&mut |x| {
            let s = match x {
                Expr::Var(v) | Expr::Pre(v) => Slot::Var(*v),
                Expr::Der(v) => Slot::Der(*v),
                _ => return,
            };
            if let Some(&i) = y_index.get(&s) {
                out.insert(i);
            } else if let Some(d) = deps.get(&s) {
                out.extend(d.iter().copied());
            }
        });
    }
    for a in &m.assignments {
        let mut set = BTreeSet::new();
        expr_deps(&a.expr, &y_index, &deps, &mut set);
        deps.insert(a.target, set);
    }
    // rows: x'_i, then g_k
    let mut rows: Vec<BTreeSet<usize>> = Vec::with_capacity(n);
    for v in &m.states {
        let s = Slot::Der(*v);
        let mut set = BTreeSet::new();
        if let Some(&i) = y_index.get(&s) {
            set.insert(i);
        } else if let Some(d) = deps.get(&s) {
            set.extend(d.iter().copied());
        }
        rows.push(set);
    }
    for r in &m.residuals {
        let mut set = BTreeSet::new();
        expr_deps(&r.expr, &y_index, &deps, &mut set);
        rows.push(set);
    }
    pattern_from_rows(n, &rows)
}

/// A column-compressed pattern from each row's column set.
pub fn pattern_from_rows(n: usize, rows: &[BTreeSet<usize>]) -> SparsityPattern {
    let mut cols: Vec<Vec<usize>> = vec![vec![]; n];
    for (i, r) in rows.iter().enumerate() {
        for &j in r {
            cols[j].push(i);
        }
    }
    let mut col_ptr = vec![0];
    let mut row_idx = vec![];
    for c in cols {
        row_idx.extend(c);
        col_ptr.push(row_idx.len());
    }
    SparsityPattern { n, col_ptr, row_idx }
}

fn var_sources(m: &PreparedModel) -> Vec<VarSource> {
    let flat = &m.flat;
    let n_x = m.states.len();
    let mut direct: HashMap<VarId, VarSource> = HashMap::new();
    for (i, v) in m.states.iter().enumerate() {
        direct.insert(*v, VarSource::Y(i));
    }
    for (k, s) in m.algebraics.iter().enumerate() {
        if let Slot::Var(v) = s {
            direct.insert(*v, VarSource::Y(n_x + k));
        }
    }
    for (k, v) in m.discretes.iter().enumerate() {
        direct.insert(*v, VarSource::D(k));
    }
    for (k, v) in m.inputs.iter().enumerate() {
        direct.insert(*v, VarSource::U(k));
    }
    let alias: HashMap<VarId, AliasTarget> = m.aliases.iter().map(|a| (a.var, a.target)).collect();
    (0..flat.vars.len())
        .map(|i| {
            let mut v = VarId(i as u32);
            let mut neg = false;
            for _ in 0..64 {
                if let Some(s) = direct.get(&v) {
                    return match (*s, neg) {
                        (VarSource::Y(k), true) => VarSource::NegY(k),
                        (VarSource::D(k), true) => VarSource::NegD(k),
                        (VarSource::U(_), true) => VarSource::Computed,
                        (s, _) => s,
                    };
                }
                match alias.get(&v) {
                    Some(AliasTarget::Const(c)) => {
                        return VarSource::Const(if neg { -c } else { *c });
                    }
                    Some(AliasTarget::Var { var, negated }) => {
                        v = *var;
                        neg ^= negated;
                    }
                    None => return VarSource::Computed,
                }
            }
            VarSource::Computed
        })
        .collect()
}

/// The chain of assignments that computes `v` alone (`None` when it reads
/// something the interpreter cannot evaluate, such as a table).
pub fn input_chain(m: &PreparedModel, v: VarId) -> Option<InputChain> {
    let n_x = m.states.len();
    let alias: HashMap<VarId, AliasTarget> = m.aliases.iter().map(|a| (a.var, a.target)).collect();
    let (mut var, mut sign) = (v, 1.0);
    for _ in 0..64 {
        match alias.get(&var) {
            Some(AliasTarget::Var { var: w, negated }) => {
                var = *w;
                if *negated {
                    sign = -sign;
                }
            }
            Some(AliasTarget::Const(_)) => return None,
            None => break,
        }
    }
    let mut y_index: HashMap<Slot, usize> = HashMap::new();
    for (i, s) in m.states.iter().enumerate() {
        y_index.insert(Slot::Var(*s), i);
    }
    for (k, s) in m.algebraics.iter().enumerate() {
        y_index.insert(*s, n_x + k);
    }
    let d_index: HashMap<VarId, usize> =
        m.discretes.iter().enumerate().map(|(k, v)| (*v, k)).collect();
    let u_index: HashMap<VarId, usize> =
        m.inputs.iter().enumerate().map(|(k, v)| (*v, k)).collect();
    let assigned: HashMap<Slot, usize> =
        m.assignments.iter().enumerate().map(|(k, a)| (a.target, k)).collect();
    let mut chain = InputChain {
        result: (var.0 as usize, sign),
        steps: vec![],
        from_y: vec![],
        from_d: vec![],
        from_u: vec![],
    };
    let mut needed: BTreeSet<usize> = BTreeSet::new();
    let mut seen: BTreeSet<Slot> = BTreeSet::new();
    let mut todo = vec![Slot::Var(var)];
    while let Some(slot) = todo.pop() {
        if !seen.insert(slot) {
            continue;
        }
        let (Slot::Var(w) | Slot::Der(w)) = slot;
        if let Some(&i) = y_index.get(&slot) {
            chain.from_y.push((w.0 as usize, matches!(slot, Slot::Der(_)), i));
        } else if let (Slot::Var(_), Some(&k)) = (slot, d_index.get(&w)) {
            chain.from_d.push((w.0 as usize, k));
        } else if let (Slot::Var(_), Some(&k)) = (slot, u_index.get(&w)) {
            chain.from_u.push((w.0 as usize, k));
        } else if let Some(&k) = assigned.get(&slot) {
            needed.insert(k);
            let mut bad = false;
            m.assignments[k].expr.walk(&mut |x| match x {
                Expr::Var(r) | Expr::Pre(r) => todo.push(Slot::Var(*r)),
                Expr::Der(r) => todo.push(Slot::Der(*r)),
                Expr::Table { .. } | Expr::Name(_) => bad = true,
                _ => {}
            });
            if bad {
                return None;
            }
        } else {
            return None;
        }
    }
    for k in needed {
        let a = &m.assignments[k];
        let (Slot::Var(w) | Slot::Der(w)) = a.target;
        chain.steps.push((w.0 as usize, matches!(a.target, Slot::Der(_)), a.expr.clone()));
    }
    Some(chain)
}

impl InputChain {
    /// The input's value at `t`: `yv[k]` holds the entry of y read by
    /// `from_y[k]`; `vals` and `ders` are scratch of one value per flat
    /// variable.
    #[allow(clippy::too_many_arguments)]
    pub fn eval(
        &self,
        t: f64,
        yv: &[f64],
        d: &[f64],
        u: &[f64],
        params: &[f64],
        vals: &mut [f64],
        ders: &mut [f64],
    ) -> f64 {
        for ((var, der, _), y) in self.from_y.iter().zip(yv) {
            if *der {
                ders[*var] = *y;
            } else {
                vals[*var] = *y;
            }
        }
        for (var, i) in &self.from_d {
            vals[*var] = d[*i];
        }
        for (var, i) in &self.from_u {
            vals[*var] = u[*i];
        }
        for (var, der, e) in &self.steps {
            let x = lsim_ir::eval::eval(e, &ChainEnv { t, vals, ders, params });
            if *der {
                ders[*var] = x;
            } else {
                vals[*var] = x;
            }
        }
        self.result.1 * vals[self.result.0]
    }
}

/// Evaluates [`InputChain`]s: values of the flat variables (and their
/// derivatives) a chain reads or computes.
pub(crate) struct ChainEnv<'a> {
    pub t: f64,
    pub vals: &'a [f64],
    pub ders: &'a [f64],
    pub params: &'a [f64],
}

impl Env for ChainEnv<'_> {
    fn time(&self) -> f64 {
        self.t
    }
    fn var(&self, v: VarId) -> f64 {
        self.vals[v.0 as usize]
    }
    fn der(&self, v: VarId) -> f64 {
        self.ders[v.0 as usize]
    }
    fn param(&self, p: ParamId) -> f64 {
        self.params[p.0 as usize]
    }
}

fn energy_info(m: &PreparedModel) -> EnergyInfo {
    let flat = &m.flat;
    let mut order: Vec<lsim_ir::InstanceId> = vec![];
    let mut power: HashMap<lsim_ir::InstanceId, Expr> = HashMap::new();
    for pp in &flat.port_powers {
        match power.remove(&pp.instance) {
            Some(e) => {
                power.insert(pp.instance, e + pp.power.clone());
            }
            None => {
                order.push(pp.instance);
                power.insert(pp.instance, pp.power.clone());
            }
        }
    }
    let decl: HashMap<lsim_ir::InstanceId, &lsim_ir::InstanceEnergy> =
        flat.energy.iter().map(|e| (e.instance, e)).collect();
    EnergyInfo {
        parts: order
            .into_iter()
            .map(|id| {
                let e = decl.get(&id);
                EnergyPart {
                    path: flat.instance(id).path.clone(),
                    name: part_name(flat, id),
                    power: power[&id].clone(),
                    loss: e.and_then(|e| e.loss.clone()),
                    stored: e.and_then(|e| e.stored.clone()),
                }
            })
            .collect(),
    }
}

/// `e` with the flat system's names for its variables and parameters, in
/// the text format's syntax (`x * x + y * y`).
fn named(flat: &lsim_ir::FlatSystem, e: &Expr) -> String {
    let name = |v: VarId| flat.vars.get(v.0 as usize).map(|x| Expr::Name(x.name.clone()));
    e.clone()
        .rewrite(&mut |x| match x {
            Expr::Var(v) => name(v).unwrap_or(x),
            Expr::Der(v) => match name(v) {
                Some(n) => Expr::Call(lsim_ir::Builtin::Der, vec![n]),
                None => x,
            },
            Expr::Pre(v) => match name(v) {
                Some(n) => Expr::Call(lsim_ir::Builtin::Pre, vec![n]),
                None => x,
            },
            Expr::Param(q) => {
                flat.params.get(q.0 as usize).map_or(x, |p| Expr::Name(p.name.clone()))
            }
            other => other,
        })
        .to_string()
}

/// `'Label'` for a diagram part, `'Label' (path.inside)` for a part inside
/// one, else `'path'`.
fn part_name(flat: &lsim_ir::FlatSystem, id: lsim_ir::InstanceId) -> String {
    let inst = flat.instance(id);
    if inst.label.is_some() {
        return flat.instance_name(id);
    }
    let top = flat.top_part(id);
    if top != id && flat.instance(top).label.is_some() {
        let tp = &flat.instance(top).path;
        let rest = inst.path.strip_prefix(tp).unwrap_or(&inst.path).trim_start_matches('.');
        return format!("{} ({rest})", flat.instance_name(top));
    }
    flat.instance_name(id)
}

/// Evaluates flat-scope expressions from the channel values, with the
/// model's tables as its compiled code interpolates them.
/// The table reads of `m`'s equations at an argument that moves with the
/// states: one that reads a variable other than a discrete one, or a
/// derivative (a read along time alone is a time table, whose breakpoints
/// the run stops at). A held read is told by its own read; the other reads
/// its cell's function makes of the same table are left out.
fn state_reads(m: &PreparedModel) -> Vec<StateRead> {
    let discrete: std::collections::HashSet<VarId> = m.discretes.iter().copied().collect();
    let mut out: Vec<StateRead> = vec![];
    let moving = |a: &Expr| {
        let mut any = false;
        a.walk(&mut |e| match e {
            Expr::Var(v) if !discrete.contains(v) => any = true,
            Expr::Der(_) => any = true,
            _ => {}
        });
        any
    };
    let mut visit = |e: &Expr| {
        e.walk(&mut |node| {
            let Expr::Table { table, args, order } = node else { return };
            let Some(ft) = m.flat.tables.get(*table as usize) else { return };
            if args.len() != ft.data.dims() || !args.iter().any(&moving) {
                return;
            }
            let held = m.held.iter().position(|h| &h.read == node);
            if held.is_none()
                && m.held.iter().any(|h| {
                    matches!(&h.read, Expr::Table { table: t, order: o, .. }
                        if t == table && o == order)
                })
            {
                return;
            }
            if out.iter().any(|r| {
                r.table == *table && r.order == padded(order, args.len()) && &r.args == args
            }) {
                return;
            }
            let smooth: Vec<(u32, u32)> = (0..args.len())
                .map(|j| {
                    let a = lsim_ir::interp::data_smoothness(&ft.data, j);
                    (a.inside, a.edges)
                })
                .collect();
            out.push(StateRead {
                table: *table,
                order: padded(order, args.len()),
                args: args.clone(),
                label: ft.name.clone(),
                smooth,
                held,
            });
        });
    };
    for a in &m.assignments {
        visit(&a.expr);
    }
    for r in &m.residuals {
        visit(&r.expr);
    }
    out
}

pub(crate) struct ChannelEnv<'a> {
    pub t: f64,
    pub vars: &'a [f64],
    pub params: &'a [f64],
    pub model: &'a dyn ModelFunctions,
}

impl Env for ChannelEnv<'_> {
    fn time(&self) -> f64 {
        self.t
    }
    fn var(&self, v: VarId) -> f64 {
        self.vars[v.0 as usize]
    }
    fn der(&self, _: VarId) -> f64 {
        f64::NAN
    }
    fn param(&self, p: ParamId) -> f64 {
        self.params[p.0 as usize]
    }
    fn table(&self, k: u32, order: &[u8], args: &[f64]) -> f64 {
        table_at(self.model, k, order, args).map_or(f64::NAN, |(v, _)| v)
    }
}

pub(crate) use lsim_ir::interval::table_at;

/// A table read's `order` with one entry per argument (a value read's is
/// empty in the expressions).
pub(crate) fn padded(order: &[u8], n: usize) -> Vec<u8> {
    (0..n.max(order.len())).map(|k| order.get(k).copied().unwrap_or(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsim_ir::expr::BinaryOp;

    fn bin(op: BinaryOp, a: Expr, b: Expr) -> Expr {
        Expr::Binary(op, Box::new(a), Box::new(b))
    }

    #[test]
    fn a_crossing_affine_in_time_becomes_a_time_event() {
        let discrete: std::collections::HashSet<VarId> = [VarId(1)].into_iter().collect();
        let p = || Expr::Param(ParamId(0));
        let env = lsim_ir::eval::SliceEnv { t: 0.0, vars: &[0.0, 2.5], ders: &[], params: &[4.0] };
        let at = |f: Expr| {
            time_crossing(&f, &discrete).map(|c| (lsim_ir::eval::eval(&c.at, &env), c.rising))
        };
        // time - t1: exactly t1, rising
        assert_eq!(at(bin(BinaryOp::Sub, Expr::Time, p())), Some((4.0, true)));
        // t1 - time: falling
        assert_eq!(at(bin(BinaryOp::Sub, p(), Expr::Time)), Some((4.0, false)));
        // 2 time - t1, and time - (a discrete + t1)
        assert_eq!(
            at(bin(BinaryOp::Sub, bin(BinaryOp::Mul, Expr::Const(2.0), Expr::Time), p())),
            Some((2.0, true))
        );
        assert_eq!(
            at(bin(BinaryOp::Sub, Expr::Time, bin(BinaryOp::Add, Expr::Var(VarId(1)), p()))),
            Some((6.5, true))
        );
        // a continuous variable, or time inside a function: root finding
        assert_eq!(at(bin(BinaryOp::Sub, Expr::Time, Expr::Var(VarId(0)))), None);
        assert_eq!(at(Expr::Call(lsim_ir::Builtin::Sin, vec![Expr::Time])), None);
        // no time at all
        assert_eq!(at(p()), None);
    }
}
