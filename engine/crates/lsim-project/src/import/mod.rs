//! Today's project JSON → one top-level [`ComponentDef`] (DESIGN.md,
//! *Project JSON → IR*).
//!
//! [`facts::read`] reduces the project to what the importer needs (merged
//! parameters with the case's values, wires and signal links across
//! sub-systems, buses, wheels, the drivelines' ratios); each part then
//! becomes a sub-component through its [`BlockMapping`] in the
//! [`Registry`] ([`standard_registry`] holds the 36 of today's library):
//! the block definition its options and wiring ask for, its parameters in
//! SI (generic: every catalogue number the definition declares, converted
//! from today's unit), and the runtime data the mapping works out (tables,
//! scale factors, start speeds).
//!
//! The importer then adds what today's engine does implicitly:
//!
//! * the vehicle: every wheel pushes the body (`road`), reads its weight
//!   and its axle's load transfer, adds its rolling resistance; the body
//!   reads the air density from the Ambient (or standard air);
//! * the driver: the vehicle's speed, the motors' generator torque at the
//!   wheels (for blending recuperation and friction brakes) and the
//!   friction brakes' capacity;
//! * electrical: a ground for every negative terminal left open and for
//!   every circuit without one (today's implicit return); a bus manager
//!   for each bus whose battery or fuel cell hands out a power window;
//! * fuel: engines and fuel cells draw from the tank, or from an
//!   inexhaustible supply without one;
//! * profiles read against distance get the distance driven;
//! * a signal link between ports of different display units carries a
//!   conversion: today's blocks pass numbers in display units, and blocks
//!   without units (Constant, PID, Lookup, Script, FMU, Traction Control,
//!   Monitor) work in those numbers, so the link converts exactly as
//!   today's numbers read.
//!
//! The [`ImportReport`] carries the channel map (today's `element:port`
//! names → flat variables, with their display units), the generated
//! definitions, the sampled blocks the host must run, and the case's run
//! settings.

pub mod facts;

use crate::ident;
use facts::{Cycle, Element, Facts};
use lsim_ir::component::build::connect;
use lsim_ir::component::{Modifier, ParamValue, SubDecl};
use lsim_ir::expr::Expr;
use lsim_ir::{ComponentDef, Diagnostic, Library, PortKind};
use lsim_lib::blocks::catalog::{self, AppUnit};
use lsim_lib::blocks::{battery, driveline, electric, engine, motor, signals, vehicle};
use lsim_lib::table::{Table1, Table2};
use lsim_lib::x::{c, n};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// What a sampled block's host runs at each tick.
#[derive(Clone, Debug, PartialEq)]
pub enum SampledKind {
    /// a Script block: today's Python `step(t, dt, inputs, state, params)`
    Script {
        /// its code
        code: String,
    },
    /// an FMU for co-simulation
    Fmu {
        /// its file
        path: String,
    },
    /// the Traction Control block (today's `traction_control`)
    TractionControl,
    /// a PID block's law (today's `ControlSlave`), at today's solver step
    /// or its Sample Time
    Pid,
    /// a Lookup block's inputs, taken at its Sample Time and held
    Hold,
}

/// Today's solver step, s (its `MAX_SUBSTEP`): the step today's engine
/// runs a PID at, and the Sample Time a PID or Lookup must exceed to be
/// held between samples.
pub const TODAY_STEP: f64 = 0.01;

/// A PID's or held Lookup's tick spacing for its Sample Time `ts`: today's
/// engine samples at its steps, at the first at or after each multiple of
/// `ts`; the host ticks at `ts` when that is a whole number of steps, else
/// at every step (and samples at those today samples at).
pub fn hold_period(ts: f64) -> f64 {
    let k = ts / TODAY_STEP;
    if ts > TODAY_STEP && (k - k.round()).abs() < 1e-9 { ts } else { TODAY_STEP }
}

/// A part as its mapping makes it.
#[derive(Clone, Debug)]
pub struct Mapped {
    /// its definition: a block in the configuration its options and wiring
    /// ask for
    pub def: ComponentDef,
    /// today's port id → the definition's port, where they differ
    pub ports: Vec<(String, String)>,
    /// values the mapping works out (tables, scale factors), as modifiers
    pub values: Vec<(String, ParamValue)>,
    /// for a sampled block: what its host runs
    pub sampled: Option<SampledKind>,
}

impl Mapped {
    fn of(def: ComponentDef) -> Mapped {
        Mapped { def, ports: vec![], values: vec![], sampled: None }
    }
    fn with(mut self, values: Vec<(String, ParamValue)>) -> Mapped {
        self.values.extend(values);
        self
    }
}

/// How one of today's block types becomes a part.
pub trait BlockMapping: Send + Sync {
    /// The part for `el`, knowing the whole project's `facts`.
    fn map(&self, el: &Element, facts: &Facts) -> Result<Mapped, String>;
}

impl<F> BlockMapping for F
where
    F: Fn(&Element, &Facts) -> Result<Mapped, String> + Send + Sync,
{
    fn map(&self, el: &Element, facts: &Facts) -> Result<Mapped, String> {
        self(el, facts)
    }
}

/// The mappings by `componentDefId`.
#[derive(Default)]
pub struct Registry {
    map: BTreeMap<String, Box<dyn BlockMapping>>,
}

impl Registry {
    /// Adds (or replaces) a mapping.
    pub fn add(&mut self, component_def_id: &str, m: Box<dyn BlockMapping>) {
        self.map.insert(component_def_id.to_string(), m);
    }

    /// A mapping.
    pub fn get(&self, component_def_id: &str) -> Option<&dyn BlockMapping> {
        self.map.get(component_def_id).map(|b| b.as_ref())
    }

    /// The block types it maps.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.map.keys().map(String::as_str)
    }
}

/// A recorded channel: its flat variable and the display unit today's
/// results give it in (`value_display = unit.from_si(value)`).
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    /// the flat variable
    pub var: String,
    /// today's display unit
    pub unit: AppUnit,
}

/// A sampled block the host must run.
#[derive(Clone, Debug)]
pub struct SampledSpec {
    /// the element's id
    pub element: String,
    /// its label
    pub label: String,
    /// its instance name in the model
    pub instance: String,
    /// what runs
    pub kind: SampledKind,
    /// its input ports, in the order the run loop hands them over
    pub inputs: Vec<String>,
    /// its output ports, in order
    pub outputs: Vec<String>,
    /// for each input, whether the project wires it (today an unwired
    /// input reads as absent)
    pub wired: Vec<bool>,
    /// its parameters as today has them (display units)
    pub params: Map<String, Value>,
    /// its tick spacing, s
    pub period: f64,
}

/// A case's kind (today's `kind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaseKind {
    /// follow the Driving Task
    #[default]
    Cycle,
    /// full throttle up to the target, then hold it
    Performance,
    /// full throttle over a distance
    Acceleration,
    /// a lap of the Race Track (today's lap solver)
    Lap,
}

/// How the case runs.
#[derive(Clone, Debug, Default)]
pub struct RunSettings {
    /// the case's id
    pub case_id: Option<String>,
    /// its name
    pub name: String,
    /// its kind
    pub kind: CaseKind,
    /// how long, s
    pub duration: f64,
    /// how often results are stored, s
    pub time_step: f64,
    /// store every Nth point
    pub output_every: usize,
    /// pacing (0: as fast as possible)
    pub realtime_factor: f64,
    /// an acceleration test: the start line and the finish (distance
    /// driven, m), and the flat variables that latch the times they are
    /// crossed
    pub timing: Option<Timing>,
}

/// An acceleration test's timing, or where a case that ends at a distance
/// (`endDistance`) ends.
#[derive(Clone, Debug)]
pub struct Timing {
    /// the start line, m
    pub start_line: f64,
    /// the finish, m from the start of the run
    pub finish: f64,
    /// the variable holding the time the start line was crossed
    pub t_start: String,
    /// the variable holding the time the finish was crossed (−1 until then)
    pub t_finish: String,
    /// the variable holding the time 100 km/h was reached (−1 until then)
    pub t_100: String,
    /// an acceleration test: its own figures (the time to the finish, the speed
    /// there) are made from it; a cycle or a performance test that ends at a
    /// distance only stops there
    pub figures: bool,
}

impl RunSettings {
    /// The output spacing, s.
    pub fn output_dt(&self) -> f64 {
        self.time_step * self.output_every.max(1) as f64
    }
}

/// What the import found besides the model.
#[derive(Debug, Default)]
pub struct ImportReport {
    /// today's channel name (`element:port`) → flat variable name
    pub channel_map: BTreeMap<String, String>,
    /// today's channel name → its variable and display unit
    pub channels: BTreeMap<String, Channel>,
    /// warnings (errors abort the import)
    pub warnings: Vec<Diagnostic>,
    /// the definitions the model uses that the library does not hold
    pub defs: Vec<ComponentDef>,
    /// the sampled blocks, in the model's order
    pub sampled: Vec<SampledSpec>,
    /// the case's settings
    pub run: RunSettings,
    /// element id → instance name
    pub instances: BTreeMap<String, String>,
    /// a lap case's model ([`ImportOptions::lap`]): the parts the lap
    /// solver reads
    pub lap: Option<LapParts>,
    /// fast mode's inverse model ([`ImportOptions::inverse`]): what it
    /// prescribes and frees, and the cycle
    pub inverse: Option<Prescribed>,
}

/// The parts of a lap case's model the lap solver (lsim-lap) reads, by
/// instance name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LapParts {
    /// the Race Track
    pub track: String,
    /// the Driver
    pub driver: String,
    /// each wheel on the Vehicle, and whether it is on the front axle
    pub wheels: Vec<(String, bool)>,
    /// the E-Motors
    pub motors: Vec<String>,
    /// the batteries
    pub batteries: Vec<String>,
}

/// What fast mode's inverse model of a drive-cycle case prescribes and
/// frees, and the speed it prescribes.
#[derive(Clone, Debug, Default)]
pub struct Prescribed {
    /// the vehicle's speed prescribed, the Driver's pedal command freed
    pub spec: lsim_ir::InverseSpec,
    /// the cycle's times, s: the Driving Task's profile points, held at
    /// its first and last value from 0 s to the case's end
    pub t: Vec<f64>,
    /// the speeds there, m/s (the profile scaled as the Driving Task
    /// scales it)
    pub v: Vec<f64>,
}

