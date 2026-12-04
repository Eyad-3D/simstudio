//! # lsim-lap: a lap's speed profile from the engine's own car
//!
//! A lap case (the Race Track) is quasi-steady: the speed the car can drive
//! at each point of the track, from today's method (backend
//! `solver/lapsim.py`, re-derived from Heilmeier et al., EVER 2019, and the
//! point-mass lap simulators such as OpenLAP): each point's cornering speed,
//! a forward pass at full acceleration and a backward pass at full braking,
//! the speed the lower of the two. What the car can do at a point comes
//! from the engine's own model of it, not from a second copy: the case's
//! lap model (fast mode's inverse model with the lap variants of the Race
//! Track, the Vehicle and its wheels: the curvature and grade, the lateral
//! load transfer, the friction ellipse) solved at one instant at a time
//! ([`lsim_fast::PointSolver`]), its states held at the lap's start. At a
//! speed v and an acceleration a, on curvature κ and slope θ, every limit of
//! the model (each wheel's grip, the Driver's pedal from full brake to full
//! throttle, each E-Motor's supply) is inside its band or not, so:
//!
//! * the **cornering speed** is the highest v at which, at a = 0, every
//!   wheel's force is inside its grip (the corner's share of it);
//! * the **most acceleration** at v is the highest a at which no wheel
//!   pushes past its grip, the pedal is at most full throttle and no
//!   E-Motor draws more than its supply gives;
//! * the **most deceleration** is the lowest a at which no wheel brakes
//!   past its grip and the pedal is at least full brake: the brakes act as
//!   the car's are set (their Max Torque, front and rear), so the first
//!   axle to reach its grip sets it, and the profile says which;
//! * a point the model has no answer at (a solve that fails) is a point
//!   the car cannot reach, never a value: the lap is held below the highest
//!   speed at which the model solves on the level (the motors' top speed in
//!   their gear), and that limit is named so.
//!
//! What held the car back on each stretch is today's code ([`Code`]) with
//! the cause in finer words ([`Cause`]): which axle's grip or the brakes'
//! torque when braking, which wheel when driving, and for an E-Motor held by
//! its supply, the battery's power cap (its Output Power Limit less its
//! margin) or which part of its window (its maximum-power point, its
//! current or voltage limits, its minimum SOC: [`battery_cause`]).

use lsim_engine::Model;
use lsim_engine::lsim_lib::blocks::motor::{SPEED_BACK_ON, SPEED_FADE};
use lsim_fast::{PointMark, PointSolver};
use std::collections::HashMap;

/// a speed this close below a point's cornering speed counts as limited by
/// it (today's AT_APEX)
const AT_APEX: f64 = 0.005;
/// the highest speed looked at, m/s (today's envelope's)
const V_MAX: f64 = 150.0;
/// the share below their top speed over which the E-Motors' torque fades
/// out (MOD-18): a car the motors hold at full load there is at its top
/// speed in its gear
const TOP_FADE: f64 = 0.02;
/// how far below its maximum speed a running motor is asked whether it
/// would be off at this point too (recuperating, its wheels' slip is at most
/// their μ over their slip stiffness)
const LATCH_TRY: f64 = 0.3;
/// the times the backward pass is made again freely where the latches a
/// braking stretch starts with changed an answer; from then on a motor that
/// was off there stays off
const LATCH_PASSES: usize = 2;
/// how close to its speed at the level's top speed a motor counts as at it
const AT_TOP: f64 = 1e-3;
/// the share of its grip a tyre has left for the motors to be a corner's
/// limit (at a limit of the tyres' it has none)
const GRIP_LEFT: f64 = 0.01;
/// accelerations searched, m/s²
const A_MAX: f64 = 60.0;
/// how close a root is found: speed, m/s; acceleration, m/s²
const V_TOL: f64 = 1e-6;
const A_TOL: f64 = 1e-6;
const MAX_ROOT: usize = 60;
/// the slowest speed the car is solved at, m/s: at rest the model has no
/// answer (the stage 2 spike solved every point at 0.5 m/s, and the solve
/// at 0 m/s and 0 m/s² fails), and below it the forces barely change (the
/// recuperation's fade below 3 m/s the most)
const V_MIN: f64 = 0.5;
/// the energy pass's longest step, s: the books are integrated by
/// Simpson's rule over each step, and across the kinks inside a step (a
/// clamp, a magnitude) that costs accuracy (the FS autocross closed to
/// 5.2e-6 with the track's points as steps, 4.6e-7 at 0.05 s, 6.4e-10 at
/// 0.01 s, 5.0e-9 at 0.002 s, where round-off adds up); the states do not
/// move by it (the battery's energy the same to the digits shown)
pub const BOOKS_STEP: f64 = 0.01;
/// the times a lap's profile is solved again where its energy pass could not
/// follow it (drive_resolving)
pub const RESOLVES: usize = 3;
/// the share of a battery's charge each time again holds it lower for the
/// rest of the lap (drive_resolving): 0.5 % moves the FS car's 1.2 ohm test
/// pack's maximum-power point down by about 0.2 %
const RESOLVE_SOC: f64 = 5e-3;
/// a battery that starts a lap full is held this share of its charge below
/// full for the lap's profile, where it is once the lap's first acceleration
/// has drawn on it (80 kW for 1 s draws 0.3 % of the FS car's 14 A·h): at
/// exactly full it takes no charge back, so the profile would brake the whole
/// lap without regeneration while its energy pass regenerates from the first
/// braking on, on the driven axle alone, past that axle's grip (the FS car's
/// rear tyres by 2.6 %); 0.1 % moves its open-circuit voltage by 0.2 V
const FULL_SHARE: f64 = 1e-3;
/// a stretch of full acceleration takes the mean of the limits at its two
/// ends (Heun's method), but where the motors at full load or the battery's
/// window hold the car at either end, the lesser of the two: the energy pass drives the
/// stretch at that constant acceleration, which with the mean runs past a
/// limit falling along the stretch near its end, and past those two the
/// model has no answer (a motor past its full-load torque reads its loss
/// table past an axis set to Error; a battery past its maximum-power point
/// has no current), where past a tyre's grip or the power cap it is flagged.
/// (The lesser of the two everywhere made the FS autocross 1.1 % slower.)
///
/// a stretch the motors at full load or the battery's window hold is driven
/// in this many steps, each at the lesser of its ends' limits, and its energy
/// pass follows them (their error a quarter of one step's)
const SUB_STEPS: usize = 4;
/// a speed this close below a point's cornering speed is held there by the
/// forward pass (a = 0): the grip left to speed up is about √(2 × this) of
/// the tyres', 0.3 m/s² on the FS car, for one stretch at most
const APEX_HELD: f64 = 1e-4;
/// the first step a search's bracket widens by from its guess, m/s²
const A_STEP: f64 = 0.5;

/// What held the car back on a stretch: today's codes (lapsim.LIMITS
/// position + 1) and the motors' top speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Code {
    /// the tyres' lateral grip in a corner
    Corner = 1,
    /// the driven tyres' grip
    Traction = 2,
    /// the motors at full load
    Motor = 3,
    /// a battery's window
    Battery = 4,
    /// a battery's Output Power Limit
    Cap = 5,
    /// braking for what comes
    Braking = 6,
    /// the driver lifts and coasts
    Coast = 7,
    /// the motors' top speed in their gear (the model has no answer above it)
    TopSpeed = 8,
}

/// The cause in finer words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Cause {
    /// nothing more to say
    None = 0,
    /// a front wheel's grip
    FrontAxle = 1,
    /// a rear wheel's grip
    RearAxle = 2,
    /// the brakes at full command (their Max Torque)
    Brakes = 3,
    /// a battery's maximum-power point
    MaxPower = 4,
    /// a battery's current or voltage limits (its cells', or its pack's,
    /// with the derating band)
    CurrentLimit = 5,
    /// a battery near its minimum SOC
    SocFloor = 6,
    /// a battery's Output Power Limit less its margin
    PowerCap = 7,
}

/// The parts of the lap model the solver reads, by instance name.
#[derive(Clone, Debug, Default)]
pub struct Parts {
    /// the Race Track (its `kappa_now`, `grade_now`)
    pub track: String,
    /// the Driver (its pedal `cmd`)
    pub driver: String,
    /// each wheel on the Vehicle, and whether it is on the front axle
    pub wheels: Vec<(String, bool)>,
    /// the E-Motors
    pub motors: Vec<String>,
    /// the batteries
    pub batteries: Vec<String>,
}

/// The track, a point every `ds` m from 0 to its length.
#[derive(Clone, Debug, Default)]
pub struct Track {
    /// curvature at each point, 1/m (+ left)
    pub kappa: Vec<f64>,
    /// sine of the slope angle at each point (+ uphill)
    pub sin_t: Vec<f64>,
    /// point spacing, m
    pub ds: f64,
    /// a closed circuit (the lap ends where the next begins)
    pub closed: bool,
}

/// One lap's settings.
#[derive(Clone, Debug, Default)]
pub struct LapOptions {
    /// the speed the lap starts from, m/s (no faster than its first point allows)
    pub v_start: f64,
    /// the share of each stretch of acceleration before braking driven as
    /// lift-and-coast (0-1)
    pub coast: f64,
    /// a lap follows this one, driven on from its end
    pub more: bool,
    /// the lap ends at a standstill (the endurance's driver change)
    pub stop: bool,
    /// the batteries are held this share of their charge lower for the
    /// profile (0: as they are; drive_resolving's, where the car could not
    /// follow the profile at their limit)
    pub soc_drop: f64,
    /// each battery's charge at each of the track's points, in `Parts`'
    /// order (drive_resolving's, as the lap's energy pass found it); empty:
    /// held at the lap's start
    pub charge: Vec<Vec<f64>>,
}

/// One lap's speed profile.
#[derive(Clone, Debug, Default)]
pub struct Profile {
    /// speed at each point, m/s
    pub v: Vec<f64>,
    /// time from the lap's start at each point, s
    pub t: Vec<f64>,
    /// what held the car back on each stretch (point i to i + 1)
    pub code: Vec<Code>,
    /// in finer words
    pub cause: Vec<Cause>,
    /// each point's cornering speed, m/s (inf on a straight)
    pub apex: Vec<f64>,
    /// the highest speed the model solves at on the level, m/s
    pub v_cap: f64,
    /// the point solver's work
    pub stats: lsim_fast::PointStats,
    /// the speed for the energy pass: each point's and, on a stretch the
    /// motors at full load or the battery's window hold, its sub-steps'
    /// (SUB_STEPS), as (time, speed); empty: the points'
    pub fine: Vec<(f64, f64)>,
}

/// Why a lap could not be solved.
#[derive(Clone, Debug, PartialEq)]
pub enum LapError {
    /// the model could not be started or read
    Model(String),
    /// the car stops on the track, at this distance, m
    Stops(f64),
    /// the energy pass stopped at this time from the lap's start, s, and why
    PassStopped(f64, String),
}

impl std::fmt::Display for LapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LapError::Model(m) => write!(f, "{m}"),
            LapError::Stops(s) => write!(
                f,
                "the car cannot drive the lap: it stops {s:.0} m into it (its motors do not \
                 overcome the road load there)"
            ),
            LapError::PassStopped(_, m) => write!(f, "the lap's energy pass: {m}"),
        }
    }
}

/// A limit site's role.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Site {
    Pedal,
    Supply,
    Wheel(bool),
    Other,
}

/// A battery's window, by index into the variables and parameters.
struct Window {
    p_deliver: usize,
    i_mpp: usize,
    i_dis_lim: usize,
    i_floor: usize,
    p_cap: usize,
}

/// Which part of a battery's window holds it: its Output Power Limit (the
/// window at its cap, less its margin), else whichever of its currents is
/// the least (the maximum-power point's, its current or voltage limits', the
/// one its minimum SOC allows). `vars` the model's variables, `params` its
/// parameters.
fn battery_cause(w: &Window, vars: &[f64], params: &[f64]) -> Cause {
    let cap = params[w.p_cap];
    if cap.is_finite() && cap < 1e29 && vars[w.p_deliver] >= cap * (1.0 - 1e-9) {
        return Cause::PowerCap;
    }
    let (mpp, lim, floor) = (vars[w.i_mpp], vars[w.i_dis_lim], vars[w.i_floor]);
    if floor < mpp && floor < lim {
        Cause::SocFloor
    } else if lim < mpp {
        Cause::CurrentLimit
    } else {
        Cause::MaxPower
    }
}

/// The car at one instant at a time.
struct Car<'a> {
    s: PointSolver<'a>,
    pedal: usize,
    /// each wheel's share of its grip its corner leaves (its `left`)
    lefts: Vec<usize>,
    sites: Vec<Site>,
    windows: Vec<Window>,
    /// each E-Motor's speed, and that speed where the model ends on the
    /// level (empty: it does not end)
    motors: Vec<usize>,
    w_top: Vec<f64>,
    /// each E-Motor's latch past its maximum speed (`over`), its speed's
    /// magnitude and its maximum speed
    latches: Vec<(usize, usize, usize)>,
    /// what came before: each motor's latch at the point looked at, and
    /// whether an answer was decided by it
    over: Vec<bool>,
    asked: bool,
    /// whether the last point asked had no answer
    unanswered: bool,
    /// each site's value and bounds at the last solved point
    x: Vec<[f64; 3]>,
    apex: HashMap<(u64, u64), f64>,
    /// the cornering speeds that are the motors' top speed on their
    /// curvature, not the tyres' grip
    apex_top: HashMap<(u64, u64), bool>,
    v_cap: f64,
    /// the last answers of the searches: where the next one starts
    /// (acceleration, deceleration, coasting), m/s²
    guess: [f64; 3],
    /// each battery's charge at the track's points, with its state's place
    /// (empty: held where it is), less what it is held lower by
    charge: Vec<(usize, Vec<f64>)>,
    soc_drop: f64,
}

/// The lap model's prescribed inputs at a point: the speed and its slope
/// (the acceleration), the Race Track's curvature and its grade (from the
/// slope's sine), each with a slope of 0.
pub fn prescribed(v: f64, a: f64, kappa: f64, sin_t: f64) -> [(f64, f64); 3] {
    [(v, a), (kappa, 0.0), (sin_t / (1.0 - sin_t * sin_t).max(1e-12).sqrt(), 0.0)]
}

/// The margin of a value inside its upper (`up`) or lower bound, as a share
/// of the band's or the value's size: ≥ 0 inside.
fn margin(x: [f64; 3], up: bool) -> f64 {
    let [v, lo, hi] = x;
    let scale = v.abs().max(lo.abs()).max(hi.abs()).max(1e-9);
    if up { (hi - v) / scale } else { (v - lo) / scale }
}

impl<'a> Car<'a> {
    fn new(
        model: &'a Model,
        params: &[f64],
        parts: &Parts,
        v0: f64,
        state: Option<&State>,
        soc_drop: f64,
    ) -> Result<Car<'a>, LapError> {
        let flat = &model.prepared.flat;
        let param = |name: String| {
            flat.find_param(&name)
                .map(|p| p.0 as usize)
                .ok_or_else(|| LapError::Model(format!("the lap model has no parameter '{name}'")))
        };
        let names = &model.info.var_names;
        let var = |name: String| {
            names
                .iter()
                .position(|n| *n == name)
                .ok_or_else(|| LapError::Model(format!("the lap model has no variable '{name}'")))
        };
        let pedal = var(format!("{}.cmd", parts.driver))?;
        let lefts =
            parts.wheels.iter().map(|(w, _)| var(format!("{w}.left"))).collect::<Result<_, _>>()?;
        let sites = model
            .limits
            .iter()
            .map(|l| {
                if l.part == parts.driver {
                    Site::Pedal
                } else if parts.motors.contains(&l.part) {
                    Site::Supply
                } else if let Some((_, front)) = parts.wheels.iter().find(|(w, _)| *w == l.part) {
                    Site::Wheel(*front)
                } else {
                    Site::Other
                }
            })
            .collect();
        let mut windows = vec![];
        for b in &parts.batteries {
            windows.push(Window {
                p_deliver: var(format!("{b}.p_deliver"))?,
                i_mpp: var(format!("{b}.i_mpp"))?,
                i_dis_lim: var(format!("{b}.i_dis_lim"))?,
                i_floor: var(format!("{b}.i_floor"))?,
                p_cap: param(format!("{b}.p_cap"))?,
            });
        }
        let latches: Vec<(usize, usize, usize)> = parts
            .motors
            .iter()
            .filter_map(|m| {
                let over = format!("{m}.over");
                let d = model.prepared.discretes.iter().position(|d| flat.var(*d).name == over)?;
                Some((d, var(format!("{m}.wa")).ok()?, param(format!("{m}.w_max")).ok()?))
            })
            .collect();
        let mut over = vec![false; latches.len()];
        // a lap that goes on from another keeps its states and discrete
        // values, not its iteration variables: the points do not depend on
        // where that run's equations were solved last
        let v0 = if state.is_some() { 0.0 } else { v0 };
        let mut s = model
            .point_solver(params, &prescribed(v0, 0.0, 0.0, 0.0))
            .map_err(|e| LapError::Model(format!("the lap model could not be started: {e}")))?;
        if let Some(st) = state {
            st.y.iter().enumerate().for_each(|(i, x)| s.hold_state(i, *x));
            st.d.iter().enumerate().for_each(|(i, x)| s.set_discrete(i, *x));
        }
        // (a motor that is over is the history's)
        for (k, &(d, ..)) in latches.iter().enumerate() {
            if s.d()[d] > 0.5 {
                over[k] = true;
                s.set_discrete(d, 0.0);
            }
        }
        // a battery that starts the lap full is held just below full
        // (FULL_SHARE), and each one `soc_drop` lower where asked
        for b in &parts.batteries {
            let soc = format!("{b}.soc");
            if let Some(i) = model.info.y_names.iter().position(|n| *n == soc) {
                let x = s.y()[i];
                let held = (x - soc_drop.max(0.0)).clamp(0.0, 1.0 - FULL_SHARE);
                if held < x {
                    s.hold_state(i, held);
                }
            }
        }
        // a battery gives a power at two currents: the one under its
        // maximum-power point is the answer, the one past it none
        for (b, w) in parts.batteries.iter().zip(&windows) {
            s.keep_under(var(format!("{b}.i"))?, w.i_mpp);
        }
        let mut car = Car {
            s,
            pedal,
            lefts,
            sites,
            windows,
            motors: parts.motors.iter().filter_map(|m| var(format!("{m}.w")).ok()).collect(),
            w_top: vec![],
            latches,
            over,
            asked: false,
            unanswered: false,
            x: vec![[0.0; 3]; model.limits.len()],
            apex: HashMap::new(),
            apex_top: HashMap::new(),
            v_cap: V_MAX,
            guess: [0.0; 3],
            charge: vec![],
            soc_drop: soc_drop.max(0.0),
        };
        car.v_cap = car.top_speed();
        Ok(car)
    }

    /// Holds each battery at its charge at track point `x` (between two
    /// points, linearly), where the lap has them.
    fn hold(&mut self, x: f64) {
        for (i, c) in &self.charge {
            let k = (x.max(0.0) as usize).min(c.len() - 1);
            let f = (x - k as f64).clamp(0.0, 1.0);
            let soc = c[k] + f * (c[(k + 1).min(c.len() - 1)] - c[k]) - self.soc_drop;
            self.s.hold_state(*i, soc.clamp(0.0, 1.0 - FULL_SHARE));
        }
    }

    /// The car at speed `v` and acceleration `a` on curvature `kappa` and
    /// slope `sin_t`; None where the model has no answer. Its variables are
    /// the solver's last ones; no limit is read.
    fn at(&mut self, v: f64, a: f64, kappa: f64, sin_t: f64) -> Option<()> {
        self.limits_at(v, a, kappa, sin_t, |_| false)
    }

    /// [`Self::at`], with the `wanted` limits' `[value, lo, hi]` in `x` (the
    /// others keep an earlier point's: they are dear, a motor's supply reads
    /// its loss map, and each search decides by its own).
    fn limits_at(
        &mut self,
        v: f64,
        a: f64,
        kappa: f64,
        sin_t: f64,
        wanted: impl Fn(Site) -> bool,
    ) -> Option<()> {
        let at = prescribed(v.max(V_MIN), a, kappa, sin_t);
        self.unanswered = true;
        self.s.solve(&at).ok()?;
        self.s.vars();
        let (_, mark) = self.settle(&at)?;
        self.unanswered = false;
        let (sites, x) = (&self.sites, &mut self.x);
        self.s.sites_into(x, &mut |k| wanted(sites[k]));
        if let Some(mark) = mark {
            self.s.restore(mark);
        }
        Some(())
    }

    /// Settles the motors' latches at a solved point, which the point
    /// solver (it runs no events) leaves off: each `over` as the E-Motor's
    /// two thresholds set it. A motor that runs past the upper one (the top
    /// of its fade, SPEED_FADE above its maximum speed) is off, and one that
    /// is off below the lower one (SPEED_BACK_ON under it) runs. Recuperating, both can hold at one
    /// speed (running, the wheel's slip takes the motor back under its
    /// maximum; off, the rotor's inertia pushes the wheel on): what came
    /// before decides (`Self::over`, set by the passes), also where the off
    /// answer is above the upper threshold. So a motor that was not over and
    /// is not past runs, whatever the off answer is: it is not solved, and
    /// the point says only that what came before could decide it
    /// (`Self::asked`). Returns whether other answers were solved (the limits
    /// are then read again), and where the solver stood before, if it moved:
    /// the next point starts there, so an answer does not depend on the
    /// points solved before it.
    fn settle(&mut self, at: &[(f64, f64); 3]) -> Option<(bool, Option<PointMark>)> {
        let mut first = None;
        let mut solved_again = false;
        for k in 0..self.latches.len() {
            let (d, wa, wm) = self.latches[k];
            let (upper, lower) = self.thresholds(wm);
            // (a trial put back leaves its own variables read)
            let vars = if solved_again { self.s.vars() } else { self.s.last_vars() };
            let (w, pedal) = (vars[wa], vars[self.pedal]);
            let past = w > upper;
            let near = w > self.s.params()[wm] * (1.0 - LATCH_TRY);
            if !(past || near && self.over[k]) {
                self.asked |= near && pedal < 0.0;
                continue;
            }
            solved_again = true;
            let mark = self.s.save();
            self.s.set_discrete(d, 1.0);
            let solved = self.s.solve(at).is_ok();
            let w_off = self.s.vars()[wa];
            if solved && !past && w_off >= lower {
                self.asked = true;
            }
            let off = past || (self.over[k] && w_off >= lower);
            if !solved || !off {
                self.s.restore(if past { first.take().unwrap_or(mark) } else { mark });
                if past {
                    return None;
                }
                continue;
            }
            first.get_or_insert(mark);
        }
        Some((solved_again, first))
    }

    /// The upper and lower threshold of a motor's latch, its maximum speed
    /// parameter `wm`.
    fn thresholds(&self, wm: usize) -> (f64, f64) {
        let w_max = self.s.params()[wm];
        (w_max * (1.0 + SPEED_FADE), w_max * (1.0 - SPEED_BACK_ON))
    }

    /// Each motor's latch after the car has come to speed `v` with
    /// acceleration `a` there, from `over` (the solver is left as it was).
    /// A motor well under its maximum speed that was not over is not asked.
    fn latched(&mut self, v: f64, a: f64, kappa: f64, sin_t: f64) -> Vec<bool> {
        let vars = self.s.last_vars();
        let near = self.latches.iter().zip(&self.over).any(|(&(_, wa, wm), over)| {
            *over || vars[wa] > self.s.params()[wm] * (1.0 - LATCH_TRY)
        });
        if !near {
            return self.over.clone();
        }
        let mark = self.s.save();
        let got = self.at(v, a, kappa, sin_t).is_some();
        let next = (0..self.latches.len())
            .map(|k| {
                let (_, wa, wm) = self.latches[k];
                let (upper, lower) = self.thresholds(wm);
                let w = self.s.last_vars()[wa];
                if !got { self.over[k] } else { w > upper || (self.over[k] && w >= lower) }
            })
            .collect();
        self.s.restore(mark);
        next
    }

    /// The smallest driving margin (no wheel pushing past its grip, the
    /// pedal at most full throttle, no motor past its supply) and its
    /// site; -1 where the model has no answer.
    fn drive(&mut self, v: f64, a: f64, kappa: f64, sin_t: f64) -> (f64, Option<usize>) {
        let drives = |s| matches!(s, Site::Pedal | Site::Supply | Site::Wheel(_));
        if self.limits_at(v, a, kappa, sin_t, drives).is_none() {
            return (-1.0, None);
        }
        let mut worst = (f64::INFINITY, None);
        for (k, site) in self.sites.iter().enumerate() {
            if drives(*site) {
                let m = margin(self.x[k], true);
                if m < worst.0 {
                    worst = (m, Some(k));
                }
            }
        }
        worst
    }

    /// The smallest braking margin (no wheel braking past its grip, the
    /// pedal at least full brake) and its site; -1 where the model has no
    /// answer.
    fn brake(&mut self, v: f64, a: f64, kappa: f64, sin_t: f64) -> (f64, Option<usize>) {
        let brakes = |s| matches!(s, Site::Pedal | Site::Wheel(_));
        if self.limits_at(v, a, kappa, sin_t, brakes).is_none() {
            return (-1.0, None);
        }
        let mut worst = (f64::INFINITY, None);
        for (k, site) in self.sites.iter().enumerate() {
            if brakes(*site) {
                let m = margin(self.x[k], false);
                if m < worst.0 {
                    worst = (m, Some(k));
                }
            }
        }
        worst
    }

    /// The highest speed at which the model solves on the level, at a = 0.
    fn top_speed(&mut self) -> f64 {
        if self.at(V_MAX, 0.0, 0.0, 0.0).is_some() {
            return V_MAX;
        }
        let (mut lo, mut hi) = (0.0, V_MAX);
        while hi - lo > V_TOL {
            let mid = 0.5 * (lo + hi);
            if self.at(mid, 0.0, 0.0, 0.0).is_some() {
                lo = mid;
                let vars = self.s.last_vars();
                self.w_top = self.motors.iter().map(|&i| vars[i]).collect();
            } else {
                hi = mid;
            }
        }
        lo
    }

    /// The highest steady speed on curvature `kappa`: every wheel's force
    /// inside its grip at a = 0 (inf on a straight).
    fn apex(&mut self, kappa: f64, sin_t: f64) -> f64 {
        if kappa.abs() < 1e-9 {
            return f64::INFINITY;
        }
        let key = (kappa.to_bits(), sin_t.to_bits());
        if let Some(v) = self.apex.get(&key) {
            return *v;
        }
        // every wheel's force inside its grip, and grip left in each one's
        // friction ellipse: a car with no drag and no rolling resistance
        // needs no force at a = 0, which a band of no width (no grip left,
        // the corner past its lateral grip) would hold
        let holds = |car: &mut Self, v: f64| -> bool {
            let grips = |s| matches!(s, Site::Wheel(_));
            if car.limits_at(v, 0.0, kappa, sin_t, grips).is_none() {
                return false;
            }
            let x = &car.x;
            let vars = car.s.last_vars();
            car.lefts.iter().all(|&i| vars[i] > 0.0)
                && car.sites.iter().enumerate().all(|(k, s)| {
                    !matches!(s, Site::Wheel(_))
                        || (margin(x[k], true) >= 0.0 && margin(x[k], false) >= 0.0)
                })
        };
        let cap = self.v_cap;
        let (v, top) = if holds(self, cap) {
            (f64::INFINITY, false)
        } else {
            let (mut lo, mut hi, mut top) = (0.0, cap, false);
            while hi - lo > V_TOL {
                let mid = 0.5 * (lo + hi);
                if holds(self, mid) {
                    lo = mid;
                    // (read from this solve: another would move the next
                    // one's start)
                    top = self.motors_at_top() && self.grip_left();
                } else {
                    hi = mid;
                }
            }
            (lo, top)
        };
        self.apex.insert(key, v);
        self.apex_top.insert(key, top);
        v
    }

    /// Whether a motor turns, at the last solved point, at the speed it has
    /// where the model ends on the level ([`Self::top_speed`]).
    fn motors_at_top(&self) -> bool {
        let vars = self.s.last_vars();
        self.motors.iter().zip(&self.w_top).any(|(&i, w)| vars[i] >= w * (1.0 - AT_TOP))
    }

    /// Whether every wheel has grip left, at the last solved point.
    fn grip_left(&self) -> bool {
        let x = &self.x;
        let vars = self.s.last_vars();
        self.lefts.iter().all(|&i| vars[i] > GRIP_LEFT)
            && self.sites.iter().enumerate().all(|(k, s)| {
                !matches!(s, Site::Wheel(_))
                    || (margin(x[k], true) > GRIP_LEFT && margin(x[k], false) > GRIP_LEFT)
            })
    }

    /// Whether the cornering speed on curvature `kappa` and slope `sin_t`
    /// ([`Self::apex`], found before) is the motors' top speed there.
    fn apex_is_top(&self, kappa: f64, sin_t: f64) -> bool {
        let key = (kappa.to_bits(), sin_t.to_bits());
        self.apex_top.get(&key).copied().unwrap_or(false)
    }

    /// The root of a margin `f` in `x` (≥ 0 inside, falling as `x` grows):
    /// bracketed from `guess`, widening by A_STEP and doubling up to A_MAX
    /// and down to `low`, then regula falsi with Illinois' step, bisecting
    /// where the model has no answer; returns the last `x` inside and its
    /// site, or None where no `x` down to `low` is inside.
    ///
    /// A braking search's `low` is no deceleration ([`Self::decel`]): below
    /// it the car would have to speed up, where no braking margin is inside
    /// (the FS laps: not one braking search answered there), and doubling on
    /// toward -A_MAX stepped over the band a corner leaves for braking (at
    /// its entry, most of the grip used sideways: 0 to about 1 m/s²), so the
    /// search found nothing and the car coasted where it could brake.
    ///
    /// A probe the solver does not reach from the last answer is no edge
    /// yet: the bracket's outside end is walked to ([`PointSolver::walks`]),
    /// and so is the edge it closes to, the bracket closed again walking
    /// where that has an answer. The far probes on the way down to an inside
    /// point are not walked to (60 m/s² has no answer, and is asked often),
    /// nor is every probe past a battery's maximum power.
    #[allow(clippy::type_complexity)] // (a margin of the car at one value)
    fn root(
        &mut self,
        f: &mut dyn FnMut(&mut Self, f64) -> (f64, Option<usize>),
        guess: f64,
        low: f64,
    ) -> Option<(f64, Option<usize>)> {
        let g = guess.clamp(low, A_MAX);
        self.s.walks = false;
        let (fg, sg) = f(self, g);
        let start_unanswered = self.unanswered;
        let mut r = self.bracketed(f, g, fg, sg, low);
        if r.is_none() && start_unanswered {
            self.s.walks = true;
            let (fg, sg) = f(self, g);
            if fg >= 0.0 {
                r = self.bracketed(f, g, fg, sg, low);
            }
        }
        self.s.walks = true;
        r
    }

    /// [`Self::root`] from its first probe, `fg` at `g`.
    #[allow(clippy::type_complexity)]
    fn bracketed(
        &mut self,
        f: &mut dyn FnMut(&mut Self, f64) -> (f64, Option<usize>),
        g: f64,
        fg: f64,
        sg: Option<usize>,
        low: f64,
    ) -> Option<(f64, Option<usize>)> {
        let (mut lo, mut flo, mut site, mut hi, mut fhi): (f64, f64, _, f64, f64);
        let mut step = A_STEP;
        if fg >= 0.0 {
            (lo, flo, site) = (g, fg, sg);
            self.s.walks = true;
            loop {
                let x = (lo + step).min(A_MAX);
                let (fx, sx) = f(self, x);
                if fx < 0.0 {
                    (hi, fhi) = (x, fx);
                    break;
                }
                (lo, flo, site) = (x, fx, sx);
                if x >= A_MAX {
                    return Some((lo, site));
                }
                step *= 2.0;
            }
        } else {
            (hi, fhi) = (g, fg);
            let mut unanswered = self.unanswered;
            loop {
                let x = (hi - step).max(low);
                let (fx, sx) = f(self, x);
                if fx >= 0.0 {
                    (lo, flo, site) = (x, fx, sx);
                    self.s.walks = true;
                    if unanswered {
                        let (fh, sh) = f(self, hi);
                        if fh >= 0.0 {
                            return self.bracketed(f, hi, fh, sh, low);
                        }
                        fhi = fh;
                    }
                    break;
                }
                (hi, fhi, unanswered) = (x, fx, self.unanswered);
                if x <= low {
                    return None;
                }
                step *= 2.0;
            }
        }
        self.s.walks = false;
        let bracket = (lo, flo, site, hi, fhi);
        let (x, edge) = self.closed(f, bracket);
        self.s.walks = true;
        if let Some(e) = edge {
            f(self, e);
            if !self.unanswered {
                return Some(self.closed(f, bracket).0);
            }
        }
        Some(x)
    }

    /// The last `x` inside a bracket (inside, its margin and site; outside,
    /// its margin) closed to its edge, its site; and the outside end where
    /// that is a probe in it without an answer.
    #[allow(clippy::type_complexity)]
    fn closed(
        &mut self,
        f: &mut dyn FnMut(&mut Self, f64) -> (f64, Option<usize>),
        (mut lo, mut flo, mut site, mut hi, mut fhi): (f64, f64, Option<usize>, f64, f64),
    ) -> ((f64, Option<usize>), Option<f64>) {
        let mut edge = None;
        let mut side = 0i8;
        for _ in 0..MAX_ROOT {
            if (hi - lo).abs() <= A_TOL {
                break;
            }
            let x = if fhi > -1.0 && flo != fhi {
                let x = lo - flo * (hi - lo) / (fhi - flo);
                if (x - lo) * (x - hi) < 0.0 { x } else { 0.5 * (lo + hi) }
            } else {
                0.5 * (lo + hi)
            };
            let (fx, sx) = f(self, x);
            if fx >= 0.0 {
                (lo, flo, site) = (x, fx, sx);
                if side == 1 {
                    fhi *= 0.5;
                }
                side = 1;
            } else {
                (hi, fhi) = (x, fx);
                edge = self.unanswered.then_some(x);
                if side == -1 {
                    flo *= 0.5;
                }
                side = -1;
            }
        }
        ((lo, site), edge)
    }

    /// The most acceleration at speed `v` and what limits it.
    fn accel(&mut self, kappa: f64, sin_t: f64, v: f64) -> (f64, Code, Cause) {
        let mut f = |car: &mut Self, a: f64| car.drive(v, a, kappa, sin_t);
        let Some((a, site)) = self.root(&mut f, self.guess[0], -A_MAX) else {
            // no drive inside the grip the corner leaves: it coasts
            return (self.coast(kappa, sin_t, v), Code::Corner, Cause::None);
        };
        self.guess[0] = a;
        let _ = self.drive(v, a, kappa, sin_t); // (the point itself, for the cause)
        let (code, cause) = match site.map(|k| self.sites[k]) {
            Some(Site::Pedal) => (Code::Motor, Cause::None),
            Some(Site::Supply) => {
                let vars = self.s.last_vars().to_vec();
                let params = self.s.params().to_vec();
                let cause = self
                    .windows
                    .iter()
                    .map(|w| battery_cause(w, &vars, &params))
                    .find(|c| *c == Cause::PowerCap)
                    .or_else(|| self.windows.first().map(|w| battery_cause(w, &vars, &params)))
                    .unwrap_or(Cause::None);
                (if cause == Cause::PowerCap { Code::Cap } else { Code::Battery }, cause)
            }
            Some(Site::Wheel(front)) => {
                (Code::Traction, if front { Cause::FrontAxle } else { Cause::RearAxle })
            }
            _ => (Code::Motor, Cause::None),
        };
        (a, code, cause)
    }

    /// The most deceleration at speed `v` (positive) and what limits it.
    fn decel(&mut self, kappa: f64, sin_t: f64, v: f64) -> (f64, Cause) {
        let mut f = |car: &mut Self, d: f64| car.brake(v, -d, kappa, sin_t);
        // (down to no deceleration: [`Self::root`])
        let Some((d, site)) = self.root(&mut f, self.guess[1], 0.0) else {
            // no braking inside the grip the corner leaves: the road load alone
            return (-self.coast(kappa, sin_t, v), Cause::None);
        };
        self.guess[1] = d;
        let cause = match site.map(|k| self.sites[k]) {
            Some(Site::Wheel(true)) => Cause::FrontAxle,
            Some(Site::Wheel(false)) => Cause::RearAxle,
            Some(Site::Pedal) => Cause::Brakes,
            _ => Cause::None,
        };
        (d, cause)
    }

    /// The acceleration with the pedal at 0 (lift-and-coast): no drive, no
    /// brakes.
    fn coast(&mut self, kappa: f64, sin_t: f64, v: f64) -> f64 {
        let pedal = self.pedal;
        let mut f = |car: &mut Self, a: f64| -> (f64, Option<usize>) {
            match car.at(v, a, kappa, sin_t) {
                Some(_) => (-car.s.last_vars()[pedal], None),
                None => (-1.0, None),
            }
        };
        let a = self.root(&mut f, self.guess[2], -A_MAX).map_or(-A_MAX, |r| r.0);
        self.guess[2] = a;
        a
    }
}