impl ImportReport {
    /// The library the model is prepared against: the standard library
    /// and the generated definitions.
    pub fn library(&self) -> Library {
        let mut lib = lsim_lib::library();
        for d in &self.defs {
            lib.add(d.clone());
        }
        lib
    }
}

/// Where drive cycles come from.
#[derive(Clone, Debug, Default)]
pub struct ImportOptions {
    /// the folder of today's bundled cycles (`<id>.csv`: `t_s`,
    /// `speed_kmh`[, `grade_pct`]); `None`: the repository's
    /// `backend/app/cycles`
    pub cycles_dir: Option<PathBuf>,
    /// fast mode's inverse model (DESIGN.md section 10): the vehicle's
    /// speed follows the cycle its Driver is given, the Driver keeps only
    /// its pedal map, the pedal command freed for the inverse model to
    /// solve for, and the parts with friction that holds a car at rest act
    /// against the prescribed motion ([`ImportReport::inverse`] says what
    /// is prescribed and freed, and gives the cycle as a trace)
    pub inverse: bool,
    /// a lap case's model (lsim-lap): fast mode's inverse model (the
    /// vehicle's speed prescribed, the Driver's pedal freed), with no
    /// Driving Task, and the lap variants of the Race Track (the curvature
    /// and grade at the point being solved), the Vehicle (the lateral load
    /// transfer, the friction ellipse) and its wheels (their lateral grip)
    pub lap: bool,
}

/// The repository's folder of bundled drive cycles.
pub fn bundled_cycles_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../backend/app/cycles")
}

/// A cycle's grade against time placed along the distance its speed
/// covers, as profile text (today's `cycles._grade_along`): from (time s,
/// speed km/h, grade %) rows, x grows by (t2 − t1)·(v1 + v2)/7.2 m a row
/// and a point is added only where it grows (standing still keeps the
/// first grade; a row with no grade reads 0 %), x rounded to the
/// millimetre as today's profile text has it (`{:.3}` rounds as Python's
/// `round(x, 3)`, ties to even). A car that lags the trace still meets
/// each hill where it is.
fn grade_along(rows: &[(f64, f64, Option<f64>)]) -> Option<String> {
    let first = rows.first()?;
    first.2?;
    let mut out = vec![(0.0, first.2.unwrap_or(0.0))];
    let mut x = 0.0;
    for w in rows.windows(2) {
        let ((t1, v1, _), (t2, v2, g2)) = (w[0], w[1]);
        x += (t2 - t1) * (v1 + v2) / 7.2;
        if x > out[out.len() - 1].0 {
            out.push((x, g2.filter(|g| *g != 0.0).unwrap_or(0.0)));
        }
    }
    Some(out.iter().map(|(x, g)| format!("{x:.3}:{g}")).collect::<Vec<_>>().join("; "))
}

/// A bundled cycle's CSV as profile text.
fn read_csv_cycle(text: &str) -> Option<Cycle> {
    let mut lines = text.lines();
    let header: Vec<String> = lines.next()?.split(',').map(|h| h.trim().to_lowercase()).collect();
    let col = |name: &str| header.iter().position(|h| h == name);
    let (t, v, g) = (col("t_s")?, col("speed_kmh"), col("grade_pct"));
    let mut speed = vec![];
    let mut rows = vec![];
    for line in lines {
        let cells: Vec<&str> = line.split(',').map(str::trim).collect();
        let num =
            |i: Option<usize>| i.and_then(|i| cells.get(i)).and_then(|s| s.parse::<f64>().ok());
        let Some(x) = num(Some(t)) else { continue };
        if let Some(y) = num(v) {
            speed.push(format!("{x}:{y}"));
            rows.push((x, y, num(g)));
        }
    }
    let join = |v: Vec<String>| (!v.is_empty()).then(|| v.join("; "));
    Some(Cycle { speed: join(speed), grade: grade_along(&rows), distance: false })
}

/// A project's own cycle (`cycles[]`, `own:…`) as profile text.
fn own_cycle(c: &Value) -> Cycle {
    let x: Vec<f64> = c["x"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
    let col = |key: &str| -> Option<String> {
        let v = c[key].as_array()?;
        let pts: Vec<String> =
            x.iter().zip(v).filter_map(|(x, y)| y.as_f64().map(|y| format!("{x}:{y}"))).collect();
        (!pts.is_empty()).then(|| pts.join("; "))
    };
    let distance = c["axis"] == "distance";
    let grade = if distance || c["grade"].as_array().is_none() {
        col("grade")
    } else {
        let at = |key: &str, i: usize| c[key].get(i).and_then(Value::as_f64);
        let rows: Vec<_> =
            (0..x.len()).filter_map(|i| Some((x[i], at("speed", i)?, at("grade", i)))).collect();
        grade_along(&rows)
    };
    Cycle { speed: col("speed"), grade, distance }
}

/// Imports a project with no case (the parts' own values, a 600 s run).
pub fn import(
    project: &Value,
    registry: &Registry,
) -> Result<(ComponentDef, ImportReport), Vec<Diagnostic>> {
    import_case(project, None, registry, &ImportOptions::default())
}

fn err(code: &str, text: impl Into<String>) -> Diagnostic {
    Diagnostic::error(code, text.into())
}

fn warning(code: &str, text: impl Into<String>) -> Diagnostic {
    Diagnostic { severity: lsim_ir::Severity::Warning, ..Diagnostic::error(code, text.into()) }
}

/// The standard library (built once).
fn standard_library() -> &'static Library {
    static LIB: std::sync::OnceLock<Library> = std::sync::OnceLock::new();
    LIB.get_or_init(lsim_lib::library)
}

/// A definition of the standard library.
fn lib_def(name: &str) -> ComponentDef {
    standard_library().components[name].clone()
}

/// The kinds whose ports carry no unit: they work in the numbers of what
/// they are wired to (today's display units).
const UNTYPED: [&str; 7] = [
    "signal.constant",
    "control.pid",
    "signal.lookup",
    "signal.script",
    "signal.fmu",
    "control.traction",
    "signal.monitor",
];

/// Imports a project for one of its cases (`None`: no case).
pub fn import_case(
    project: &Value,
    case_id: Option<&str>,
    registry: &Registry,
    opts: &ImportOptions,
) -> Result<(ComponentDef, ImportReport), Vec<Diagnostic>> {
    let case = match case_id {
        None => None,
        Some(id) => Some(
            project["cases"].as_array().into_iter().flatten().find(|c| c["id"] == id).ok_or_else(
                || vec![err("PROJECT-NO-CASE", format!("The project has no case '{id}'."))],
            )?,
        ),
    };
    let run = run_settings(case);
    if run.kind == CaseKind::Lap && !opts.lap {
        return Err(vec![err(
            "LAP-CASE",
            "A lap case is solved point by point by the lap solver (quasi-steady, not a time \
             simulation): build its lap model (ImportOptions::lap).",
        )]);
    }
    let dir = opts.cycles_dir.clone().unwrap_or_else(bundled_cycles_dir);
    let own: Vec<Value> = project["cycles"].as_array().cloned().unwrap_or_default();
    let cycles = move |id: &str| -> Option<Cycle> {
        if let Some(c) = own.iter().find(|c| c["id"] == id) {
            return Some(own_cycle(c));
        }
        let safe = id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
        if !safe {
            return None;
        }
        read_csv_cycle(&std::fs::read_to_string(dir.join(format!("{id}.csv"))).ok()?)
    };
    let mut facts = facts::read(project, case, &cycles)
        .map_err(|e| e.into_iter().map(|m| err("PROJECT", m)).collect::<Vec<_>>())?;
    facts.full_throttle = run.kind == CaseKind::Acceleration && !opts.lap;
    facts.performance = run.kind == CaseKind::Performance && !opts.lap;
    facts.inverse = opts.inverse || opts.lap;
    facts.lap = opts.lap;
    if facts.inverse {
        facts.grip_splits = facts::grip_splits(&facts)
            .map_err(|e| e.into_iter().map(|m| err("SPLIT-NO-WHEELS", m)).collect::<Vec<_>>())?;
    }
    if opts.inverse && (facts.full_throttle || facts.performance) {
        return Err(vec![err(
            "FAST-NO-CYCLE",
            format!(
                "Fast mode prescribes a drive cycle's speed; {} has none (its speed is what it \
                 measures): run it in full dynamic mode.",
                if facts.full_throttle { "an acceleration test" } else { "a performance test" }
            ),
        )]);
    }
    let mut b = Builder::new(project, &facts, run);
    b.parts(registry);
    if b.errors.is_empty() {
        b.wires();
        b.links();
        b.vehicle();
        b.driver();
        b.prescription();
        b.electrical();
        b.fuel();
        b.profiles();
        b.timing();
        b.unwired_inputs();
        b.channels();
    }
    if !b.errors.is_empty() {
        return Err(b.errors);
    }
    let Builder { top, report, .. } = b;
    Ok((top, report))
}

fn run_settings(case: Option<&Value>) -> RunSettings {
    let Some(c) = case else {
        return RunSettings {
            duration: 600.0,
            time_step: 1.0,
            output_every: 1,
            ..Default::default()
        };
    };
    let num = |k: &str, d: f64| c[k].as_f64().unwrap_or(d);
    RunSettings {
        case_id: c["id"].as_str().map(String::from),
        name: c["name"].as_str().unwrap_or("").to_string(),
        kind: match c["kind"].as_str().unwrap_or("cycle") {
            "performance" => CaseKind::Performance,
            "acceleration" => CaseKind::Acceleration,
            "lap" => CaseKind::Lap,
            _ => CaseKind::Cycle,
        },
        duration: num("duration", 600.0),
        time_step: num("timeStep", 1.0),
        output_every: c["outputEvery"].as_u64().unwrap_or(1).max(1) as usize,
        realtime_factor: num("realtimeFactor", 0.0),
        timing: None,
    }
}

/// The importer's working state.
struct Builder<'a> {
    project: &'a Value,
    facts: &'a Facts,
    top: ComponentDef,
    report: ImportReport,
    errors: Vec<Diagnostic>,
    /// element id → its mapping's port renames
    ports: BTreeMap<String, Vec<(String, String)>>,
    /// element id → its definition
    defs: BTreeMap<String, ComponentDef>,
    /// generated definitions by name
    generated: BTreeMap<String, ComponentDef>,
    /// how many helper parts of each kind so far
    counter: BTreeMap<String, usize>,
}