/// The car's state between laps: the lap model's `y = [x; z]` and discrete
/// values where the last lap's energy pass ended (its battery's charge,
/// its energies).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// the states and iteration variables
    pub y: Vec<f64>,
    /// the discrete values
    pub d: Vec<f64>,
    /// the conditions there (`FastResult::end_roots`; empty: not known): a
    /// `when` whose condition became true between that end and the next
    /// lap's first point fires at the join
    pub roots: Vec<f64>,
}

impl State {
    /// Where an energy pass ended.
    pub fn end_of(r: &lsim_fast::FastResult) -> State {
        State { y: r.end_y.clone(), d: r.end_d.clone(), roots: r.end_roots.clone() }
    }
}

/// One lap's speed profile on `track` (today's LapRun.solve: the cornering
/// speeds, the forward and backward passes, and with `opt.coast` a second
/// forward pass that lifts before the braking points), the lap model
/// `model` with parameters `params`, its parts `parts`, the car's state at
/// the lap's start `state` (None: the model's own start).
pub fn solve(
    model: &Model,
    params: &[f64],
    parts: &Parts,
    track: &Track,
    opt: &LapOptions,
    state: Option<&State>,
) -> Result<Profile, LapError> {
    let n = track.kappa.len().saturating_sub(1);
    if n == 0 || track.sin_t.len() != n + 1 || track.ds.is_nan() || track.ds <= 0.0 {
        return Err(LapError::Model(
            "the track needs two points or more, a spacing above 0".into(),
        ));
    }
    let mut car =
        Car::new(model, params, parts, opt.v_start.clamp(0.0, V_MAX), state, opt.soc_drop)?;
    let apex: Vec<f64> =
        track.kappa.iter().zip(&track.sin_t).map(|(&k, &s)| car.apex(k, s)).collect();
    for (b, c) in parts.batteries.iter().zip(&opt.charge) {
        let soc = format!("{b}.soc");
        if let Some(i) = model.info.y_names.iter().position(|n| *n == soc)
            && c.len() == n + 1
        {
            car.charge.push((i, c.clone()));
        }
    }
    let start = car.over.clone();
    let (vf, why, subs, latch) = forward(&mut car, track, &apex, opt.v_start, None);
    let mut prof = braking(&mut car, track, &apex, &vf, &why, &subs, &latch, opt)?;
    if opt.coast > 0.0 {
        let mask = coast_mask(&prof, opt.coast);
        if mask.iter().any(|m| *m) {
            car.over.clone_from(&start);
            let (vf, why, subs, latch) = forward(&mut car, track, &apex, opt.v_start, Some(&mask));
            prof = braking(&mut car, track, &apex, &vf, &why, &subs, &latch, opt)?;
        }
    }
    prof.apex = apex;
    prof.v_cap = car.v_cap;
    prof.stats = car.s.stats;
    Ok(prof)
}