impl<'a> Builder<'a> {
    fn new(project: &'a Value, facts: &'a Facts, run: RunSettings) -> Self {
        let top = ComponentDef {
            name: project["id"].as_str().map(ident).unwrap_or_else(|| "project".into()),
            doc: project["name"].as_str().unwrap_or("").to_string(),
            ..Default::default()
        };
        Builder {
            project,
            facts,
            top,
            report: ImportReport { run, ..Default::default() },
            errors: vec![],
            ports: BTreeMap::new(),
            defs: BTreeMap::new(),
            generated: BTreeMap::new(),
            counter: BTreeMap::new(),
        }
    }

    /// Uses `def`: adds it to the generated definitions unless the library
    /// holds it as it is.
    fn use_def(&mut self, def: &ComponentDef) {
        if standard_library().components.get(&def.name) == Some(def) {
            return;
        }
        match self.generated.get(&def.name) {
            Some(d) if d == def => {}
            Some(_) => self.errors.push(err(
                "IMPORT-INTERNAL",
                format!("two different definitions share the name '{}'", def.name),
            )),
            None => {
                self.generated.insert(def.name.clone(), def.clone());
                self.report.defs.push(def.clone());
            }
        }
    }

    /// Adds a helper part (not one of the project's): `prefix_<k>`.
    fn helper(&mut self, prefix: &str, def: ComponentDef, values: &[(&str, f64)]) -> String {
        self.use_def(&def);
        let k = self.counter.entry(prefix.to_string()).or_insert(0);
        *k += 1;
        let name = format!("{prefix}_{k}");
        self.top.components.push(SubDecl {
            name: name.clone(),
            def: def.name.clone(),
            modifiers: values
                .iter()
                .map(|(p, v)| Modifier { param: (*p).into(), value: ParamValue::Real(c(*v)) })
                .collect(),
            label: None,
            ui_id: None,
        });
        name
    }

    fn inst(&self, el: &str) -> String {
        ident(el)
    }

    /// The definition's port for today's port of an element.
    fn port(&self, el: &str, app_port: &str) -> String {
        self.ports
            .get(el)
            .and_then(|r| r.iter().find(|(a, _)| a == app_port))
            .map(|(_, d)| d.clone())
            .unwrap_or_else(|| app_port.to_string())
    }

    fn has_port(&self, el: &str, port: &str) -> bool {
        self.defs.get(el).is_some_and(|d| d.ports.iter().any(|p| p.name == port))
    }

    /// `instance.port` of an element's port (today's id).
    fn end(&self, el: &str, app_port: &str) -> String {
        format!("{}.{}", self.inst(el), self.port(el, app_port))
    }

    fn link(&mut self, a: String, b: String) {
        self.top.connections.push(connect(&a, &b));
    }

    fn parts(&mut self, registry: &Registry) {
        let facts = self.facts;
        for el in &facts.elements {
            let Some(m) = registry.get(&el.kind) else {
                self.errors.push(err(
                    "BLOCK-NOT-MAPPED",
                    format!(
                        "'{}' is a {}, which the new engine does not model yet.",
                        el.label, el.kind
                    ),
                ));
                continue;
            };
            let mapped = match m.map(el, facts) {
                Ok(x) => x,
                Err(e) => {
                    self.errors.push(err("BLOCK", format!("'{}' ({}): {e}", el.label, el.kind)));
                    continue;
                }
            };
            let def = mapped.def;
            self.use_def(&def);
            // today's numbers, in SI, for every catalogue parameter the
            // definition declares
            let mut modifiers = vec![];
            let given: BTreeSet<&str> = mapped.values.iter().map(|(k, _)| k.as_str()).collect();
            for p in &def.params {
                if given.contains(p.name.as_str()) || catalog::param(&el.kind, &p.name).is_none() {
                    continue;
                }
                if matches!(p.default, ParamValue::Real(_))
                    && let Some(v) = el.params.get(&p.name).and_then(catalog::num)
                {
                    let si = catalog::param_unit(&el.kind, &p.name).to_si(v);
                    modifiers
                        .push(Modifier { param: p.name.clone(), value: ParamValue::Real(c(si)) });
                }
            }
            for (k, v) in mapped.values {
                modifiers.push(Modifier { param: k, value: v });
            }
            let name = self.inst(&el.id);
            if let Some(kind) = mapped.sampled {
                let ts = el.params.get("sample_time_s").and_then(catalog::num);
                // (a PID's or held Lookup's host is its part's sub-component)
                let (inputs, outputs, instance, period) = match def.components.first() {
                    Some(s) if matches!(kind, SampledKind::Pid | SampledKind::Hold) => {
                        let (i, o) = signal_ports(&standard_library().components[&s.def]);
                        (i, o, format!("{name}.{}", s.name), hold_period(ts.unwrap_or(0.0)))
                    }
                    _ => {
                        let (i, o) = signal_ports(&def);
                        let period = match ts {
                            Some(t) if t > 0.0 => t,
                            _ => TODAY_STEP,
                        };
                        (i, o, name.clone(), period)
                    }
                };
                let wired = inputs.iter().map(|p| facts.is_wired(&el.id, p)).collect();
                self.report.sampled.push(SampledSpec {
                    element: el.id.clone(),
                    label: el.label.clone(),
                    instance,
                    kind,
                    inputs,
                    outputs,
                    wired,
                    params: el.params.clone(),
                    period,
                });
            }
            self.top.components.push(SubDecl {
                name: name.clone(),
                def: def.name.clone(),
                modifiers,
                label: Some(el.label.clone()),
                ui_id: Some(el.id.clone()),
            });
            self.report.instances.insert(el.id.clone(), name);
            self.ports.insert(el.id.clone(), mapped.ports);
            self.defs.insert(el.id.clone(), def);
        }
    }

    fn wires(&mut self) {
        for (a, b) in self.facts.wires.clone() {
            for (e, p) in [&a, &b] {
                let dp = self.port(e, p);
                if !self.has_port(e, &dp) {
                    let label = &self.facts.el(e).label;
                    self.errors.push(err(
                        "PORT-NOT-MAPPED",
                        format!(
                            "Port '{p}' of '{label}' is wired, but its block has no such port."
                        ),
                    ));
                }
            }
            let (ea, eb) = (self.end(&a.0, &a.1), self.end(&b.0, &b.1));
            self.link(ea, eb);
        }
    }

    /// A port's signal unit in its definition.
    fn signal_unit(&self, el: &str, port: &str) -> Option<String> {
        let d = self.defs.get(el)?;
        d.ports.iter().find(|p| p.name == port).and_then(|p| match &p.kind {
            PortKind::Input { unit } | PortKind::Output { unit } => Some(unit.clone()),
            _ => None,
        })
    }

    /// The numbers today's port carries: its display unit, or plain numbers
    /// for a block without units.
    fn display(&self, el: &str, app_port: &str) -> AppUnit {
        let e = self.facts.el(el);
        if UNTYPED.contains(&e.kind.as_str()) {
            return AppUnit { si: "1", scale: 1.0, offset: 0.0 };
        }
        e.port_unit(app_port)
    }

    fn links(&mut self) {
        for (from, to) in self.facts.links.clone() {
            // a lap case: the Race Track sets the slope, the Road Grade
            // input is not read (today's lap mode says so)
            if self.facts.lap
                && Some(&to.0) == self.facts.vehicle.as_ref()
                && to.1 == "sig_grade_in"
            {
                continue;
            }
            let (pf, pt) = (self.port(&from.0, &from.1), self.port(&to.0, &to.1));
            let (Some(uf), Some(ut)) =
                (self.signal_unit(&from.0, &pf), self.signal_unit(&to.0, &pt))
            else {
                for (e, p, dp) in [(&from.0, &from.1, &pf), (&to.0, &to.1, &pt)] {
                    if self.signal_unit(e, dp).is_none() {
                        let label = self.facts.el(e).label.clone();
                        self.errors.push(err(
                            "PORT-NOT-MAPPED",
                            format!("Port '{p}' of '{label}' is linked, but its block has no such signal port."),
                        ));
                    }
                }
                continue;
            };
            let (ds, dt) = (self.display(&from.0, &from.1), self.display(&to.0, &to.1));
            let (a, b) = (self.end(&from.0, &from.1), self.end(&to.0, &to.1));
            if uf == ut && ds.scale == dt.scale && ds.offset == dt.offset {
                self.link(a, b);
                continue;
            }
            // y = k·u + b: the source's SI value → its display number →
            // read as the target's display number → the target's SI value
            let k = dt.scale / ds.scale;
            let off = dt.offset - dt.scale * ds.offset / ds.scale;
            let conv = lsim_lib::signal::convert(&uf, &ut);
            let h = self.helper("convert", conv, &[("k", k), ("b", off)]);
            self.link(a, format!("{h}.u"));
            self.link(format!("{h}.y"), b);
        }
    }

    /// A constant signal into `target`.
    fn constant_into(&mut self, target: String, unit: &str, value: f64) {
        let h = self.helper("constant", lsim_lib::signal::constant(unit), &[("k", value)]);
        self.link(format!("{h}.y"), target);
    }

    fn vehicle(&mut self) {
        let facts = self.facts;
        let veh = facts.vehicle.clone();
        // the air: the Ambient's density, else standard air
        if let Some(v) = &veh {
            let rho = format!("{}.rho", self.inst(v));
            match &facts.ambient {
                Some(a) => self.link(format!("{}.rho", self.inst(a)), rho),
                None => self.constant_into(rho, "kg/m3", vehicle::AIR_DENSITY),
            }
        }
        // a battery built from cells: its cells at the Ambient's temperature
        // (20 °C without one), as today's until there is a thermal model
        let packs: Vec<String> = facts
            .of_kind("battery.generic")
            .filter(|b| self.has_port(&b.id, "T_cell"))
            .map(|b| b.id.clone())
            .collect();
        for b in packs {
            let t = format!("{}.T_cell", self.inst(&b));
            match &facts.ambient {
                Some(a) => self.link(format!("{}.T_amb", self.inst(a)), t),
                None => self.constant_into(t, "K", 293.15),
            }
        }
        for cl in facts.of_kind("electric.climate") {
            let t = format!("{}.T_amb", self.inst(&cl.id));
            match &facts.ambient {
                Some(a) => self.link(format!("{}.T_amb", self.inst(a)), t),
                None => self.constant_into(t, "K", 293.15),
            }
        }
        // fast mode: a locked or limited-slip differential's wheels' grip
        for (d, (a, b)) in &facts.grip_splits {
            let di = self.inst(d);
            self.link(format!("{}.f_grip", self.inst(a)), format!("{di}.g_a"));
            self.link(format!("{}.f_grip", self.inst(b)), format!("{di}.g_b"));
        }
        let Some(v) = veh else { return };
        let vi = self.inst(&v);
        let wheels: Vec<String> = facts.of_kind("propulsion.wheel").map(|w| w.id.clone()).collect();
        for w in &wheels {
            if !self.has_port(w, "road") {
                continue;
            }
            let wi = self.inst(w);
            self.link(format!("{vi}.road"), format!("{wi}.road"));
            self.link(format!("{vi}.w_n"), format!("{wi}.w_n"));
            let front = facts.wheels.get(w).is_none_or(|s| s.front);
            let df = if front { "df_front" } else { "df_rear" };
            self.link(format!("{vi}.{df}"), format!("{wi}.df"));
        }
        if facts.lap {
            // the Race Track's curvature and grade, the lateral load
            // transfer to each wheel, the share of grip the corner leaves,
            // and the wheels' lateral grip back to the Vehicle
            if let Some(t) = facts.of_kind("track.lap").next().map(|t| t.id.clone()) {
                let ti = self.inst(&t);
                self.link(format!("{ti}.kappa"), format!("{vi}.kappa"));
                self.link(format!("{ti}.grade"), format!("{vi}.grade_lap"));
            }
            let on: Vec<String> =
                wheels.iter().filter(|w| self.has_port(w, "dlat")).cloned().collect();
            for w in &on {
                let wi = self.inst(w);
                let front = facts.wheels.get(w).is_none_or(|s| s.front);
                let d = if front { "dlat_front" } else { "dlat_rear" };
                self.link(format!("{vi}.{d}"), format!("{wi}.dlat"));
                self.link(format!("{vi}.left"), format!("{wi}.left"));
            }
            if on.is_empty() {
                self.constant_into(format!("{vi}.lat_grip"), "N", 0.0);
            } else {
                let add = lsim_lib::signal::add("N", on.len());
                let h = self.helper("sum_lat", add, &[]);
                for (k, w) in on.iter().enumerate() {
                    self.link(format!("{}.f_lat", self.inst(w)), format!("{h}.u{}", k + 1));
                }
                self.link(format!("{h}.y"), format!("{vi}.lat_grip"));
            }
        }
        if self.has_port(&v, "f_rr") {
            let on: Vec<String> =
                wheels.iter().filter(|w| self.has_port(w, "road")).cloned().collect();
            if on.is_empty() {
                self.constant_into(format!("{vi}.f_rr"), "N", 0.0);
            } else {
                let add = lsim_lib::signal::add("N", on.len());
                let h = self.helper("sum_rr", add, &[]);
                for (k, w) in on.iter().enumerate() {
                    self.link(format!("{}.f_rr", self.inst(w)), format!("{h}.u{}", k + 1));
                }
                self.link(format!("{h}.y"), format!("{vi}.f_rr"));
            }
        }
    }

    fn driver(&mut self) {
        let facts = self.facts;
        let Some(d) = facts.driver.clone() else { return };
        if facts.full_throttle {
            return;
        }
        let di = self.inst(&d);
        match &facts.vehicle {
            Some(v) => self.link(format!("{}.sig_speed", self.inst(v)), format!("{di}.v_vehicle")),
            None => self.constant_into(format!("{di}.v_vehicle"), "m/s", 0.0),
        }
        // the motors' generator torque at the wheels: each motor's limit ×
        // its speed per wheel speed (gearboxes in their current gear) ÷ the
        // efficiency of the way down (today's t_motor_cap)
        let mut terms: Vec<(String, f64, Vec<String>)> = vec![];
        for m in facts.of_kind("motor.emotor") {
            let Some(k) = facts.kin_of(&m.id, "shaft") else { continue };
            let mut gbs = k.gearboxes.clone();
            gbs.sort();
            gbs.dedup();
            let fixed: f64 =
                gbs.iter().map(|g| facts::default_ratio(facts.el(g))).product::<f64>().max(1e-12);
            terms.push((m.id.clone(), k.speed.abs() / fixed / k.eff.max(1e-3), gbs));
        }
        if terms.is_empty() {
            self.constant_into(format!("{di}.regen_cap"), "N.m", 0.0);
        } else {
            let all_gbs: Vec<String> = {
                let mut v: Vec<String> = terms.iter().flat_map(|t| t.2.clone()).collect();
                v.sort();
                v.dedup();
                v
            };
            // each blended motor's share of its command its supply allows,
            // for the friction brakes to take what it cuts (a motor is
            // blended only with friction brakes: its mapping)
            let cut: Vec<bool> = terms.iter().map(|t| self.has_port(&t.0, "k_supply")).collect();
            let def = regen_cap(&terms, &all_gbs, &cut);
            let values: Vec<(String, f64)> =
                terms.iter().enumerate().map(|(i, t)| (format!("k{}", i + 1), t.1)).collect();
            let vals: Vec<(&str, f64)> = values.iter().map(|(a, b)| (a.as_str(), *b)).collect();
            let h = self.helper("regen_cap", def, &vals);
            for (i, t) in terms.iter().enumerate() {
                self.link(format!("{}.t_regen", self.inst(&t.0)), format!("{h}.t{}", i + 1));
            }
            for (j, g) in all_gbs.iter().enumerate() {
                self.link(format!("{}.ratio_now", self.inst(g)), format!("{h}.r{}", j + 1));
            }
            self.link(format!("{h}.y"), format!("{di}.regen_cap"));
            if cut.iter().any(|x| *x) {
                for (i, t) in terms.iter().enumerate().filter(|(i, _)| cut[*i]) {
                    self.link(format!("{}.k_supply", self.inst(&t.0)), format!("{h}.f{}", i + 1));
                }
                self.link(format!("{h}.cut"), format!("{di}.regen_cut"));
            }
        }
        // the friction brakes' torque at the wheels at a full command
        let fr_cap: f64 = facts
            .of_kind("mech.brake")
            .map(|b| {
                let m = facts.kin_of(&b.id, "flange").map(|k| k.speed.abs()).unwrap_or(1.0);
                b.num("max_torque_Nm", 0.0).max(0.0) * m
            })
            .sum();
        if let Some(s) = self.top.components.iter_mut().find(|s| s.name == di) {
            s.modifiers
                .push(Modifier { param: "fr_cap".into(), value: ParamValue::Real(c(fr_cap)) });
        }
        // fast mode: the pedal command's source, which the inverse model
        // removes (its command is then solved for)
        if facts.inverse {
            let h = self.helper("pedal", lsim_lib::signal::constant("1"), &[("k", 0.0)]);
            self.link(format!("{h}.y"), format!("{di}.sig_cmd_in"));
        }
    }

    /// Fast mode's inverse model: the vehicle's speed follows the Driving
    /// Task its Driver is given, the Driver's pedal command is freed.
    fn prescription(&mut self) {
        let facts = self.facts;
        if !facts.inverse {
            return;
        }
        if facts.lap {
            // the lap solver sets the speed and its derivative point by point
            let (Some(d), Some(veh)) = (facts.driver.clone(), facts.vehicle.clone()) else {
                return self.errors.push(err(
                    "LAP-PARTS",
                    "A lap case needs a Vehicle and a Driver.".to_string(),
                ));
            };
            if facts.of_kind("track.lap").next().is_none() {
                return self
                    .errors
                    .push(err("LAP-PARTS", "A lap case needs a Race Track.".to_string()));
            }
            self.errors.extend(lap_slip_errors(facts, &veh));
            // the speed, and the Race Track's curvature and grade where the
            // car is: inputs freed from the constants that feed them, and
            // prescribed as the speed is (point by point, or along the lap)
            let ti = self.inst(&facts.of_kind("track.lap").next().unwrap().id.clone());
            let mut freed = vec![format!("{}.sig_cmd_in", self.inst(&d))];
            for (q, unit) in [("kappa_in", "1/m"), ("grade_in", "1")] {
                self.constant_into(format!("{ti}.{q}"), unit, 0.0);
                freed.push(format!("{ti}.{q}"));
            }
            let spec = lsim_ir::InverseSpec {
                prescribed: vec![
                    format!("{}.v", self.inst(&veh)),
                    format!("{ti}.kappa_in"),
                    format!("{ti}.grade_in"),
                ],
                freed,
            };
            self.report.inverse = Some(Prescribed { spec, t: vec![0.0, 1.0], v: vec![0.0, 0.0] });
            let track = facts.of_kind("track.lap").next().map(|t| t.id.clone()).unwrap_or_default();
            let insts = |kind: &str| -> Vec<String> {
                facts.of_kind(kind).map(|e| e.id.clone()).collect::<Vec<_>>()
            };
            let wheels = facts
                .of_kind("propulsion.wheel")
                .filter_map(|w| facts.wheels.get(&w.id).map(|s| (w.id.clone(), s.front)))
                .collect::<Vec<_>>();
            self.report.lap = Some(LapParts {
                track: self.inst(&track),
                driver: self.inst(&d),
                wheels: wheels.into_iter().map(|(w, f)| (self.inst(&w), f)).collect(),
                motors: insts("motor.emotor").iter().map(|m| self.inst(m)).collect(),
                batteries: insts("battery.generic").iter().map(|b| self.inst(b)).collect(),
            });
            return;
        }
        let fail = |b: &mut Self, m: String| b.errors.push(err("FAST-NO-CYCLE", m));
        let (Some(d), Some(veh)) = (facts.driver.clone(), facts.vehicle.clone()) else {
            return fail(
                self,
                "Fast mode prescribes the Vehicle's speed from the cycle its Driver follows; \
                 the project needs a Vehicle and a Driver."
                    .into(),
            );
        };
        let driver = facts.el(&d).label.clone();
        let task = facts
            .links
            .iter()
            .find(|(_, to)| to.0 == d && to.1 == "sig_target_in")
            .map(|(from, _)| from.0.clone())
            .filter(|t| facts.el(t).kind == "signal.driving_task");
        let Some(task) = task else {
            return fail(
                self,
                format!(
                    "Fast mode prescribes the speed of the Driving Task '{driver}' follows, but \
                     its Target Speed is not linked to a Driving Task."
                ),
            );
        };
        // the pedal must reach the drive through the equations: a sampled
        // block (a Script, an FMU, a Traction Control) that reads it acts
        // only at its ticks, on what it read then, so no pedal computed
        // back from the motion now moves the car now
        let sampled =
            facts.links.iter().filter(|(from, _)| from.0 == d).map(|(_, to)| facts.el(&to.0)).find(
                |e| matches!(e.kind.as_str(), "signal.script" | "signal.fmu" | "control.traction"),
            );
        if let Some(e) = sampled {
            let mut diag = err(
                "FAST-SAMPLED-CONTROL",
                format!(
                    "Fast mode solves the pedal of '{driver}' from the drive cycle, but '{}' reads \
                     it: a sampled block acts only at its ticks, on what it read then, so the \
                     pedal cannot be worked out back from the motion. Run this case in full \
                     dynamic mode.",
                    e.label
                ),
            );
            diag.parts = vec![self.inst(&e.id)];
            self.errors.push(diag);
            return;
        }
        let el = facts.el(&task);
        let label = el.label.clone();
        let table = Table1::from_profile(text(el, "profile", "")).scaled(1.0, 1.0 / 3.6);
        let (_, steps) = table.split_steps();
        let why = if text(el, "mode", "time") == "distance" {
            Some("it reads its profile along the distance driven, not along time")
        } else if catalog::flag(&el.params, "repeat", false) {
            Some("it repeats its profile")
        } else if !steps.is_empty() {
            Some("its profile jumps (a speed step needs an infinite force)")
        } else if table.x.len() < 2 {
            Some("its profile has fewer than two points")
        } else {
            None
        };
        if let Some(why) = why {
            return fail(
                self,
                format!(
                    "Fast mode cannot prescribe the speed of the Driving Task '{label}': {why}."
                ),
            );
        }
        let scale = el.num("scale_pct", 100.0) / 100.0;
        let mut t = table.x.clone();
        let mut v: Vec<f64> = table.y.iter().map(|y| y * scale).collect();
        // held at its ends, as the Driving Task holds them
        let end = self.report.run.duration;
        if t[0] > 0.0 {
            t.insert(0, 0.0);
            v.insert(0, v[0]);
        }
        if end > t[t.len() - 1] {
            t.push(end);
            v.push(v[v.len() - 1]);
        }
        let spec = lsim_ir::InverseSpec {
            prescribed: vec![format!("{}.v", self.inst(&veh))],
            freed: vec![format!("{}.sig_cmd_in", self.inst(&d))],
        };
        self.report.inverse = Some(Prescribed { spec, t, v });
    }