/// One lap's energy pass (today's LapSlave and ElectricalSlave): fast mode
/// along the profile `prof` on `track` (the speed, the curvature and the
/// grade as traces in time, the speed linear between the track's points as
/// the profile's constant acceleration makes it), from the car's state
/// `state` (None: the model's own start), an output point at every track
/// point, the quantities `integrate` integrated over it (the energy books:
/// `Model::books_quantities`). The run ends in the state the next lap starts
/// from ([`State`] from its `end_y` and `end_d`).
pub fn drive(
    model: &Model,
    params: &[f64],
    track: &Track,
    prof: &Profile,
    state: Option<&State>,
    integrate: &[lsim_engine::lsim_ir::expr::Expr],
) -> Result<lsim_fast::FastResult, LapError> {
    use lsim_fast::{FastOptions, Trace};
    let err = |e: &dyn std::fmt::Display| LapError::Model(format!("the lap's energy pass: {e}"));
    let t = prof.t.clone();
    let grade: Vec<f64> = track.sin_t.iter().map(|s| s / (1.0 - s * s).max(1e-12).sqrt()).collect();
    let (ft, fv): (Vec<f64>, Vec<f64>) = if prof.fine.is_empty() {
        (t.clone(), prof.v.clone())
    } else {
        prof.fine.iter().copied().unzip()
    };
    let traces = [
        Trace::new(ft, fv).map_err(|e| err(&e))?,
        Trace::new(t.clone(), track.kappa.clone()).map_err(|e| err(&e))?,
        Trace::new(t.clone(), grade).map_err(|e| err(&e))?,
    ];
    let t_end = *t.last().unwrap_or(&0.0);
    let o = FastOptions {
        step: BOOKS_STEP.min(t_end.max(1e-9)),
        output_grid: false,
        t_start: Some(0.0),
        t_end: Some(t_end),
        output_at_samples: true,
        output_trace: 1,
        ..Default::default()
    };
    let start = state.map(|s| lsim_fast::Start { y: &s.y, d: &s.d, roots: &s.roots });
    model.fast_from(params, start, &traces, &o, None, &mut [], integrate).map_err(|e| match &e {
        lsim_engine::RunError::Fast(
            lsim_fast::FastError::NoConvergence { t, .. }
            | lsim_fast::FastError::Singular { t, .. },
        ) => LapError::PassStopped(*t, e.to_string()),
        _ => err(&e),
    })
}

/// One lap's energy pass, the profile solved again where the car could not
/// follow it: where the pass stops (a battery asked past its maximum-power
/// point has no answer), or where the motors ask their supply for more than
/// it gives over a stretch or more, the rest of the lap is solved again from
/// the car's state a stretch before (its battery's charge then, not the
/// lap's start), and the lap is driven again. Where the pass asks the Driver
/// past full throttle (the motors' full load falls with the charge, which
/// the profile held at the lap's start: a car held at its top speed), the
/// whole lap is solved again with the charge along it as the pass found it
/// ([`LapOptions::charge`]). At most RESOLVES times in all, then the last
/// stop or the flagged pass is the answer. The profile driven, the pass, and
/// how many times it was solved again.
#[allow(clippy::too_many_arguments)]
pub fn drive_resolving(
    model: &Model,
    params: &[f64],
    parts: &Parts,
    track: &Track,
    prof: &Profile,
    opt: &LapOptions,
    state: Option<&State>,
    integrate: &[lsim_engine::lsim_ir::expr::Expr],
) -> Result<(Profile, lsim_fast::FastResult, usize), LapError> {
    let mut prof = prof.clone();
    let mut opt = opt.clone();
    // the last pass that ran (flagged where the car could not follow): the
    // answer when solving again does not help (an empty battery)
    let mut ran: Option<(Profile, lsim_fast::FastResult, usize)> = None;
    for k in 0..=RESOLVES {
        let t_bad = match drive(model, params, track, &prof, state, integrate) {
            Ok(r) => match supply_short(parts, &prof, &r) {
                Some(t) if k < RESOLVES => {
                    ran = Some((prof.clone(), r, k));
                    t
                }
                // the pedal asked past full throttle: the motors' full load
                // fell with the batteries' charge, which the profile held at
                // the lap's start; the whole lap again with the charge there
                // as this pass found it
                None if k < RESOLVES && pedal_short(parts, &r) => {
                    let soc = |b: &String| r.channel(&format!("{b}.soc")).unwrap_or_default();
                    opt.charge = parts.batteries.iter().map(soc).collect();
                    ran = Some((prof, r, k));
                    let p = match solve(model, params, parts, track, &opt, state) {
                        Ok(p) => p,
                        Err(e) => return ran.ok_or(e),
                    };
                    // (a profile the charge does not move: the pedal is past
                    // for another reason, and the pass is the answer)
                    let moved = |q: &Profile| {
                        q.v.iter().zip(&p.v).any(|(a, b)| (a - b).abs() > 10.0 * V_TOL)
                    };
                    match ran.take() {
                        Some((q, r, k)) if !moved(&q) => return Ok((q, r, k)),
                        last => (ran, prof) = (last, p),
                    }
                    continue;
                }
                _ => return Ok((prof, r, k)),
            },
            Err(LapError::PassStopped(t, _)) if k < RESOLVES => t,
            Err(e) => return ran.ok_or(e),
        };
        match resolve_from(model, params, parts, track, &prof, &opt, state, integrate, t_bad, k) {
            Ok(p) => prof = p,
            Err(e) => return ran.ok_or(e),
        }
    }
    unreachable!("the loop returns by its last round")
}

/// The profile solved again from a stretch before `t_bad` on (drive_resolving).
#[allow(clippy::too_many_arguments)]
fn resolve_from(
    model: &Model,
    params: &[f64],
    parts: &Parts,
    track: &Track,
    prof: &Profile,
    opt: &LapOptions,
    state: Option<&State>,
    integrate: &[lsim_engine::lsim_ir::expr::Expr],
    t_bad: f64,
    k: usize,
) -> Result<Profile, LapError> {
    // a stretch before the trouble: the pass up to there gives the state
    let i0 = prof.t.iter().rposition(|t| *t < t_bad).unwrap_or(0).saturating_sub(1);
    if i0 == 0 {
        return Err(LapError::PassStopped(t_bad, "at the lap's start".into()));
    }
    let head = cut(track, prof, i0);
    let r0 = drive(model, params, &head.0, &head.1, state, integrate)?;
    let at = State::end_of(&r0);
    let rest = Track {
        kappa: track.kappa[i0..].to_vec(),
        sin_t: track.sin_t[i0..].to_vec(),
        ds: track.ds,
        closed: false,
    };
    // (each time again with the batteries held a further RESOLVE_SOC lower:
    // a battery driven at its limit asked a hair more than it then gives)
    let o = LapOptions {
        v_start: prof.v[i0],
        soc_drop: opt.soc_drop + RESOLVE_SOC * (k + 1) as f64,
        charge: opt.charge.iter().map(|c| c.get(i0..).unwrap_or_default().to_vec()).collect(),
        ..opt.clone()
    };
    let tail = solve(model, params, parts, &rest, &o, Some(&at))?;
    Ok(splice(prof, i0, &tail))
}

/// The time the motors first ask their supply for more than it gives over
/// a whole stretch or more (two track points or more inside the flag).
fn supply_short(parts: &Parts, prof: &Profile, r: &lsim_fast::FastResult) -> Option<f64> {
    r.flags
        .iter()
        .filter(|f| f.upper && parts.motors.contains(&f.part))
        .filter(|f| prof.t.iter().filter(|t| **t > f.t_start && **t < f.t_end).count() >= 2)
        .map(|f| f.t_start)
        .next()
}

/// Whether the pass asks the Driver past full throttle anywhere.
fn pedal_short(parts: &Parts, r: &lsim_fast::FastResult) -> bool {
    r.flags.iter().any(|f| f.upper && f.part == parts.driver)
}

/// The track and the profile up to point `i` (inclusive).
fn cut(track: &Track, prof: &Profile, i: usize) -> (Track, Profile) {
    (
        Track {
            kappa: track.kappa[..=i].to_vec(),
            sin_t: track.sin_t[..=i].to_vec(),
            ds: track.ds,
            closed: false,
        },
        cut_profile(prof, i),
    )
}

/// The profile up to point `i` (inclusive).
fn cut_profile(prof: &Profile, i: usize) -> Profile {
    let fine = prof.fine.iter().copied().filter(|(t, _)| *t <= prof.t[i]).collect();
    Profile {
        v: prof.v[..=i].to_vec(),
        t: prof.t[..=i].to_vec(),
        code: prof.code[..i].to_vec(),
        cause: prof.cause[..i].to_vec(),
        apex: prof.apex.get(..=i).map(|a| a.to_vec()).unwrap_or_default(),
        fine,
        ..prof.clone()
    }
}

/// The profile `prof` up to point `i`, then `tail` (solved from there) on.
fn splice(prof: &Profile, i: usize, tail: &Profile) -> Profile {
    let t0 = prof.t[i];
    let mut p = cut_profile(prof, i);
    p.v[i] = tail.v[0].min(p.v[i]);
    p.v.extend_from_slice(&tail.v[1..]);
    p.t.extend(tail.t[1..].iter().map(|t| t + t0));
    p.code.extend_from_slice(&tail.code);
    p.cause.extend_from_slice(&tail.cause);
    if !p.apex.is_empty() {
        p.apex.extend(tail.apex.iter().skip(1));
    }
    if !p.fine.is_empty() || !tail.fine.is_empty() {
        if p.fine.is_empty() {
            p.fine = p.t.iter().copied().zip(p.v.iter().copied()).take(i + 1).collect();
        }
        let tf: Vec<(f64, f64)> = if tail.fine.is_empty() {
            tail.t.iter().copied().zip(tail.v.iter().copied()).collect()
        } else {
            tail.fine.clone()
        };
        p.fine.extend(tf.into_iter().skip(1).map(|(t, v)| (t + t0, v)));
    }
    p.stats = prof.stats;
    p
}

/// Joins a lap's energy pass `lap` onto the laps before it `run` (None:
/// it is the first) as one run: its times after theirs (its first point,
/// the last one's end again, dropped), its flags and events moved with
/// them, the work and the integrals summed, the books' start values the
/// first lap's and their end values and the end state this one's.
pub fn join(
    run: Option<lsim_fast::FastResult>,
    mut lap: lsim_fast::FastResult,
) -> lsim_fast::FastResult {
    let Some(mut run) = run else { return lap };
    let t0 = *run.times.last().unwrap_or(&0.0);
    let n = run.names.len();
    debug_assert_eq!(n, lap.names.len());
    let skip = usize::from(!lap.times.is_empty());
    run.times.extend(lap.times.iter().skip(skip).map(|t| t + t0));
    for (to, from) in [
        (&mut run.values, &lap.values),
        (&mut run.min, &lap.min),
        (&mut run.max, &lap.max),
        (&mut run.mean, &lap.mean),
    ] {
        to.extend_from_slice(&from[(skip * n).min(from.len())..]);
    }
    run.flags.extend(lap.flags.drain(..).map(|mut f| {
        f.t_start += t0;
        f.t_end += t0;
        f
    }));
    run.events.extend(lap.events.drain(..).map(|mut e| {
        e.t += t0;
        e
    }));
    let (a, b) = (&mut run.report, &lap.report);
    for (x, y) in [
        (&mut a.steps, b.steps),
        (&mut a.residual_evals, b.residual_evals),
        (&mut a.vars_evals, b.vars_evals),
        (&mut a.jacobian_evals, b.jacobian_evals),
        (&mut a.lu_factorisations, b.lu_factorisations),
        (&mut a.newton_iterations, b.newton_iterations),
        (&mut a.gz_refreshes, b.gz_refreshes),
        (&mut a.step_redos, b.step_redos),
        (&mut a.newton_restarts, b.newton_restarts),
        (&mut a.events, b.events),
        (&mut a.block_changes, b.block_changes),
    ] {
        *x += y;
    }
    if b.max_error > a.max_error {
        a.max_error = b.max_error;
        a.max_error_at = b.max_error_at + t0;
    }
    run.wall_seconds += lap.wall_seconds;
    // the line integrals, and across the join (the lap's start where the
    // run ended: its quantities' jump there)
    for (k, &(f, g)) in run.stieltjes_of.clone().iter().enumerate() {
        let at = |q: &Vec<f64>, i: usize| q.get(i).copied().unwrap_or(0.0);
        let jump = 0.5
            * (at(&run.q_end, f) + at(&lap.q_start, f))
            * (at(&lap.q_start, g) - at(&run.q_end, g));
        run.stieltjes[k] += lap.stieltjes.get(k).copied().unwrap_or(0.0) + jump;
    }
    for (x, y) in run.integrals.iter_mut().zip(&lap.integrals) {
        *x += y;
    }
    for (x, y) in run.integrals_abs.iter_mut().zip(&lap.integrals_abs) {
        *x += y;
    }
    run.q_end = lap.q_end;
    run.end_y = lap.end_y;
    run.end_d = lap.end_d;
    run.end_roots = lap.end_roots;
    run
}