    fn electrical(&mut self) {
        let facts = self.facts;
        // every electrical port, and which are wired
        let mut ports: Vec<(String, String)> = vec![];
        for el in &facts.elements {
            let Some(d) = self.defs.get(&el.id) else { continue };
            for p in &d.ports {
                if matches!(&p.kind, PortKind::Physical { connector } if connector == "Pin") {
                    ports.push((el.id.clone(), p.name.clone()));
                }
            }
        }
        // a ground for every negative terminal left open (today's implicit
        // return)
        let mut grounds: Vec<String> = vec![];
        for (e, p) in &ports {
            let kind = facts.el(e).kind.as_str();
            if kind == "boundary.ground" || facts.is_wired(e, p) {
                continue;
            }
            if p == "neg" || p.ends_with("_neg") {
                let g = self.helper("ground", lib_def("Electrical.Ground"), &[]);
                self.link(format!("{}.{p}", self.inst(e)), format!("{g}.p"));
                grounds.push(e.clone());
            }
        }
        // a circuit with no ground: one at its source's negative terminal
        let mut parent: BTreeMap<String, String> = BTreeMap::new();
        fn find(p: &mut BTreeMap<String, String>, x: &str) -> String {
            let mut r = x.to_string();
            while let Some(q) = p.get(&r).cloned() {
                if q == r {
                    break;
                }
                r = q;
            }
            r
        }
        let union = |p: &mut BTreeMap<String, String>, a: &str, b: &str| {
            let (ra, rb) = (find(p, a), find(p, b));
            if ra != rb {
                p.insert(ra, rb);
            }
        };
        let elec: BTreeSet<String> = ports.iter().map(|(e, _)| e.clone()).collect();
        for e in &elec {
            parent.entry(e.clone()).or_insert(e.clone());
        }
        for (a, b) in &facts.wires {
            if elec.contains(&a.0) && elec.contains(&b.0) {
                union(&mut parent, &a.0, &b.0);
            }
        }
        let mut grounded: BTreeSet<String> = BTreeSet::new();
        for e in &elec {
            if facts.el(e).kind == "boundary.ground" || grounds.contains(e) {
                grounded.insert(find(&mut parent, e));
            }
        }
        for e in &elec {
            let r = find(&mut parent, e);
            if grounded.contains(&r) {
                continue;
            }
            let neg = ["neg", "a_neg", "b_neg"].into_iter().find(|p| self.has_port(e, p));
            if let Some(p) = neg {
                let g = self.helper("ground", lib_def("Electrical.Ground"), &[]);
                self.link(format!("{}.{p}", self.inst(e)), format!("{g}.p"));
                grounded.insert(r);
            }
        }
        // a bus manager on every bus whose source hands out a window; a
        // DC-DC converter at its power setpoint (setpoint mode) is a
        // consumer of its input bus and an inflow of its output bus; one
        // holding its output voltage is the source of its output bus, and
        // on its input bus a consumer (what its output bus's consumers ask)
        // and a motor (what its output bus's motors ask), as today's source
        // tree counts the loads behind it
        let dcdcs = |port: &str| -> Vec<String> {
            facts
                .of_kind("controller.dcdc")
                .map(|e| e.id.clone())
                .filter(|d| self.has_port(d, port))
                .collect()
        };
        let (at_setpoint, holding) = (dcdcs("p_set"), dcdcs("p_request"));
        let on = |list: &[String], port: &str, bus: &facts::Bus| -> Vec<String> {
            let on = |d: &&String| bus.members.iter().any(|(e, p)| e == *d && p == port);
            list.iter().filter(on).cloned().collect()
        };
        let mut asked: Vec<String> = vec![];
        for bus in facts.buses.iter().filter(|b| b.windowed()) {
            let (src, kind) = bus.source.clone().expect("a windowed bus has a source");
            let mut consumers: Vec<String> =
                bus.consumers.iter().filter(|c| self.has_port(c, "served")).cloned().collect();
            consumers.extend(on(&at_setpoint, "a_pos", bus));
            consumers.extend(on(&holding, "a_pos", bus));
            let mut motors: Vec<String> =
                bus.motors.iter().filter(|m| self.has_port(m, "p_hi")).cloned().collect();
            motors.extend(on(&holding, "a_pos", bus));
            let inflows = on(&at_setpoint, "b_pos", bus);
            if consumers.is_empty() && motors.is_empty() && inflows.is_empty() {
                continue;
            }
            // what the bus's loads use now: motors, consumers, converters drawing from it
            let mut uses: Vec<String> = vec![];
            if !inflows.is_empty() {
                let i = |e: &String| self.inst(e);
                uses.extend(bus.motors.iter().map(|m| format!("{}.sig_elec_power", i(m))));
                uses.extend(bus.consumers.iter().map(|c| format!("{}.sig_power", i(c))));
                for d in facts.of_kind("controller.dcdc") {
                    if bus.members.iter().any(|(e, p)| *e == d.id && p == "a_pos") {
                        uses.push(format!("{}.sig_power_in", i(&d.id)));
                    }
                }
            }
            let fed = kind == "controller.dcdc";
            let def = if fed {
                electric::bus_manager_asking(motors.len(), consumers.len())
            } else {
                electric::bus_manager_fed(motors.len(), consumers.len(), inflows.len(), uses.len())
            };
            let h = self.helper("bus", def, &[]);
            let si = self.inst(&src);
            self.link(format!("{si}.p_deliver"), format!("{h}.p_deliver"));
            if fed {
                self.link(format!("{h}.ask_fixed"), format!("{si}.ask_fixed"));
                self.link(format!("{h}.ask_motors"), format!("{si}.ask_motors"));
                asked.push(src.clone());
            }
            if kind == "battery.generic" {
                self.link(format!("{si}.p_absorb"), format!("{h}.p_absorb"));
            } else {
                self.constant_into(format!("{h}.p_absorb"), "W", 0.0);
            }
            for (k, cid) in consumers.iter().enumerate() {
                let ci = self.inst(cid);
                self.link(format!("{ci}.p_dem"), format!("{h}.p_dem{}", k + 1));
                self.link(format!("{h}.served"), format!("{ci}.served"));
            }
            for (k, mid) in motors.iter().enumerate() {
                let mi = self.inst(mid);
                self.link(format!("{mi}.p_request"), format!("{h}.p_req{}", k + 1));
                self.link(format!("{h}.p_hi{}", k + 1), format!("{mi}.p_hi"));
                // (a converter passes nothing back to its input bus)
                if !holding.contains(mid) {
                    self.link(format!("{h}.p_lo{}", k + 1), format!("{mi}.p_lo"));
                }
            }
            for (j, d) in inflows.iter().enumerate() {
                let di = self.inst(d);
                self.link(format!("{di}.p_set"), format!("{h}.p_in{}", j + 1));
                self.link(format!("{h}.absorb{}", j + 1), format!("{di}.absorb"));
            }
            for (u, from) in uses.into_iter().enumerate() {
                self.link(from, format!("{h}.p_use{}", u + 1));
            }
        }
        // a converter at its setpoint drawing from a voltage source: served in full
        for d in facts.of_kind("controller.dcdc") {
            let input = facts.bus_of(&d.id, "a_pos");
            if self.has_port(&d.id, "p_set") && !input.is_some_and(facts::Bus::windowed) {
                self.constant_into(format!("{}.served", self.inst(&d.id)), "1", 1.0);
            }
        }
        for d in &holding {
            let di = self.inst(d);
            // one holding its voltage with no window on its input: a voltage
            // source grants all it asks; nothing (its input open) grants nothing
            let input = facts.bus_of(d, "a_pos");
            if !input.is_some_and(facts::Bus::windowed) {
                let vs = input
                    .and_then(|b| b.source.as_ref())
                    .is_some_and(|s| s.1 == "electric.voltage_source");
                self.constant_into(format!("{di}.served"), "1", if vs { 1.0 } else { 0.0 });
                self.constant_into(
                    format!("{di}.p_hi"),
                    "W",
                    if vs { electric::BIG_W } else { 0.0 },
                );
            }
            // nothing on its output bus asks anything of it
            if !asked.contains(d) {
                self.constant_into(format!("{di}.ask_fixed"), "W", 0.0);
                self.constant_into(format!("{di}.ask_motors"), "W", 0.0);
            }
            if self.has_port(d, "sig_setpoint_in") {
                let label = &facts.el(d).label;
                self.report.warnings.push(warning(
                    "DCDC-SETPOINT-IGNORED",
                    format!(
                        "The Power Setpoint linked to '{label}' is ignored: with no battery on its \
                         output bus it holds its output voltage, and delivers what that bus takes."
                    ),
                ));
            }
        }
    }

    fn fuel(&mut self) {
        let facts = self.facts;
        for (kind, port, mass, tank) in [
            ("engine.combustion", "fuel", "fuel_mass", facts.fuel_tank.clone()),
            ("fuelcell.stack", "h2", "h2_mass", facts.h2_tank.clone()),
        ] {
            for e in facts.of_kind(kind) {
                let ei = self.inst(&e.id);
                match &tank {
                    Some(t) => {
                        let ti = self.inst(t);
                        self.link(format!("{ei}.{port}"), format!("{ti}.fuel"));
                        self.link(format!("{ti}.sig_mass"), format!("{ei}.{mass}"));
                    }
                    None => {
                        let lhv = if kind == "fuelcell.stack" {
                            engine::H2_LHV
                        } else {
                            engine::FUEL_LHV
                        };
                        let h = self.helper("supply", engine::supply(), &[("LHV", lhv)]);
                        self.link(format!("{ei}.{port}"), format!("{h}.fuel"));
                    }
                }
            }
        }
    }

    fn profiles(&mut self) {
        let facts = self.facts;
        for e in facts.of_kind("signal.driving_task").chain(facts.of_kind("signal.road_profile")) {
            if !self.has_port(&e.id, "x_in") || facts.is_wired(&e.id, "sig_distance_in") {
                continue;
            }
            let x = format!("{}.x_in", self.inst(&e.id));
            match &facts.vehicle {
                Some(v) => self.link(format!("{}.sig_distance", self.inst(v)), x),
                None => self.constant_into(x, "m", 0.0),
            }
        }
    }

    fn timing(&mut self) {
        let Some(case) = self.report.run.case_id.clone() else { return };
        let c = self.project["cases"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|x| x["id"] == case.as_str())
            .cloned()
            .unwrap_or_default();
        let start = c["startLine"].as_f64().unwrap_or(0.0).max(0.0);
        let Some(dist) = c["endDistance"].as_f64().filter(|d| *d > 0.0) else { return };
        let Some(v) = self.facts.vehicle.clone() else { return };
        let h = self.helper(
            "timing",
            finish_line(),
            &[("start_line", start), ("finish", start + dist)],
        );
        self.link(format!("{}.sig_distance", self.inst(&v)), format!("{h}.d"));
        self.link(format!("{}.sig_speed", self.inst(&v)), format!("{h}.v"));
        self.report.run.timing = Some(Timing {
            start_line: start,
            finish: start + dist,
            t_start: format!("{h}.t_start"),
            t_finish: format!("{h}.t_finish"),
            t_100: format!("{h}.t_100"),
            figures: self.report.run.kind == CaseKind::Acceleration,
        });
    }

    /// Every signal input nothing drives reads 0 in its unit (today an
    /// unwired input reads as absent, and its block takes 0).
    fn unwired_inputs(&mut self) {
        let driven: BTreeSet<String> =
            self.top.connections.iter().flat_map(|c| [c.a.clone(), c.b.clone()]).collect();
        let mut todo: Vec<(String, String)> = vec![];
        for s in &self.top.components {
            let def = self
                .generated
                .get(&s.def)
                .cloned()
                .or_else(|| standard_library().components.get(&s.def).cloned());
            let Some(def) = def else { continue };
            for p in &def.ports {
                if let PortKind::Input { unit } = &p.kind {
                    let end = format!("{}.{}", s.name, p.name);
                    if !driven.contains(&end) {
                        todo.push((end, unit.clone()));
                    }
                }
            }
        }
        for (end, unit) in todo {
            self.constant_into(end, &unit, 0.0);
        }
    }

    fn channels(&mut self) {
        let facts = self.facts;
        for el in &facts.elements {
            let Some(def) = self.defs.get(&el.id) else { continue };
            let mut ids: Vec<String> = catalog::block(&el.kind)
                .and_then(|b| b["ports"].as_array())
                .into_iter()
                .flatten()
                .filter(|p| p["kind"] == "signal")
                .filter_map(|p| p["id"].as_str().map(String::from))
                .collect();
            ids.extend(el.dynamic_ports.iter().filter_map(|p| p["id"].as_str().map(String::from)));
            for app in ids {
                let dp = self.port(&el.id, &app);
                if !def
                    .ports
                    .iter()
                    .any(|p| p.name == dp && !matches!(p.kind, PortKind::Physical { .. }))
                {
                    continue;
                }
                let key = format!("{}:{app}", el.id);
                let var = format!("{}.{dp}", self.inst(&el.id));
                let unit = self.display(&el.id, &app);
                self.report.channel_map.insert(key.clone(), var.clone());
                self.report.channels.insert(key, Channel { var, unit });
            }
        }
    }
}

/// A sampled definition's signal ports: (inputs, outputs) in order.
fn signal_ports(def: &ComponentDef) -> (Vec<String>, Vec<String>) {
    let mut i = vec![];
    let mut o = vec![];
    for p in &def.ports {
        match p.kind {
            PortKind::Input { .. } => i.push(p.name.clone()),
            PortKind::Output { .. } => o.push(p.name.clone()),
            _ => {}
        }
    }
    (i, o)
}

/// The motors' generator torque at the wheels, for the driver's blending:
/// y = Σ k_m · t_m · Π (current ratio of each gearbox below motor m); and
/// of it, what the supplies of the windowed motors (`cut[m]`) cut back:
/// cut = Σ (1 − f_m) · (its term), f_m the share of its command its supply
/// allows, taken as 1 within 1e-12 of it (so that the cut is exactly 0
/// where nothing is cut: the solved share is 1 only to round-off).
fn regen_cap(
    terms: &[(String, f64, Vec<String>)],
    gearboxes: &[String],
    cut: &[bool],
) -> ComponentDef {
    use lsim_lib::x::{input, ite, lt, noev, output, p};
    let mut ports = vec![];
    let mut params = vec![];
    let mut sum: Option<Expr> = None;
    let mut cut_sum: Option<Expr> = None;
    let mut fp: Vec<f64> = vec![terms.len() as f64, gearboxes.len() as f64];
    for (i, t) in terms.iter().enumerate() {
        ports.push(input(&format!("t{}", i + 1), "N.m", "a motor's generator torque limit"));
        params.push(p(
            &format!("k{}", i + 1),
            "1",
            1.0,
            "its speed per wheel speed over its way's efficiency",
        ));
        let mut e = n(&format!("k{}", i + 1)) * n(&format!("t{}", i + 1));
        for g in &t.2 {
            let j = gearboxes.iter().position(|x| x == g).expect("listed") + 1;
            e = e * n(&format!("r{j}"));
            fp.extend([i as f64, j as f64]);
        }
        if cut[i] {
            let f = n(&format!("f{}", i + 1));
            ports.push(input(&format!("f{}", i + 1), "1", "its share its supply allows"));
            let short = ite(noev(lt(f.clone(), c(1.0 - 1e-12))), c(1.0) - f, c(0.0));
            let ec = short * e.clone();
            cut_sum = Some(match cut_sum {
                None => ec,
                Some(s) => s + ec,
            });
            fp.push(-(i as f64) - 1.0);
        }
        sum = Some(match sum {
            None => e,
            Some(s) => s + e,
        });
    }
    for j in 1..=gearboxes.len() {
        ports.push(input(&format!("r{j}"), "1", "a gearbox's current ratio"));
    }
    ports.push(output("y", "N.m", "the motors' generator torque at the wheels"));
    let mut equations = vec![];
    if let Some(s) = cut_sum {
        ports.push(output("cut", "N.m", "what their supplies cut back of it"));
        equations.push(lsim_ir::component::build::eq(n("cut"), s, "Σ (1 − f)·k·t·ratios"));
    }
    ComponentDef {
        name: format!("Import.RegenCap_{}", lsim_lib::signal::fingerprint(fp)),
        doc: "The motors' generator torque at the wheels (the driver's blending).".into(),
        ports,
        params,
        equations: [lsim_ir::component::build::eq(n("y"), sum.unwrap_or(c(0.0)), "Σ k·t·ratios")]
            .into_iter()
            .chain(equations)
            .collect(),
        ..Default::default()
    }
}

/// An acceleration test's timing: the times the distance driven passes the
/// start line and the finish (−1 until then).
fn finish_line() -> ComponentDef {
    use lsim_lib::x::{discrete, ge, input, p, time, when};
    ComponentDef {
        name: "Import.FinishLine".into(),
        doc: "An acceleration test's timing: when the start line and the finish are passed.".into(),
        ports: vec![input("d", "m", "the distance driven"), input("v", "m/s", "the speed")],
        params: vec![
            p("start_line", "m", 0.0, "the start line"),
            p("finish", "m", 75.0, "the finish, from the start of the run"),
            p("v100", "m/s", 100.0 / 3.6, "100 km/h"),
        ],
        vars: vec![
            discrete("t_start", "s", -1.0, "when the start line was passed"),
            discrete("t_finish", "s", -1.0, "when the finish was passed"),
            discrete("t_100", "s", -1.0, "when 100 km/h was reached"),
        ],
        equations: vec![
            when(ge(n("d"), n("start_line")), &[("t_start", time())], "it passes the start line"),
            when(ge(n("d"), n("finish")), &[("t_finish", time())], "it passes the finish"),
            when(ge(n("v"), n("v100")), &[("t_100", time())], "it reaches 100 km/h"),
        ],
        ..Default::default()
    }
}

// ---- the mappings ------------------------------------------------------