/// Full acceleration from `v_start` (Heun's method over each spacing),
/// capped at each point's cornering speed and the top speed; on the
/// stretches `coast` marks, the pedal at 0. Returns the speeds and what
/// limited each stretch.
#[allow(clippy::type_complexity)] // (the speeds, what held each stretch, its sub-steps, the latches)
fn forward(
    car: &mut Car,
    tr: &Track,
    apex: &[f64],
    v_start: f64,
    coast: Option<&[bool]>,
) -> (Vec<f64>, Vec<(Code, Cause)>, Vec<Vec<f64>>, Vec<Vec<bool>>) {
    let n = tr.kappa.len() - 1;
    let ds = tr.ds;
    // (each step's predictor is taken no faster than the next point allows:
    // past its cornering speed the car has no steady answer, and the step is
    // held there anyway)
    let mut vf = vec![0.0; n + 1];
    let mut why = vec![(Code::Motor, Cause::None); n];
    let mut subs = vec![vec![]; n];
    let mut latch = vec![car.over.clone(); n + 1];
    vf[0] = v_start.min(apex[0]).min(car.v_cap);
    for i in 0..n {
        let v = vf[i];
        let mut fine = vec![];
        car.hold(i as f64);
        let a = if coast.is_some_and(|c| c[i]) {
            let a1 = car.coast(tr.kappa[i], tr.sin_t[i], v);
            let v2 = (v * v + 2.0 * a1 * ds).max(0.0).sqrt().min(car.v_cap).min(apex[i + 1]);
            car.hold((i + 1) as f64);
            let a2 = car.coast(tr.kappa[i + 1], tr.sin_t[i + 1], v2);
            why[i] = (Code::Coast, Cause::None);
            0.5 * (a1 + a2)
        } else {
            // at a point's cornering speed the car holds it, no grip left to
            // speed up (the model, at the edge of its friction ellipse, may
            // have no answer there)
            // (not a corner the motors limit: its speed is theirs at no
            // torque, and the car settles under it, as on the level)
            let held = |car: &Car, v: f64, k: usize| {
                v >= apex[k] * (1.0 - APEX_HELD) && !car.apex_is_top(tr.kappa[k], tr.sin_t[k])
            };
            let (a1, code, cause) = if held(car, v, i) {
                (0.0, Code::Corner, Cause::None)
            } else {
                car.accel(tr.kappa[i], tr.sin_t[i], v)
            };
            let v2 = (v * v + 2.0 * a1 * ds).max(0.0).sqrt().min(car.v_cap).min(apex[i + 1]);
            why[i] = (code, cause);
            if held(car, v2, i + 1) {
                a1 // (into a cornering speed: held there)
            } else {
                car.hold((i + 1) as f64);
                let (a2, code2, _) = car.accel(tr.kappa[i + 1], tr.sin_t[i + 1], v2);
                let hard = |c: Code| matches!(c, Code::Motor | Code::Battery);
                if hard(code) || hard(code2) {
                    let (vk, speeds) = sub_steps(car, tr, i, v, a1);
                    fine = speeds;
                    (vk * vk - v * v) / (2.0 * ds)
                } else {
                    0.5 * (a1 + a2)
                }
            }
        };
        let next = (v * v + 2.0 * a * ds).max(0.0).sqrt();
        vf[i + 1] = next.min(apex[i + 1]).min(car.v_cap);
        if vf[i + 1] == next {
            subs[i] = fine;
        }
        let a = (vf[i + 1] * vf[i + 1] - v * v) / (2.0 * ds);
        latch[i + 1] = car.latched(vf[i + 1], a, tr.kappa[i + 1], tr.sin_t[i + 1]);
        car.over.clone_from(&latch[i + 1]);
        // at the top speed: held there, or held by the motors at full load
        // in their last 2 %, where their torque fades out (the car settles
        // where it meets the road load, short of the cap); in a corner whose
        // cornering speed is the motors' top speed on its curvature, against
        // that speed
        let top = car.apex_is_top(tr.kappa[i + 1], tr.sin_t[i + 1]);
        let cap = if top { apex[i + 1] } else { car.v_cap };
        let near = vf[i + 1] >= cap * (1.0 - TOP_FADE) && (top || car.v_cap <= apex[i + 1]);
        if near && (vf[i + 1] >= cap * (1.0 - AT_APEX) || why[i].0 == Code::Motor) {
            why[i] = (Code::TopSpeed, Cause::None);
        }
    }
    car.over.clone_from(&latch[0]);
    (vf, why, subs, latch)
}

/// A stretch the motors at full load or the battery's window hold, from
/// speed `v` at point `i` (where the most acceleration is `a1`), in
/// SUB_STEPS steps, each at the lesser of the limits at its two ends (the
/// curvature and slope between the points' linearly): the speed at its end
/// and at each step between.
fn sub_steps(car: &mut Car, tr: &Track, i: usize, v: f64, a1: f64) -> (f64, Vec<f64>) {
    let h = tr.ds / SUB_STEPS as f64;
    let at = |k: usize| {
        let f = k as f64 / SUB_STEPS as f64;
        (
            tr.kappa[i] + f * (tr.kappa[i + 1] - tr.kappa[i]),
            tr.sin_t[i] + f * (tr.sin_t[i + 1] - tr.sin_t[i]),
        )
    };
    let (mut vk, mut b1) = (v, a1);
    let mut speeds = vec![];
    for k in 0..SUB_STEPS {
        let vp = (vk * vk + 2.0 * b1 * h).max(0.0).sqrt().min(car.v_cap);
        let (kappa, sin_t) = at(k + 1);
        car.hold(i as f64 + (k + 1) as f64 / SUB_STEPS as f64);
        let b2 = car.accel(kappa, sin_t, vp).0;
        vk = (vk * vk + 2.0 * b1.min(b2) * h).max(0.0).sqrt().min(car.v_cap);
        if k + 1 < SUB_STEPS {
            speeds.push(vk);
            b1 = car.accel(kappa, sin_t, vk).0; // (the next step's start)
        }
    }
    (vk, speeds)
}

/// Full braking back from the lap's end onto the forward speeds `vf`
/// (today's LapRun._braking): on a closed track, or one with a lap to come,
/// over the next lap's corners too; into a standstill for a driver change.
/// `latch` holds the motors' latches along the forward speeds: a stretch of
/// braking starts with those of the point the car leaves them at, followed
/// along it. Where that decided an answer otherwise than what the pass used
/// (the forward pass's own at the point, first), the pass is made again.
#[allow(clippy::too_many_arguments)]
fn braking(
    car: &mut Car,
    tr: &Track,
    apex: &[f64],
    vf: &[f64],
    why: &[(Code, Cause)],
    subs: &[Vec<f64>],
    latch: &[Vec<bool>],
    opt: &LapOptions,
) -> Result<Profile, LapError> {
    let n = tr.kappa.len() - 1;
    let ds = tr.ds;
    let wrap = (tr.closed || opt.more) && !opt.stop;
    let (mut vb, kappa, sin_t): (Vec<f64>, Vec<f64>, Vec<f64>) = if wrap {
        (
            vf.iter().chain(&apex[1..]).copied().collect(),
            tr.kappa.iter().chain(&tr.kappa[1..]).copied().collect(),
            tr.sin_t.iter().chain(&tr.sin_t[1..]).copied().collect(),
        )
    } else {
        (vf.to_vec(), tr.kappa.clone(), tr.sin_t.clone())
    };
    for v in vb.iter_mut() {
        *v = v.min(car.v_cap);
    }
    if opt.stop {
        vb[n] = 0.0;
    }
    if wrap {
        vb[n] = vb[n].min(apex[0]);
    }
    let vb0 = vb.clone();
    // the latches each point is looked at with: the forward pass's, the next
    // lap's as this one's
    let mut with: Vec<Vec<bool>> =
        (0..vb.len()).map(|j| latch[if j > n { j - n } else { j }].clone()).collect();
    let mut held = vec![];
    for pass in 0.. {
        vb.clone_from(&vb0);
        let mut asked = vec![false; vb.len()];
        held = vec![Cause::None; vb.len()];
        for j in (1..vb.len()).rev() {
            let v = vb[j];
            if v.is_infinite() {
                continue;
            }
            car.hold(j.min(n) as f64);
            car.over.clone_from(&with[j]);
            car.asked = false;
            let (d1, cause) = car.decel(kappa[j], sin_t[j], v);
            let v1 = (v * v + 2.0 * d1 * ds).max(0.0).sqrt().min(car.v_cap);
            car.hold((j - 1).min(n) as f64);
            asked[j] |= car.asked;
            car.over.clone_from(&with[j - 1]);
            car.asked = false;
            let (d2, _) = car.decel(kappa[j - 1], sin_t[j - 1], v1);
            asked[j - 1] |= car.asked;
            let d = 0.5 * (d1 + d2);
            let v1 = (v * v + 2.0 * d * ds).max(0.0).sqrt();
            if v1 < vb[j - 1] {
                vb[j - 1] = v1;
                held[j - 1] = cause;
            }
        }
        let mut again = false;
        let (mut i, braked) = (0, |j: usize| vb[j] < vb0[j]);
        while i + 1 < vb.len() {
            if !braked(i + 1) || braked(i) {
                i += 1;
                continue;
            }
            // the car leaves the forward speeds at point i: its latches from
            // there along the stretch (it may still speed up, and pass a
            // motor's maximum speed, before it brakes)
            let mut j = i + 1;
            while j < vb.len() && braked(j) {
                j += 1;
            }
            if asked[i..j].iter().any(|a| *a) {
                car.over.clone_from(&latch[if i > n { i - n } else { i }]);
                let mark = car.s.save();
                let _ = car.at(vb[i], 0.0, kappa[i], sin_t[i]);
                car.s.restore(mark);
                for k in i + 1..j {
                    let a = (vb[k] * vb[k] - vb[k - 1] * vb[k - 1]) / (2.0 * ds);
                    car.over = car.latched(vb[k], a, kappa[k], sin_t[k]);
                    // (two profiles can each make the other's latch: then off,
                    // which brakes less, is kept, and the passes end)
                    let next: Vec<bool> = car
                        .over
                        .iter()
                        .zip(&with[k])
                        .map(|(now, used)| *now || (pass >= LATCH_PASSES && *used))
                        .collect();
                    again |= asked[k] && with[k] != next;
                    with[k] = next;
                }
            }
            i = j;
        }
        if !again {
            break;
        }
    }
    car.over.clone_from(&latch[0]);
    let v: Vec<f64> = vb[..=n].to_vec();
    let mut t = vec![0.0; n + 1];
    let mut code = vec![Code::Motor; n];
    let mut cause = vec![Cause::None; n];
    let mut fine = vec![(0.0, v[0])];
    let mut any_sub = false;
    for i in 0..n {
        if v[i] + v[i + 1] <= 0.0 {
            return Err(LapError::Stops(i as f64 * ds));
        }
        // a stretch driven in sub-steps, where braking did not take it over
        let sub = !subs[i].is_empty() && v[i] == vf[i] && v[i + 1] == vf[i + 1];
        if sub {
            let h = ds / (subs[i].len() + 1) as f64;
            let mut tk = t[i];
            let mut vk = v[i];
            for &vs in subs[i].iter().chain(std::iter::once(&v[i + 1])) {
                tk += 2.0 * h / (vk + vs);
                vk = vs;
                fine.push((tk, vs));
            }
            t[i + 1] = tk;
            any_sub = true;
        } else {
            t[i + 1] = t[i] + 2.0 * ds / (v[i] + v[i + 1]);
            fine.push((t[i + 1], v[i + 1]));
        }
        (code[i], cause[i]) = if v[i] < vf[i] || v[i + 1] < vf[i + 1] {
            (Code::Braking, held[i])
        } else if why[i].0 == Code::Coast {
            why[i]
        } else if v[i + 1] >= apex[i + 1] * (1.0 - AT_APEX) {
            let top = car.apex_is_top(tr.kappa[i + 1], tr.sin_t[i + 1]);
            (if top { Code::TopSpeed } else { Code::Corner }, Cause::None)
        } else {
            why[i]
        };
    }
    if !any_sub {
        fine.clear();
    }
    Ok(Profile { v, t, code, cause, fine, ..Default::default() })
}

/// The stretches where the driver lifts (today's LapRun._coast_mask): the
/// last `share` of each stretch of acceleration that ends where braking
/// begins, from no slower than half the speed braking begins at.
fn coast_mask(prof: &Profile, share: f64) -> Vec<bool> {
    let (code, v) = (&prof.code, &prof.v);
    let n = code.len();
    let mut mask = vec![false; n];
    let driving = |c: Code| matches!(c, Code::Traction | Code::Motor | Code::Battery | Code::Cap);
    for i in 1..n {
        if code[i] == Code::Braking && code[i - 1] != Code::Braking {
            let mut j = i;
            while j > 0 && driving(code[j - 1]) {
                j -= 1;
            }
            let mut w = i - ((share * (i - j) as f64).round() as usize).min(i - j);
            while w < i && v[w] < 0.5 * v[i] {
                w += 1;
            }
            for m in mask.iter_mut().take(i).skip(w) {
                *m = true;
            }
        }
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsim_engine::{BuildOptions, Engine};
    use lsim_project::{ImportOptions, import_case, standard_registry};

    /// The FS example's car as its autocross case's lap model, and its parts.
    fn fs_car() -> (Model, Parts) {
        fs_car_with(&mut |_| {})
    }

    /// As [`fs_car`], the example's project edited by `edit` first.
    fn fs_car_with(edit: &mut dyn FnMut(&mut serde_json::Value)) -> (Model, Parts) {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../backend/projects/fs-electric.json");
        let mut pj: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).expect("the FS example")).unwrap();
        edit(&mut pj);
        let (top, rep) = import_lap(&pj).expect("its lap model imports");
        let pr = rep.inverse.clone().unwrap();
        let lp = rep.lap.clone().unwrap();
        let model = Engine::new(rep.library())
            .build_inverse(&top, &pr.spec, &BuildOptions::default())
            .expect("its lap model builds");
        let parts = Parts {
            track: lp.track,
            driver: lp.driver,
            wheels: lp.wheels,
            motors: lp.motors,
            batteries: lp.batteries,
        };
        (model, parts)
    }

    type Imported = (lsim_engine::lsim_ir::ComponentDef, lsim_project::ImportReport);

    /// The autocross case's lap model, or why it is refused.
    fn import_lap(
        pj: &serde_json::Value,
    ) -> Result<Imported, Vec<lsim_engine::lsim_ir::Diagnostic>> {
        let opts = ImportOptions { inverse: true, lap: true, ..Default::default() };
        import_case(pj, Some("case-autocross"), &standard_registry(), &opts)
    }

    /// A tyre whose μ reaches its slip stiffness grips only at a slip of
    /// 100 % or more: a lap refuses it at import, naming the wheel and the
    /// two parameters (solved, slip stiffness 1.9 at μ 2 stood its wheel
    /// with 16.7 kW of slip loss booked for 15.5 kW, its books 2.1 kJ off
    /// and nothing said). The load sensitivity counts: μ at no load, and at
    /// the car's whole weight. Just below, at μ/c = 0.95, the books close.
    #[test]
    fn a_tyre_that_grips_only_past_full_slip_is_refused() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../backend/projects/fs-electric.json");
        let text = std::fs::read_to_string(path).unwrap();
        let refusals = |c: f64, mu: f64, sensitivity: f64| {
            let mut pj: serde_json::Value = serde_json::from_str(&text).unwrap();
            set_all(&mut pj, "slip_stiffness", c);
            set_all(&mut pj, "mu", mu);
            set_all(&mut pj, "mu_load_sensitivity_per_kN", sensitivity);
            match import_lap(&pj) {
                Ok(_) => vec![],
                Err(d) => d,
            }
        };
        let d = refusals(1.5, 2.0, 0.0);
        assert_eq!(d.len(), 4, "{d:#?}");
        for x in &d {
            assert_eq!(x.code, "LAP-SLIP");
            assert!(x.message.contains("Wheel") && x.message.contains("μ reaches 2.000"), "{x}");
            assert!(x.message.contains("Slip Stiffness is 1.500"), "{x}");
            assert!(!x.message.contains("  "), "{x}");
        }
        assert_eq!(refusals(2.0, 2.0, 0.0).len(), 4); // (a slip of 100 % at the grip)
        assert!(refusals(2.1, 2.0, 0.0).is_empty());
        assert_eq!(refusals(2.1, 2.0, -0.3).len(), 4); // (a light wheel's μ is higher)
        assert_eq!(refusals(2.1, 2.0, 0.3).len(), 4); // (a loaded one's)
        let (model, parts) = fs_car_with(&mut |v| {
            set_all(v, "slip_stiffness", 2.1);
            set_all(v, "mu", 2.0);
            set_all(v, "mu_load_sensitivity_per_kN", 0.0);
        });
        let (p, o) = (&model.info.params, LapOptions::default());
        let (q, _) = model.books_quantities();
        let tr = track(300, 12.0, 30);
        let prof = solve(&model, p, &parts, &tr, &o, None).unwrap();
        let (_, r, _) = drive_resolving(&model, p, &parts, &tr, &prof, &o, None, &q).unwrap();
        let slip = r.channel("el_wheel_rl.slip").unwrap().iter().cloned().fold(0.0, f64::min);
        assert!(slip < -0.9, "{slip}");
        let b = model.books(&r);
        assert!(b.closure.abs() < 1e-5 * b.throughput, "{} of {} J", b.closure, b.throughput);
    }

    /// A track a point a metre: `straight` m, a corner of `radius` m (+
    /// left) and `length` m, then `straight` m again.
    fn track(straight: usize, radius: f64, length: usize) -> Track {
        let n = 2 * straight + length;
        let kappa = (0..=n)
            .map(|i| if i > straight && i <= straight + length { 1.0 / radius } else { 0.0 })
            .collect();
        Track { kappa, sin_t: vec![0.0; n + 1], ds: 1.0, closed: false }
    }

    /// The top speed is the motor's in its gear: 6 500 1/min through the
    /// chain's 4.4 on 0.228 m wheels, the highest speed the model solves at,
    /// where the motor turns the driven wheels faster than the road by their
    /// slip under the road load (34.668 m/s, 1.7 % under the 35.272 m/s the
    /// motor's speed gives without slip); the car settles within the motor's
    /// last 2 %, where its torque fades out, and the limit is named so.
    #[test]
    fn the_lap_is_held_at_the_motors_top_speed() {
        let (model, parts) = fs_car();
        let w_max = 6500.0 * std::f64::consts::PI / 30.0;
        let tr = track(2000, 1e9, 1);
        let p =
            solve(&model, &model.info.params, &parts, &tr, &LapOptions::default(), None).unwrap();
        let mut car = Car::new(&model, &model.info.params, &parts, 0.0, None, 0.0).unwrap();
        car.at(p.v_cap, 0.0, 0.0, 0.0).expect("it solves at its top speed");
        let i = model.info.var_names.iter().position(|n| n == "el_motor.w").unwrap();
        let w = car.s.last_vars()[i];
        assert!((w - w_max).abs() < 1e-3 * w_max, "{w} against {w_max} at {} m/s", p.v_cap);
        let no_slip = w_max / 4.4 * 0.228;
        assert!(p.v_cap < no_slip && p.v_cap > 0.97 * no_slip, "{} against {no_slip}", p.v_cap);
        let top = p.v.iter().cloned().fold(0.0, f64::max);
        // (where the fading torque meets the road load: 35.005 m/s)
        assert!(top <= p.v_cap * (1.0 + 1e-12) && top > (1.0 - TOP_FADE) * p.v_cap, "{top}");
        assert!(p.code.contains(&Code::TopSpeed));
    }

    /// Every braking probe at or below the top speed solves (a failed one
    /// would read as out of reach): the deceleration search on the level and
    /// in corners, from 0.5 m/s to the cap. (At the cap in a corner 1 m/s²
    /// less than the road load is still driving, and the inner wheel's larger
    /// slip turns the motor past its top speed there: a speed the motor
    /// cannot reach, as on the level above the cap; so in corners from
    /// 5 m/s², where the car brakes.)
    #[test]
    fn braking_probes_at_or_below_the_cap_all_solve() {
        let (model, parts) = fs_car();
        let mut car = Car::new(&model, &model.info.params, &parts, 0.0, None, 0.0).unwrap();
        let cap = car.v_cap;
        for kappa in [0.0, 0.02, 0.1] {
            for k in 0..=40 {
                let v = cap * k as f64 / 40.0;
                let all = [-1.0, -5.0, -10.0, -20.0];
                for a in if kappa == 0.0 { &all[..] } else { &all[1..] } {
                    let a = *a;
                    assert!(
                        car.at(v, a, kappa, 0.0).is_some(),
                        "braking at {v} m/s, {a} m/s², κ {kappa}"
                    );
                }
            }
        }
    }

    /// At a corner's entry (10.97 m/s on 0.125 1/m, the FS autocross), with
    /// most of the grip used sideways, the car can still brake a little:
    /// its braking margin is inside only from no deceleration to about
    /// 0.96 m/s², the rear wheels at their grip there. A braking search from
    /// the straight's deceleration (5.22 m/s², above that band) steps down
    /// toward less braking; doubling on to -A_MAX it stepped over the band
    /// (1.72 to -2.28 m/s²) and found nothing, and the lap coasted there.
    /// Stopped at no deceleration it finds the band's edge.
    #[test]
    fn a_braking_search_finds_the_band_a_corner_entry_leaves() {
        let (model, parts) = fs_car();
        let mut car = Car::new(&model, &model.info.params, &parts, 0.0, None, 0.0).unwrap();
        let (v, kappa) = (10.9726, 0.125);
        let mut f = |car: &mut Car, d: f64| car.brake(v, -d, kappa, 0.0);
        assert!(car.root(&mut f, 5.22, -A_MAX).is_none(), "doubling to -A_MAX finds the band");
        car.guess[1] = 5.22;
        let (d, cause) = car.decel(kappa, 0.0, v);
        assert!((d - 0.96).abs() < 0.01, "{d} m/s²");
        assert_eq!(cause, Cause::RearAxle);
        assert!(car.brake(v, -(d - 1e-3), kappa, 0.0).0 >= 0.0, "inside just below the edge");
        assert!(car.brake(v, -(d + 1e-3), kappa, 0.0).0 < 0.0, "outside just above it");
    }

    /// From rest on the level the driven rear tyres hold the car; at speed
    /// the battery's 80 kW Output Power Limit does, named as its cap; and
    /// braking into the corner is held by an axle's grip, named.
    #[test]
    fn the_limits_are_named_as_the_car_meets_them() {
        let (model, parts) = fs_car();
        let tr = track(200, 15.0, 40);
        let p =
            solve(&model, &model.info.params, &parts, &tr, &LapOptions::default(), None).unwrap();
        assert_eq!((p.code[0], p.cause[0]), (Code::Traction, Cause::RearAxle));
        assert!(p.code.iter().zip(&p.cause).any(|(c, w)| *c == Code::Cap && *w == Cause::PowerCap));
        assert!(
            p.code.iter().zip(&p.cause).any(
                |(c, w)| *c == Code::Braking && matches!(w, Cause::RearAxle | Cause::FrontAxle)
            )
        );
        assert!(p.code.contains(&Code::Corner));
        // in the corner, at its cornering speed
        let mid = 200 + 20;
        assert!(
            (p.v[mid] - p.apex[mid]).abs() < 1e-3 * p.apex[mid],
            "{} against {}",
            p.v[mid],
            p.apex[mid]
        );
        assert!(p.t.windows(2).all(|w| w[1] > w[0]));
    }

    /// A lap that ends at a standstill (the endurance's driver change) ends
    /// at 0, braking into it.
    #[test]
    fn a_lap_into_the_driver_change_ends_at_rest() {
        let (model, parts) = fs_car();
        let tr = track(100, 1e9, 1);
        let opt = LapOptions { v_start: 10.0, stop: true, ..Default::default() };
        let p = solve(&model, &model.info.params, &parts, &tr, &opt, None).unwrap();
        assert_eq!(*p.v.last().unwrap(), 0.0);
        assert_eq!(*p.code.last().unwrap(), Code::Braking);
    }

    /// Two laps' energy passes, the second from the first one's end state,
    /// join into one run: its time goes on, no point twice, the battery's
    /// energy carried over, and the books close over both.
    #[test]
    fn laps_driven_on_join_into_one_run_whose_books_close() {
        let (model, parts) = fs_car();
        let tr = track(150, 20.0, 60);
        let (q, _) = model.books_quantities();
        let p = &model.info.params;
        let (mut run, mut state, mut v0) = (None, None::<State>, 0.0);
        let mut ends = vec![];
        for k in 0..2 {
            let opt = LapOptions { v_start: v0, more: k == 0, ..Default::default() };
            let prof = solve(&model, p, &parts, &tr, &opt, state.as_ref()).unwrap();
            let r = drive(&model, p, &tr, &prof, state.as_ref(), &q).unwrap();
            let e = r.channel("el_battery.e_delivered").unwrap();
            ends.push((*e.first().unwrap(), *e.last().unwrap(), r.times.len()));
            v0 = *prof.v.last().unwrap();
            state = Some(State::end_of(&r));
            run = Some(join(run, r));
        }
        let run = run.unwrap();
        assert_eq!(ends[1].0, ends[0].1, "the second lap starts with the first one's energy");
        assert_eq!(run.times.len(), ends[0].2 + ends[1].2 - 1);
        assert!(run.times.windows(2).all(|w| w[1] > w[0]));
        assert_eq!(*run.channel("el_battery.e_delivered").unwrap().last().unwrap(), ends[1].1);
        let b = model.books(&run);
        assert!(b.closure.abs() < 1e-6 * b.throughput, "{b:?}");
    }

    /// Every `key` in `v` set to `x`.
    fn set_all(v: &mut serde_json::Value, key: &str, x: f64) {
        match v {
            serde_json::Value::Object(m) => {
                for (k, w) in m.iter_mut() {
                    if k == key {
                        *w = serde_json::json!(x);
                    } else {
                        set_all(w, key, x);
                    }
                }
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(|w| set_all(w, key, x)),
            _ => {}
        }
    }

    /// The books' entry for the wheels' settled slip (∫ ½v² dq, its own
    /// line integral) is what the rotating parts stored at the slipped
    /// speed that no torque of the model paid them: each one's stored
    /// energy's change less its energy in through its ports and its loss,
    /// as its own books have it (to 1.3e-9 on this track: -2770.17546 J
    /// over 11 parts). With an almost rigid tyre (slip stiffness 1e9) there
    /// is almost none (-5.9e-5 J against 7.4e5 J through the parts).
    #[test]
    fn the_slip_settling_is_what_the_rotating_parts_stored_unpaid() {
        let mut runs = vec![];
        for stiffness in [None, Some(1e9)] {
            let (model, parts) = fs_car_with(&mut |pj| {
                if let Some(c) = stiffness {
                    set_all(pj, "slip_stiffness", c);
                }
            });
            let tr = track(150, 20.0, 60);
            let (q, _) = model.books_quantities();
            let p = &model.info.params;
            let prof = solve(&model, p, &parts, &tr, &LapOptions::default(), None).unwrap();
            let r = drive(&model, p, &tr, &prof, None, &q).unwrap();
            let b = model.books(&r);
            let parts = model.fast_energy_books(&r).parts;
            let rotating = model.rotating_parts().unwrap();
            let names: Vec<&str> = rotating.iter().map(|&k| parts[k].path.as_str()).collect();
            let unpaid: f64 = rotating
                .iter()
                .map(|&k| parts[k].stored_change - (parts[k].energy_in - parts[k].lost))
                .sum();
            runs.push((b.settling, unpaid, b.throughput, names.len()));
            assert!(b.closure.abs() < 1e-6 * b.throughput, "{b:?}");
            assert!(names.len() >= 4, "{names:?}");
        }
        let (settling, unpaid, throughput, _) = runs[0];
        assert!(settling.abs() > 1e-4 * throughput, "{runs:?}");
        assert!((settling - unpaid).abs() < 1e-6 * settling.abs(), "{runs:?}");
        let (settling, unpaid, throughput, _) = runs[1];
        assert!(settling.abs() < 1e-9 * throughput && unpaid.abs() < 1e-6 * throughput, "{runs:?}");
    }

    /// A car that reaches its top speed inside a wide corner it has the
    /// grip for (600 m straight, then 500 m at a radius of 150, 175 or 200 m,
    /// then a straight): the limited-slip differential shares the force by
    /// the wheels' grip, and with the tyres' load sensitivity the inner one
    /// slips more than the outer one less, so the motor turns faster (without
    /// it no corner has a cap of its own) and the corner's top speed is a
    /// little under the level's (34.662 to 34.665 m/s against 34.668); the
    /// car does not reach it here (the next test does); the profile solves, the
    /// energy pass drives it with the motor under its top speed (0.993 of
    /// it) and nothing past its limits there, and the corner is named top
    /// speed, not cornering grip (the car holds about 34.42 m/s, as on the
    /// level, where its fading torque meets the road load).
    #[test]
    fn a_wide_corner_at_the_top_speed_is_named_top_speed() {
        let (model, parts) = fs_car();
        let p = &model.info.params;
        let w_max = 6500.0 * std::f64::consts::PI / 30.0;
        let (q, _) = model.books_quantities();
        let o = LapOptions::default();
        for radius in [150.0, 175.0, 200.0] {
            let tr = track(600, radius, 500);
            let prof = solve(&model, p, &parts, &tr, &o, None).unwrap();
            let corner = 650..1050;
            assert!(prof.code[corner.clone()].iter().all(|c| *c == Code::TopSpeed), "{radius}");
            let v = prof.v[corner].iter().cloned().fold(0.0, f64::max);
            assert!(v < prof.v_cap && v > (1.0 - TOP_FADE) * prof.v_cap, "{v} at {radius}");
            let (prof, r, _) =
                drive_resolving(&model, p, &parts, &tr, &prof, &o, None, &q).unwrap();
            assert!(prof.code[650..1050].iter().all(|c| *c == Code::TopSpeed), "{radius}");
            let w = r.channel("el_motor.w").unwrap().iter().cloned().fold(0.0, f64::max);
            assert!(w <= w_max, "{w} at {radius}");
            // no part past its limits from the corner on (the launch's are the
            // 80 kW cap's per stretch and the rear tyres' grip, KNOWN-LIMITS)
            let late: Vec<_> = r.flags.iter().filter(|f| f.t_end > prof.t[600]).collect();
            assert!(late.is_empty(), "{late:?}");
        }
    }

    /// Held at its top speed for 4 km the car draws its battery from 99.9 %
    /// to 83.9 % and the motor's full load falls with the voltage (559 to
    /// 534 V): a profile with the charge of the lap's start asks the pedal
    /// 4.8 % past full throttle by the end (and on from where the motor first
    /// holds the car); with the charge along the lap, solved once again, the
    /// pedal stays within full throttle and the car ends the lap slower
    /// (34.411 m/s against 34.423).
    #[test]
    fn a_car_held_at_its_top_speed_stays_within_full_throttle() {
        let (model, parts) = fs_car();
        let p = &model.info.params;
        let (q, _) = model.books_quantities();
        let (tr, o) = (track(2000, 1e9, 1), LapOptions::default());
        let first = solve(&model, p, &parts, &tr, &o, None).unwrap();
        let past = |r: &lsim_fast::FastResult| {
            let cmd = r.channel("el_driver.cmd").unwrap();
            (pedal_short(&parts, r), cmd.iter().cloned().fold(0.0, f64::max))
        };
        let (flagged, most) = past(&drive(&model, p, &tr, &first, None, &q).unwrap());
        assert!(flagged && most > 1.04, "{most}"); // (the charge held at the start's)
        let (prof, r, n) = drive_resolving(&model, p, &parts, &tr, &first, &o, None, &q).unwrap();
        let (flagged, most) = past(&r);
        assert!(!flagged && most <= 1.0 && most > 0.999 && n == 1, "{most}, {n} times");
        assert!(prof.v.last() < first.v.last());
        assert!(prof.code[200..].iter().all(|c| *c == Code::TopSpeed));
    }

    /// The FS car with the differential open and the tyres soft (slip
    /// stiffness 3, drag 0.8): its corners' own motor cap lies well under the
    /// straight's speed (32.64 m/s; at radii 50 to 80 m 31.72 to 32.43 m/s,
    /// the tyres with 8 to 70 % of their grip left), so it brakes into them.
    fn open_soft_car() -> (Model, Parts) {
        fs_car_with(&mut |v| {
            set_all(v, "slip_stiffness", 3.0);
            set_all(v, "cd", 0.8);
            open_differential(v);
        })
    }

    fn open_differential(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) => {
                if m.get("componentDefId").is_some_and(|d| d == "mech.differential") {
                    m["parameterOverrides"]["type"] = serde_json::json!("Open");
                }
                m.values_mut().for_each(open_differential);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(open_differential),
            _ => {}
        }
    }

    /// A corner whose own motor cap the car reaches from a faster straight:
    /// it brakes into it, every stretch in it is named top speed (not
    /// cornering grip, as before 30 November 2026, checked on that code), and
    /// the energy pass drives it: held at the cap, where the motors give no
    /// torque, the pass stopped (the pedal undetermined), so the forward pass
    /// asks the motors there too.
    #[test]
    fn a_corner_at_its_own_motor_cap_is_braked_into_and_named_top_speed() {
        let (model, parts) = open_soft_car();
        let p = &model.info.params;
        let w_max = 6500.0 * std::f64::consts::PI / 30.0;
        let (q, _) = model.books_quantities();
        let o = LapOptions::default();
        for radius in [50.0, 60.0, 70.0, 80.0] {
            let tr = track(600, radius, 200);
            let prof = solve(&model, p, &parts, &tr, &o, None).unwrap();
            let (apex, straight) =
                (prof.apex[650], prof.v[..600].iter().cloned().fold(0.0, f64::max));
            assert!(straight - apex > 0.2, "{straight} against {apex} at {radius}");
            assert!(prof.code[601..799].iter().all(|c| *c == Code::TopSpeed), "{radius}");
            if radius <= 60.0 {
                assert_eq!(prof.code[599], Code::Braking, "{radius}");
            }
            assert!(prof.v[601..800].iter().all(|v| *v <= apex), "{radius}");
            let (prof, r, _) =
                drive_resolving(&model, p, &parts, &tr, &prof, &o, None, &q).unwrap();
            let w = r.channel("el_motor.w").unwrap().iter().cloned().fold(0.0, f64::max);
            assert!(w <= w_max, "{w} at {radius}");
            let t_corner = prof.t[598];
            let (from, to) = (t_corner, prof.t[799]);
            for f in r.flags.iter().filter(|f| f.t_end > from && f.t_start < to) {
                assert!(f.part != "el_driver" && f.part != "el_motor", "{radius}: {f:?}");
                let inside = prof.t.iter().filter(|t| **t > f.t_start && **t < f.t_end).count();
                assert!(inside < 2, "{radius}: {f:?}");
            }
        }
    }

    /// Whether a corner's limit is the motors' is told from the grip left
    /// under it, at every radius alike (it was told from a solve 1e-6 m/s
    /// above it, which answered or not by the solve before it, and only
    /// within 2 % of the level's top speed).
    #[test]
    fn a_corners_limit_is_the_motors_where_its_tyres_have_grip_left() {
        let (model, parts) = open_soft_car();
        for (radius, top) in [
            (30.0, false),
            (40.0, false),
            (50.0, true),
            (60.0, true),
            (70.0, true),
            (80.0, true),
            (100.0, true),
            (150.0, true),
            (200.0, true),
        ] {
            let mut car = Car::new(&model, &model.info.params, &parts, 0.0, None, 0.0).unwrap();
            let a = car.apex(1.0 / radius, 0.0);
            assert_eq!(car.apex_is_top(1.0 / radius, 0.0), top, "{radius}: {a}");
        }
    }

    /// Held just under its motor's top speed for 2 km and never over it, a
    /// car that brakes into a corner of 30 m recuperates from the first
    /// braking point, in the profile as in its energy pass. The FS car (held
    /// at 34.42 m/s: off, its motor would turn at 0.976 of the top speed, so
    /// nothing else can hold), and one of hardly any drag on stiff tyres held
    /// at 0.99994 of it, where off would hold too.
    #[test]
    fn a_car_never_past_its_top_speed_recuperates_from_the_first_braking_point() {
        for (cd, rr, c) in [(1.2, None, 20.0), (0.002, Some(0.001), 200.0)] {
            let (model, parts) = fs_car_with(&mut |v| {
                set_all(v, "cd", cd);
                set_all(v, "slip_stiffness", c);
                if let Some(x) = rr {
                    set_all(v, "rolling_resistance", x);
                }
            });
            let p = &model.info.params;
            let (q, _) = model.books_quantities();
            let (tr, o) = (track(2000, 30.0, 60), LapOptions::default());
            let prof = solve(&model, p, &parts, &tr, &o, None).unwrap();
            let (prof, r, _) =
                drive_resolving(&model, p, &parts, &tr, &prof, &o, None, &q).unwrap();
            let ch = |n: &str| r.channel(n).unwrap();
            let (t, over) = (ch("el_motor.T"), ch("el_motor.over"));
            assert!(over.iter().all(|x| *x == 0.0), "{cd}");
            let first = (1000..2000).find(|i| prof.code[*i] == Code::Braking).unwrap();
            let mut car = Car::new(&model, p, &parts, 0.0, None, 0.0).unwrap();
            let i_t = model.info.var_names.iter().position(|n| n == "el_motor.T").unwrap();
            let i_soc = model.info.y_names.iter().position(|n| n == "el_battery.soc").unwrap();
            let soc = ch("el_battery.soc");
            // (a point's recorded values are the stretch's that ends there)
            for k in first + 2..first + 8 {
                let a = (prof.v[k] * prof.v[k] - prof.v[k - 1] * prof.v[k - 1]) / 2.0;
                car.s.hold_state(i_soc, soc[k]);
                car.at(prof.v[k], a, tr.kappa[k], 0.0).unwrap();
                let mine = car.s.last_vars()[i_t];
                assert!(t[k] < -20.0, "{cd}: {} at {k}", t[k]);
                assert!((mine / t[k] - 1.0).abs() < 1e-3, "{cd}: {mine} for {} at {k}", t[k]);
            }
            for f in r.flags.iter().filter(|f| f.t_end > prof.t[1000]) {
                let inside = prof.t.iter().filter(|t| **t > f.t_start && **t < f.t_end).count();
                assert!(f.part != "el_driver" && inside < 2, "{cd}: {f:?}");
            }
        }
    }

    /// Recuperating at 0.99994 of its motor's top speed a car has two
    /// answers, the motor running (its wheels' slip takes it under its
    /// maximum) and off; what came before decides, and the solver is left
    /// where it was either way. One that was not over runs, and the off
    /// answer is not solved (most braking probes of a fast car are such).
    #[test]
    fn what_came_before_decides_between_a_running_motor_and_one_that_is_off() {
        let (model, parts) = fs_car_with(&mut |v| {
            set_all(v, "cd", 0.002);
            set_all(v, "slip_stiffness", 200.0);
            set_all(v, "rolling_resistance", 0.001);
        });
        let p = &model.info.params;
        let i = model.info.var_names.iter().position(|n| n == "el_motor.T").unwrap();
        let mut car = Car::new(&model, p, &parts, 0.0, None, 0.0).unwrap();
        let _ = car.at(35.0, 0.0, 0.0, 0.0);
        let (y, d) = (car.s.y().to_vec(), car.s.d().to_vec());
        let mut torque = |over: bool| {
            car.over = vec![over];
            car.asked = false;
            let mark = car.s.save();
            let solves = car.s.stats.solves;
            car.at(35.2694, -3.813, 0.0, 0.0).unwrap();
            assert_eq!(car.s.stats.solves - solves, 1 + usize::from(over), "{over}");
            let t = car.s.last_vars()[i];
            car.s.restore(mark);
            assert!(car.asked && car.s.y() == y && car.s.d() == d, "{over}");
            t
        };
        assert!(torque(false) < -20.0, "{}", torque(false));
        assert!((-3.0..0.0).contains(&torque(true)), "{}", torque(true));
    }

    /// The FS example's car with a second E-Motor on the front wheels through
    /// a 6.5 final drive, past its 6 500 1/min at 24 m/s.
    fn awd_car() -> (Model, Parts) {
        awd_car_with(6.5, 4.4)
    }

    /// [`awd_car`] with its final drives' ratios.
    fn awd_car_with(front: f64, rear: f64) -> (Model, Parts) {
        fs_car_with(&mut |pj| {
            let s = &mut pj["systems"][0];
            let find = |s: &serde_json::Value, id: &str| {
                s["elements"].as_array().unwrap().iter().find(|e| e["id"] == id).unwrap().clone()
            };
            for (id, of) in [
                ("el-motor-f", "el-motor"),
                ("el-fd-f", "el-final-drive"),
                ("el-diff-f", "el-diff"),
                ("el-node-fl", "el-node-rl"),
                ("el-node-fr", "el-node-rr"),
            ] {
                let mut e = find(s, of);
                e["id"] = id.into();
                e["label"] = format!("{} F", e["label"].as_str().unwrap()).into();
                if id == "el-fd-f" {
                    e["parameterOverrides"]["ratio"] = front.into();
                }
                s["elements"].as_array_mut().unwrap().push(e);
            }
            for e in s["elements"].as_array_mut().unwrap() {
                if e["id"] == "el-final-drive" {
                    e["parameterOverrides"]["ratio"] = rear.into();
                }
            }
            let c = s["connections"].as_array_mut().unwrap();
            c.retain(|c| !["c-11", "c-12"].contains(&c["id"].as_str().unwrap()));
            for (i, (a, pa, b, pb)) in [
                ("el-hvbus", "t4", "el-motor-f", "pos"),
                ("el-motor-f", "shaft", "el-fd-f", "flange_in"),
                ("el-fd-f", "flange_out", "el-diff-f", "flange_in"),
                ("el-diff-f", "flange_out_a", "el-node-fl", "f1"),
                ("el-diff-f", "flange_out_b", "el-node-fr", "f1"),
                ("el-node-fl", "f2", "el-brake-fl", "flange"),
                ("el-node-fl", "f3", "el-wheel-fl", "shaft"),
                ("el-node-fr", "f2", "el-brake-fr", "flange"),
                ("el-node-fr", "f3", "el-wheel-fr", "shaft"),
            ]
            .iter()
            .enumerate()
            {
                c.push(serde_json::json!({
                    "id": format!("c-awd-{i}"), "sourceElementId": a, "sourcePortId": pa,
                    "targetElementId": b, "targetPortId": pb
                }));
            }
            pj["dataBusConnections"].as_array_mut().unwrap().push(serde_json::json!({
                "id": "db-awd", "element1Id": "el-driver", "port1Id": "sig_traction_cmd",
                "element2Id": "el-motor-f", "port2Id": "sig_demand_in"
            }));
        })
    }

    /// A point's answer does not depend on the point solved before it, and
    /// the battery never gives it on the far side of its maximum-power point
    /// (the same power at less than half its voltage): every point of a grid
    /// after every other, the FS car's battery as it is and with eight times
    /// its resistance.
    #[test]
    fn a_point_does_not_depend_on_where_it_came_from() {
        let (model, parts) = fs_car();
        let b = &parts.batteries[0];
        let var = |n: &str| {
            let n = format!("{b}.{n}");
            model.info.var_names.iter().position(|x| *x == n).unwrap()
        };
        let (i, i_mpp) = (var("i"), var("i_mpp"));
        let r0 = model.prepared.flat.find_param(&format!("{b}.r0")).unwrap().0 as usize;
        let grid: Vec<(f64, f64)> = [1.0, 10.0, 18.0, 24.0, 28.6, 33.0]
            .iter()
            .flat_map(|v| [-20.0, -8.0, -2.0, 0.0, 2.0, 5.0, 9.0, 15.0, 30.0].map(|a| (*v, a)))
            .collect();
        for scale in [1.0, 8.0] {
            let mut p = model.info.params.clone();
            p[r0] *= scale;
            let mut car = Car::new(&model, &p, &parts, 0.0, None, 0.0).unwrap();
            let fresh = car.s.save();
            let mut first: Vec<Option<f64>> = vec![];
            for (k, from) in std::iter::once(None).chain(grid.iter().map(Some)).enumerate() {
                car.s.restore(fresh.clone());
                if let Some(&(v, a)) = from {
                    car.at(v, a, 0.0, 0.0);
                }
                let before = car.s.save();
                for (j, &(v, a)) in grid.iter().enumerate() {
                    car.s.restore(before.clone());
                    let got = car.at(v, a, 0.0, 0.0).map(|_| {
                        let vars = car.s.last_vars();
                        assert!(vars[i] <= vars[i_mpp] * (1.0 + 1e-9), "{from:?} -> {v} {a}");
                        vars[i]
                    });
                    if k == 0 {
                        first.push(got);
                    }
                    let same = match (got, first[j]) {
                        (Some(x), Some(y)) => (x - y).abs() < 1e-5 * y.abs().max(1.0),
                        (x, y) => x == y,
                    };
                    assert!(same, "r0 x {scale}: {from:?} -> {v} {a}: {got:?}, {:?}", first[j]);
                }
            }
        }
    }

    /// The most acceleration at a speed is the same whatever speed the car
    /// was asked at before, and the level's top speed whatever a run before
    /// left in the solver. (Near these cars' motors' top speeds a search took
    /// a point the solver did not reach from its last answer for the edge:
    /// 7.237 m/s² for 7.878 at 23.13 m/s on the first, 4.1735 for 4.1997 at
    /// 30.16 m/s on the second, 4.2611 for 4.3188 at 28.23 m/s on the third,
    /// whose point has to be walked to.)
    #[test]
    fn the_searches_do_not_depend_on_where_they_come_from() {
        for (front, rear) in [(6.5, 4.4), (5.0, 5.0), (5.4, 5.3)] {
            let (model, parts) = awd_car_with(front, rear);
            let p = &model.info.params;
            let new = || Car::new(&model, p, &parts, 0.0, None, 0.0).unwrap();
            let mut car = new();
            let (cap, start) = (car.v_cap, car.s.save());
            // (near the top speed as closely as the searches find it)
            let speeds: Vec<f64> = (0..=30)
                .map(|k| 10.0 + (0.999 * cap - 10.0) * k as f64 / 30.0)
                .chain((0..=24).map(|k| cap * (0.96 + 0.0395 * k as f64 / 24.0)))
                .collect();
            let mut after = |from: Option<f64>, v: f64| {
                car.s.restore(start.clone());
                car.guess = [0.0; 3];
                if let Some(v0) = from {
                    car.accel(0.0, 0.0, v0);
                }
                car.accel(0.0, 0.0, v).0
            };
            let fresh: Vec<f64> = speeds.iter().map(|v| after(None, *v)).collect();
            for share in [1.0 / cap, 0.3, 0.6, 0.7, 0.8, 0.9, 0.93, 0.97, 0.99] {
                for (v, a) in speeds.iter().zip(&fresh) {
                    let got = after(Some(share * cap), *v);
                    assert!((got - a).abs() < 1e-5, "{} -> {v}: {got}, fresh {a}", share * cap);
                }
            }
            let mut y = new().s.y().to_vec();
            let d = new().s.d().to_vec();
            for (name, x) in model.info.y_names.iter().zip(&mut y) {
                if name == "el_driver.cmd" || name.starts_with("el_motor") {
                    *x = 4e5;
                }
            }
            let car = Car::new(&model, p, &parts, 0.0, Some(&State { y, d, roots: vec![] }), 0.0)
                .unwrap();
            assert!((car.v_cap - cap).abs() < 1e-5, "{} against {cap}", car.v_cap);
        }
    }

    /// A lap that goes on from the last is driven as the two in one run: an
    /// all-wheel-drive car brakes at 6.2 m/s² (its front motor over its top
    /// speed, the rotor's inertia pushing its wheels on), and is then held at
    /// a speed near it. The acceleration jumps where the lap joins; the
    /// motor's latch must turn on or off there as it does in one run. (With
    /// the conditions not carried over it did not: at 24.00 m/s the motor ran
    /// on at 1.005 of its top speed.)
    #[test]
    fn laps_joined_where_a_latch_turns_run_as_one() {
        let (model, _) = awd_car();
        let p = &model.info.params;
        let (q, _) = model.books_quantities();
        let mk = |v: &[f64]| {
            let mut t = vec![0.0];
            for k in 1..v.len() {
                t.push(t[k - 1] + 2.0 / (v[k] + v[k - 1]));
            }
            let n = v.len() - 1;
            let tr =
                Track { kappa: vec![0.0; n + 1], sin_t: vec![0.0; n + 1], ds: 1.0, closed: false };
            let v = v.to_vec();
            (
                tr,
                Profile {
                    v,
                    t,
                    code: vec![Code::Motor; n],
                    cause: vec![Cause::None; n],
                    ..Default::default()
                },
            )
        };
        let up: Vec<f64> = (0..=300).map(|k| (100.0 + 525.0 * k as f64 / 300.0).sqrt()).collect();
        let (tu, pu) = mk(&up);
        let s0 = State::end_of(&drive(&model, p, &tu, &pu, None, &q).unwrap());
        let latch =
            |r: &lsim_fast::FastResult| *r.channel("el_motor_f.over").unwrap().last().unwrap();
        let mut decided = 0;
        for k in 0..60 {
            let hold = 23.0 + 0.025 * k as f64;
            // held at 25 m/s (the motor over), braked to `hold`, held
            let mut v = vec![25.0; 21];
            while v.last().unwrap() * v.last().unwrap() - 2.0 * 6.2 > hold * hold {
                let x: f64 = *v.last().unwrap();
                v.push((x * x - 2.0 * 6.2).sqrt());
            }
            v.push(hold);
            let cut = v.len() - 1;
            v.extend(vec![hold; 15]);
            let (tw, pw) = mk(&v);
            let whole = drive(&model, p, &tw, &pw, Some(&s0), &q).unwrap();
            let (t1, p1) = mk(&v[..=cut]);
            let first = drive(&model, p, &t1, &p1, Some(&s0), &q).unwrap();
            let (t2, p2) = mk(&v[cut..]);
            let second = drive(&model, p, &t2, &p2, Some(&State::end_of(&first)), &q).unwrap();
            assert_eq!(latch(&second), latch(&whole), "held at {hold}");
            // (without the conditions the join can leave it as it was)
            let bare = State { roots: vec![], ..State::end_of(&first) };
            let bare = drive(&model, p, &t2, &p2, Some(&bare), &q).unwrap();
            decided += usize::from(latch(&bare) != latch(&whole));
        }
        assert!(decided > 0, "no case the join decides");
    }

    fn window() -> Window {
        Window { p_deliver: 0, i_mpp: 1, i_dis_lim: 2, i_floor: 3, p_cap: 0 }
    }

    #[test]
    fn a_window_at_its_cap_is_the_power_cap() {
        assert_eq!(
            battery_cause(&window(), &[80e3, 500.0, 300.0, 400.0], &[80e3]),
            Cause::PowerCap
        );
    }

    #[test]
    fn below_its_cap_the_least_current_names_the_cause() {
        let p = [1e30];
        assert_eq!(battery_cause(&window(), &[50e3, 200.0, 300.0, 400.0], &p), Cause::MaxPower);
        assert_eq!(battery_cause(&window(), &[50e3, 500.0, 300.0, 400.0], &p), Cause::CurrentLimit);
        assert_eq!(battery_cause(&window(), &[50e3, 500.0, 300.0, 100.0], &p), Cause::SocFloor);
        // a cap far above the window is no cause
        assert_eq!(
            battery_cause(&window(), &[50e3, 200.0, 300.0, 400.0], &[80e3]),
            Cause::MaxPower
        );
    }

    #[test]
    fn a_margin_is_a_share_of_the_band() {
        assert!((margin([0.5, -1.0, 1.0], true) - 0.5).abs() < 1e-12);
        assert!((margin([-1.5, -1.0, 1.0], false) + 1.0 / 3.0).abs() < 1e-12);
        assert!(margin([0.0, 0.0, 0.0], true) >= 0.0);
    }

    #[test]
    fn lift_and_coast_marks_the_end_of_each_run_into_braking() {
        use Code::*;
        let code = vec![Motor, Motor, Motor, Motor, Braking, Braking, Corner];
        let prof = Profile {
            v: vec![10.0, 12.0, 14.0, 16.0, 18.0, 14.0, 10.0, 10.0],
            code,
            ..Default::default()
        };
        assert_eq!(coast_mask(&prof, 0.5), vec![false, false, true, true, false, false, false]);
        assert_eq!(coast_mask(&prof, 0.0), vec![false; 7]);
    }
}