/// The wheels a lap cannot solve: where the friction coefficient reaches the
/// slip stiffness, the tyre reaches its grip only at a slip of 100 % or more,
/// and a braked wheel's speed `v·(1 + slip)` would be 0 or below, where its
/// slip loss is no longer force × slip × speed (slip stiffness 1.9, μ 2: the
/// wheel stands with 16.7 kW booked for 15.5 kW lost, the books 2.1 kJ off).
/// μ is taken at its highest over the loads a wheel can have: none, and the
/// vehicle's whole weight.
fn lap_slip_errors(f: &Facts, vehicle: &str) -> Vec<Diagnostic> {
    let weight = f.el(vehicle).num("mass_kg", 1800.0) * vehicle::GRAVITY;
    f.of_kind("propulsion.wheel")
        .filter_map(|w| {
            let side = f.wheels.get(&w.id)?;
            let (mu, c) = (w.num("mu", 1.0).max(0.0), w.num("slip_stiffness", 10.0).max(0.1));
            let per_n = w.num("mu_load_sensitivity_per_kN", 0.0) / 1e3;
            let nominal = w.num("mu_nominal_load_N", 0.0);
            let fz0 = if nominal > 0.0 { nominal } else { side.share * weight };
            let most = mu.max(mu - per_n * fz0).max(mu + per_n * (weight - fz0));
            (most >= c).then(|| {
                err(
                    "LAP-SLIP",
                    format!(
                        "'{}': its Friction Coefficient μ reaches {most:.3} and its Slip \
                         Stiffness is {c:.3}: it would reach its grip only at a slip of 100 % or \
                         more, which a lap case cannot solve. Give it a Slip Stiffness above its \
                         μ.",
                        w.label
                    ),
                )
            })
        })
        .collect()
}

/// A wheel's side in a lap case: its axle's wheels in project order, the
/// first half each pair's outer wheel (+1: it takes the load), the second
/// half the inner ones (−1), a wheel left in the middle neither (today's
/// LapRun pairs).
fn lap_side(id: &str, f: &Facts) -> f64 {
    let Some(me) = f.wheels.get(id) else { return 0.0 };
    let axle: Vec<&str> = f
        .of_kind("propulsion.wheel")
        .filter(|w| f.wheels.get(&w.id).is_some_and(|s| s.front == me.front))
        .map(|w| w.id.as_str())
        .collect();
    let k = axle.len() / 2;
    match axle.iter().position(|w| *w == id) {
        Some(i) if i < k => 1.0,
        Some(i) if i >= axle.len() - k => -1.0,
        _ => 0.0,
    }
}

fn wired(el: &Element, f: &Facts, port: &str) -> bool {
    f.is_wired(&el.id, port)
}

fn table1(el: &Element, key: &str) -> Result<Table1, String> {
    Table1::from_json(el.params.get(key).ok_or(format!("no table '{key}'"))?, el.outside(key, 0))
}

fn table2(el: &Element, key: &str) -> Result<Table2, String> {
    Table2::from_json(
        el.params.get(key).ok_or(format!("no table '{key}'"))?,
        el.outside(key, 0),
        el.outside(key, 1),
    )
}

/// A Map block's inputs, outputs and maps (`docs/spec/tables.md`, *The Map
/// block*): its `dynamicPorts` (the inputs in order are the axes), each
/// port's unit its unit group's, one table per output from `maps` in the
/// stored form, each input's outside rule from `tableOutside.maps`
/// (absent, or a list of another length: `clamp`).
fn map_config(el: &Element) -> Result<signals::MapConfig, String> {
    use lsim_lib::table::{StoredAxis, stored_data};
    let ports = |dir: &str| -> Vec<&serde_json::Value> {
        el.dynamic_ports.iter().filter(|p| p["direction"] == dir).collect()
    };
    let id = |p: &serde_json::Value| p["id"].as_str().unwrap_or("").to_string();
    let name = |p: &serde_json::Value| p["name"].as_str().map_or_else(|| id(p), str::to_string);
    let (ins, outs) = (ports("input"), ports("output"));
    let rules: Vec<lsim_lib::table::Outside> = match el.table_outside.get("maps") {
        Some(serde_json::Value::Array(a)) if a.len() == ins.len() => a
            .iter()
            .map(|r| r.as_str().map_or(Default::default(), lsim_lib::table::outside))
            .collect(),
        _ => vec![Default::default(); ins.len()],
    };
    let axes: Vec<StoredAxis> = ins
        .iter()
        .zip(&rules)
        .map(|(p, &outside)| StoredAxis { name: name(p), unit: el.port_unit(&id(p)), outside })
        .collect();
    let empty = serde_json::Map::new();
    let maps = el.params.get("maps").and_then(serde_json::Value::as_object).unwrap_or(&empty);
    let mut cfg = signals::MapConfig { inputs: vec![], outputs: vec![], maps: vec![] };
    for p in &ins {
        cfg.inputs.push((id(p), el.port_unit(&id(p)).si.to_string()));
    }
    for p in &outs {
        let (pid, unit) = (id(p), el.port_unit(&id(p)));
        let stored = maps
            .get(&pid)
            .ok_or_else(|| format!("its output '{}' has no map (maps.{pid})", name(p)))?;
        let value = if axes.is_empty() {
            let v = catalog::num(stored).ok_or_else(|| {
                format!("its output '{}' has no input, and its value is not a number", name(p))
            })?;
            ParamValue::Real(c(unit.to_si(v)))
        } else {
            let mut t = stored_data(stored, &axes, unit)
                .map_err(|why| format!("the map of its output '{}': {why}", name(p)))?;
            for (ax, a) in t.axes.iter_mut().zip(&axes) {
                ax.name = a.name.clone();
            }
            ParamValue::Table(t)
        };
        cfg.outputs.push((pid, unit.si.to_string()));
        cfg.maps.push(value);
    }
    Ok(cfg)
}

fn w0(el: &Element, f: &Facts, port: &str, param: &str) -> Vec<(String, ParamValue)> {
    f.kin_of(&el.id, port)
        .map(|k| vec![(param.to_string(), ParamValue::Real(c(k.w0)))])
        .unwrap_or_default()
}

fn text<'a>(el: &'a Element, key: &str, default: &'a str) -> &'a str {
    catalog::text(&el.params, key, default)
}

/// Today's 37 block types.
pub fn standard_registry() -> Registry {
    let mut r = Registry::default();
    macro_rules! add {
        ($id:expr, $f:expr) => {
            r.add($id, Box::new($f));
        };
    }
    add!("boundary.ground", |_: &Element, _: &Facts| Ok(Mapped::of(electric::ground())));
    add!("electric.node", |el: &Element, f: &Facts| {
        let term =
            f.buses.iter().flat_map(|b| &b.nodes).find(|(n, _)| *n == el.id).and_then(|x| x.1);
        Ok(Mapped::of(electric::electric_node(&el.terminals, term)))
    });
    add!("electric.voltage_source", |_: &Element, _: &Facts| Ok(Mapped::of(
        electric::voltage_source()
    )));
    add!("electric.constant_drive", |el: &Element, f: &Facts| {
        Ok(Mapped::of(electric::power_consumer(electric::LoadConfig {
            demand_wired: wired(el, f, "sig_demand_in"),
            served_input: f.windowed(&el.id),
        })))
    });
    add!("electric.climate", |el: &Element, f: &Facts| {
        let cfg = electric::ClimateConfig {
            demand: table1(el, "demand_table")?.scaled(1.0, 1e3),
            heat_pump: text(el, "heat_source", "PTC heater") == "Heat pump",
            enable_wired: wired(el, f, "sig_on_in"),
            served_input: f.windowed(&el.id),
        };
        Ok(Mapped::of(electric::climate(&cfg)).with(cfg.values()?))
    });
    add!("controller.dcdc", |el: &Element, f: &Facts| {
        // a battery on its output bus: it delivers its setpoint
        let setpoint_mode = f.bus_of(&el.id, "b_pos").is_some_and(|b| {
            b.members.iter().any(|(e, p)| p == "pos" && f.el(e).kind == "battery.generic")
        });
        // its setpoint is cut back by its input's own source (today's
        // source tree); a converter fed through another converter, or by
        // nothing, has none here
        let fed = f.bus_of(&el.id, "a_pos").and_then(|b| b.source.as_ref()).is_some_and(|s| {
            matches!(s.1.as_str(), "battery.generic" | "fuelcell.stack" | "electric.voltage_source")
        });
        if setpoint_mode && !fed {
            return Err(
                "a DC-DC converter feeding a battery bus works at its power setpoint, and \
                 its input must be on a bus with a battery, fuel cell or voltage source of its \
                 own (not behind another DC-DC converter, nor left open): connect its input to \
                 such a bus"
                    .into(),
            );
        }
        // (linked while it holds its voltage: kept as a port it does not
        // read, as today's ignores it; the import says so)
        Ok(Mapped::of(electric::dcdc(electric::DcDcConfig {
            setpoint_mode,
            setpoint_wired: wired(el, f, "sig_setpoint_in"),
        })))
    });
    add!("battery.generic", |el: &Element, f: &Facts| {
        let mut cfg = battery::BatteryConfig::from_params(&el.params, &|k, a| el.outside(k, a))?;
        cfg.inverse = f.inverse;
        Ok(Mapped::of(battery::battery(&cfg)).with(cfg.values()?))
    });
    add!("motor.emotor", |el: &Element, f: &Facts| {
        let mut cfg = motor::MotorConfig::from_params(
            &el.params,
            &|k, a| el.outside(k, a),
            f.windowed(&el.id),
        )?;
        cfg.inverse = f.inverse;
        // a Driver blends its recuperation with friction brakes (driver())
        cfg.blended = cfg.windowed
            && !f.inverse
            && f.driver.is_some()
            && !f.full_throttle
            && f.kin_of(&el.id, "shaft").is_some()
            && f.of_kind("mech.brake").any(|b| b.num("max_torque_Nm", 0.0) > 0.0);
        Ok(Mapped::of(motor::emotor(&cfg)).with(cfg.values()?).with(w0(el, f, "shaft", "w0")))
    });
    add!("vehicle.body", |el: &Element, f: &Facts| {
        let front = f.wheels.values().any(|w| w.front);
        let rear = f.wheels.values().any(|w| !w.front);
        // a lap case: the wheels' mean friction-ellipse exponent (today's
        // LapRun.n_ell), and each axle's wheel pairs
        let on: Vec<&Element> =
            f.of_kind("propulsion.wheel").filter(|w| f.wheels.contains_key(&w.id)).collect();
        let n_ell = if on.is_empty() {
            2.0
        } else {
            on.iter().map(|w| w.num("friction_ellipse_exponent", 2.0).max(1.0)).sum::<f64>()
                / on.len() as f64
        };
        let cfg = vehicle::BodyConfig {
            abc: text(el, "road_load_mode", "") == "Coefficients A/B/C",
            two_axles: front && rear,
            single_front: !rear,
            grade_wired: wired(el, f, "sig_grade_in"),
            prescribed: f.inverse,
            lap: f.lap,
            n_ell: if f.lap { n_ell } else { 2.0 },
        };
        let share =
            |fr: bool| f.wheels.values().filter(|w| w.front == fr).map(|w| w.share).sum::<f64>();
        let mut values = vec![
            ("share_front".into(), ParamValue::Real(c(share(true)))),
            ("share_rear".into(), ParamValue::Real(c(share(false)))),
        ];
        if f.lap {
            let pairs = |fr: bool| (f.wheels.values().filter(|w| w.front == fr).count() / 2) as f64;
            values.push(("k_front".into(), ParamValue::Real(c(pairs(true)))));
            values.push(("k_rear".into(), ParamValue::Real(c(pairs(false)))));
        }
        Ok(Mapped::of(vehicle::body(cfg)).with(values))
    });
    add!("propulsion.wheel", |el: &Element, f: &Facts| {
        let on_vehicle = f.vehicle.is_some() && f.wheels.contains_key(&el.id);
        let mut values = w0(el, f, "shaft", "w0");
        if let (true, Some(s), Some(v)) = (on_vehicle, f.wheels.get(&el.id), &f.vehicle) {
            let mass = f.el(v).num("mass_kg", 1800.0);
            values.extend([
                ("share".into(), ParamValue::Real(c(s.share))),
                ("axle_part".into(), ParamValue::Real(c(s.axle_part))),
                ("fz_static".into(), ParamValue::Real(c(s.share * mass * vehicle::GRAVITY))),
            ]);
        }
        let lap = f.lap && on_vehicle;
        if lap {
            values.push(("side".into(), ParamValue::Real(c(lap_side(&el.id, f)))));
        }
        Ok(Mapped::of(vehicle::wheel(vehicle::WheelConfig {
            on_vehicle,
            prescribed: f.inverse && on_vehicle,
            lap,
            grip: f.grip_splits.values().any(|(a, b)| *a == el.id || *b == el.id),
        }))
        .with(values))
    });
    add!("driver.driver", |el: &Element, f: &Facts| {
        Ok(Mapped::of(vehicle::driver(vehicle::DriverConfig {
            full_throttle: f.full_throttle,
            performance: f.performance,
            speed_wired: wired(el, f, "sig_speed_in"),
            target_wired: wired(el, f, "sig_target_in"),
            inverse: f.inverse,
        })))
    });
    add!("boundary.ambient", |_: &Element, _: &Facts| Ok(Mapped::of(vehicle::ambient())));
    add!("mech.node", |el: &Element, _: &Facts| Ok(Mapped::of(driveline::mech_node(
        &el.terminals
    ))));
    add!("mech.shaft", |el: &Element, f: &Facts| {
        Ok(Mapped::of(driveline::shaft()).with(w0(el, f, "flange_a", "w0")))
    });
    add!("mech.final_drive", |el: &Element, f: &Facts| {
        let mut m = Mapped::of(driveline::final_drive()).with(w0(el, f, "flange_out", "w0"));
        if f.lossless_axle {
            m.values.push(("efficiency_pct".into(), ParamValue::Real(c(1.0))));
        }
        Ok(m)
    });
    add!("mech.gearbox", |el: &Element, f: &Facts| {
        let cfg = driveline::GearboxConfig {
            ratios: table1(el, "ratios")?,
            select_wired: wired(el, f, "sig_gear_in"),
        };
        Ok(Mapped::of(driveline::gearbox(&cfg)).with(w0(el, f, "flange_out", "w0")))
    });
    for (id, tc) in [("mech.differential", false), ("mech.transfer_case", true)] {
        add!(id, move |el: &Element, f: &Facts| {
            let cfg = driveline::SplitConfig {
                transfer_case: tc,
                kind: facts::split_kind(el),
                inverse: f.grip_splits.contains_key(&el.id),
            };
            let mut m = Mapped::of(driveline::split(cfg)).with(w0(el, f, "flange_in", "w0"));
            if f.lossless_axle {
                m.values.push(("efficiency_pct".into(), ParamValue::Real(c(1.0))));
            }
            Ok(m)
        });
    }
    add!("mech.clutch", |el: &Element, f: &Facts| {
        let mut m = Mapped::of(driveline::clutch(driveline::ClutchConfig {
            engage_wired: wired(el, f, "sig_engage_in"),
        }));
        // one that starts open (facts' closed_at_start) starts slipping
        let w = |port| f.kin_of(&el.id, port).map_or(0.0, |k| k.w0);
        let s0 = w("flange_a") - w("flange_b");
        if s0 != 0.0 {
            m.values.push(("s0".into(), ParamValue::Real(c(s0))));
        }
        Ok(m)
    });
    add!("mech.brake", |el: &Element, f: &Facts| {
        Ok(Mapped::of(driveline::brake(driveline::BrakeConfig {
            demand_wired: wired(el, f, "sig_demand_in"),
            prescribed: f.inverse,
        }))
        .with(w0(el, f, "flange", "s0")))
    });
    add!("propulsion.propeller", |el: &Element, f: &Facts| {
        Ok(Mapped::of(driveline::propeller()).with(w0(el, f, "shaft", "w0")))
    });
    add!("engine.combustion", |el: &Element, f: &Facts| {
        let mut cfg = engine::EngineConfig::from_params(
            &el.params,
            &|k, a| el.outside(k, a),
            wired(el, f, "sig_throttle_in"),
            wired(el, f, "sig_on_in"),
            f.fuel_tank.is_some(),
        )?;
        cfg.behind_clutch = f.kin_of(&el.id, "shaft").is_some_and(|k| k.clutch);
        Ok(Mapped::of(engine::engine(&cfg)).with(cfg.values()?).with(w0(el, f, "shaft", "w0")))
    });
    add!("fuel.tank", |_: &Element, _: &Facts| Ok(Mapped::of(engine::tank(false))));
    add!("fuel.h2_tank", |_: &Element, _: &Facts| Ok(Mapped::of(engine::tank(true))));
    add!("fuelcell.stack", |el: &Element, f: &Facts| {
        let cfg = engine::FuelCellConfig {
            polarization: table1(el, "polarization")?,
            tank: f.h2_tank.is_some(),
        };
        Ok(Mapped::of(engine::fuel_cell(&cfg)).with(cfg.values()?))
    });
    for (id, task) in [("signal.driving_task", true), ("signal.road_profile", false)] {
        add!(id, move |el: &Element, _: &Facts| {
            let text_p = text(el, "profile", "");
            let distance = text(el, "mode", if task { "time" } else { "distance" }) == "distance";
            let t = Table1::from_profile(text_p);
            if t.x.is_empty() {
                return Err("its profile has no points".into());
            }
            let cfg = signals::ProfileConfig {
                table: if task { t.scaled(1.0, 1.0 / 3.6) } else { t.scaled(1.0, 0.01) },
                distance,
                repeat: catalog::flag(&el.params, "repeat", false),
            };
            let def = if task { signals::driving_task(&cfg) } else { signals::road_profile(&cfg) };
            let mut m = Mapped::of(def).with(cfg.values(if distance { "m" } else { "s" })?);
            m.ports.push(("sig_distance_in".into(), "x_in".into()));
            Ok(m)
        });
    }
    add!("signal.constant", |_: &Element, _: &Facts| Ok(Mapped::of(signals::constant())));
    add!("control.pid", |_: &Element, _: &Facts| {
        let mut m = Mapped::of(signals::pid());
        m.sampled = Some(SampledKind::Pid);
        Ok(m)
    });
    add!("signal.lookup", |el: &Element, _: &Facts| {
        let cfg = if text(el, "mode", "1D") == "2D" {
            signals::LookupConfig::D2(table2(el, "table_2d")?)
        } else {
            signals::LookupConfig::D1(table1(el, "table_1d")?)
        };
        // a Sample Time over today's step: held between samples, as today
        let ts = el.params.get("sample_time_s").and_then(catalog::num).unwrap_or(0.0);
        if ts > TODAY_STEP {
            let mut m = Mapped::of(signals::lookup_held(&cfg)).with(cfg.values()?);
            m.sampled = Some(SampledKind::Hold);
            return Ok(m);
        }
        Ok(Mapped::of(signals::lookup(&cfg)).with(cfg.values()?))
    });
    add!("signal.map", |el: &Element, _: &Facts| {
        let cfg = map_config(el)?;
        Ok(Mapped::of(signals::map(&cfg)).with(cfg.values()))
    });
    for id in ["signal.script", "signal.fmu"] {
        add!(id, move |el: &Element, _: &Facts| {
            let mut ports = signals::SampledPorts::default();
            for p in &el.dynamic_ports {
                let pid = p["id"].as_str().unwrap_or("").to_string();
                match p["direction"].as_str() {
                    Some("input") => ports.inputs.push((pid, "1".into())),
                    Some("output") => ports.outputs.push((pid, "1".into())),
                    _ => {}
                }
            }
            let (base, kind) = if id == "signal.script" {
                ("Script", SampledKind::Script { code: text(el, "code", "").to_string() })
            } else {
                ("Fmu", SampledKind::Fmu { path: text(el, "fmu_path", "").to_string() })
            };
            let mut m = Mapped::of(signals::sampled(base, id, &ports));
            m.sampled = Some(kind);
            Ok(m)
        });
    }
    add!("control.traction", |_: &Element, _: &Facts| {
        let def = lsim_lib::blocks::signals::defaults()
            .into_iter()
            .find(|d| d.name == "External.TractionControl")
            .expect("the traction control block");
        let mut m = Mapped::of(def);
        m.sampled = Some(SampledKind::TractionControl);
        Ok(m)
    });
    add!("signal.monitor", |el: &Element, f: &Facts| {
        let inputs: Vec<(String, String)> = el
            .dynamic_ports
            .iter()
            .filter(|p| p["direction"] == "input")
            .filter_map(|p| p["id"].as_str())
            .filter(|p| wired(el, f, p))
            .map(|p| (p.to_string(), "1".to_string()))
            .collect();
        Ok(Mapped::of(signals::monitor(&inputs)))
    });
    add!("track.lap", |_: &Element, f: &Facts| {
        Ok(Mapped::of(if f.lap { signals::race_track_lap() } else { signals::race_track() }))
    });
    // a sub-system's container has no physics: its parts are imported in
    // its place (facts::read skips it)
    add!("container.system", |_: &Element, _: &Facts| Ok(Mapped::of(signals::system())));
    r
}
