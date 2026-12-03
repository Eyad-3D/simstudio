//! # lsim-py: the Python module `lightsim_engine`
//!
//! Built into a wheel with maturin (`maturin build --release -m
//! engine/crates/lsim-py/Cargo.toml --features extension-module`); the
//! `lightsim` Python package and the app server wrap it. DESIGN.md §13
//! and this crate's README describe the API:
//!
//! ```python
//! import lightsim_engine as le
//! model = le.build(project_json, case_id, cache_dir=None)   # import + prepare (cached) + compile
//! model.report                                              # sizes, times, cache hit, warnings
//! model.set_params({"el-battery.Q": 756000.0})              # runtime, no rebuild
//! run = model.simulate(rtol=1e-6, atol=1e-8, output_step=None, t_end=None, scripts=None,
//!                      native_scripts=True, trace=None, trace_step=0.1, windows=None,
//!                      time_limit=None, memory_limit=None, dropped=None)
//! run.times, run.channels["el-battery:sig_soc"]             # NumPy arrays, today's names
//! run.min / run.max / run.mean / run.events / run.report / run.energy / run.figures
//! run.integrals / run.trace / run.windows / run.table_outside  # the evidence for the verdict
//! run.table_reads                                           # each table read's abscissa
//! le.table_sites()                                          # every table read in the blocks
//! runs = model.sweep([{…}, {…}], threads=4)                 # parallel, GIL released
//! le.diagnose(project_json, case_id)                        # structural and unit checks
//! ```
//!
//! A Script part runs the Python function the caller gives for it
//! (`scripts={part id or label: f}`), always; a key that names no Script
//! part, or a part named by two keys (its id and its label), is a
//! `ValueError`. A part given none runs its
//! own code on the engine's runner of a subset of Python (lsim-script:
//! bitwise the app's Script runner's results, reaching nothing outside
//! the script) when `native_scripts=True`, the default; a part whose code
//! that runner does not run fails the call with a `ModelError` saying so.
//! With `native_scripts=False` a part without a function is a
//! `ValueError`. `run.report["scripts"]` says which ran.
//!
//! The work itself is in [`core`] (no Python in it); this file is the
//! conversion to and from Python objects. The GIL is released while the
//! engine builds and runs; a Script block's callable takes it back for the
//! length of one call.

#![allow(missing_docs)] // the #[pyclass] and #[pymodule] expansions have undocumented items

pub mod core;

use crate::core::{Failure, RunOptions, RunOutput, Series};
use lsim_engine::spike::{CHANNELS, Exact, Params, battery_drive};
use lsim_engine::{BuildOptions, Engine};
use lsim_ir::runtime::DiscreteBlock;
use lsim_ir::{Diagnostic, Severity};
use lsim_project::golden::Figure;
use lsim_project::import::{SampledKind, SampledSpec};
use lsim_solve::{EnergyBooks, OutputGrid, SolverOptions};
use numpy::PyArray1;
use pyo3::exceptions::{PyMemoryError, PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyDict, PyList};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pyo3::create_exception!(
    lightsim_engine,
    ModelError,
    PyValueError,
    "A model that cannot be built or run. `.diagnostics` is a list of dicts \
     (code, message, parts, hint, detail); `str()` is the plain messages."
);

// ---- errors and diagnostics ------------------------------------------------

fn diag_dict<'py>(py: Python<'py>, d: &Diagnostic) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(py);
    out.set_item(
        "severity",
        match d.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        },
    )?;
    out.set_item("code", &d.code)?;
    out.set_item("message", &d.message)?;
    out.set_item("parts", &d.parts)?;
    out.set_item("hint", d.hint.as_deref())?;
    out.set_item("detail", &d.detail)?;
    Ok(out)
}

fn float_dict<'py>(py: Python<'py>, items: &[(&str, f64)]) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    for (k, v) in items {
        d.set_item(*k, *v)?;
    }
    Ok(d)
}

fn diag_list<'py>(py: Python<'py>, ds: &[Diagnostic]) -> PyResult<Bound<'py, PyList>> {
    let items = ds.iter().map(|d| diag_dict(py, d)).collect::<PyResult<Vec<_>>>()?;
    PyList::new(py, items)
}

fn to_err(py: Python<'_>, f: Failure) -> PyErr {
    match f {
        Failure::Value(m) => PyValueError::new_err(m),
        Failure::Model(ds) => {
            let message = ds.iter().map(|d| d.message.as_str()).collect::<Vec<_>>().join("\n");
            let err = ModelError::new_err(message);
            if let Ok(list) = diag_list(py, &ds) {
                let _ = err.value(py).setattr("diagnostics", list);
            }
            err
        }
    }
}

// ---- Script blocks ---------------------------------------------------------

/// The Python callables of a run's Script blocks, by part id or label.
type Scripts = HashMap<String, Py<PyAny>>;

fn scripts_of(scripts: Option<&Bound<'_, PyAny>>, arg: &str) -> PyResult<Scripts> {
    let mut out = Scripts::new();
    let Some(scripts) = scripts.filter(|s| !s.is_none()) else { return Ok(out) };
    let dict = scripts.cast::<PyDict>().map_err(|_| {
        PyTypeError::new_err(format!("{arg} must be a dict of part id (or label) → function"))
    })?;
    for (k, v) in dict.iter() {
        let key: String =
            k.extract().map_err(|_| PyTypeError::new_err(format!("{arg}: keys must be text")))?;
        if !v.is_callable() {
            return Err(PyTypeError::new_err(format!("{arg}['{key}'] is not callable")));
        }
        out.insert(key, v.unbind());
    }
    Ok(out)
}

/// A Script block run by a Python callable `f(t, dt, inputs) -> dict | None`
/// every period (and once at the start), its inputs and outputs in today's
/// display numbers (the importer's conversions see to that); outputs the
/// callable does not return hold their last value. The block runs as today's
/// does: a first call at the start, then every period. An FMU part's host is
/// the same with `kind` "FMU" and its ticks at every multiple of the period
/// from the start (`offset` 0: the communication points k·h).
struct PyScriptHost {
    kind: &'static str,
    name: String,
    period: f64,
    offset: f64,
    inputs: Vec<String>,
    outputs: Vec<String>,
    f: Py<PyAny>,
}

impl PyScriptHost {
    fn call(&mut self, t: f64, inputs: &[f64], outputs: &mut [f64]) -> Result<(), String> {
        let kind = self.kind;
        Python::attach(|py| {
            // an error that names the block says it all in its own words
            // (an FMU worker's "FMU 'Lag' crashed at t = 0.5 s (...)")
            let fail = |e: PyErr| {
                let said = e.value(py).to_string();
                if said.contains(&format!("'{}'", self.name)) {
                    said
                } else {
                    format!("{kind} '{}' failed at t = {t} s: {e}", self.name)
                }
            };
            let ins = PyDict::new(py);
            for (k, v) in self.inputs.iter().zip(inputs) {
                ins.set_item(k, *v).map_err(fail)?;
            }
            let ret = self.f.bind(py).call1((t, self.period, ins)).map_err(fail)?;
            if ret.is_none() {
                return Ok(());
            }
            let ret = ret.cast::<PyDict>().map_err(|_| {
                format!(
                    "{kind} '{}' must return a dict of output values (or None), got {} at t = {t} s.",
                    self.name,
                    ret.get_type().name().map(|n| n.to_string()).unwrap_or_default()
                )
            })?;
            for (k, o) in self.outputs.iter().zip(outputs.iter_mut()) {
                if let Some(v) = ret.get_item(k).map_err(fail)? {
                    *o = v.extract::<f64>().map_err(|_| {
                        format!(
                            "{kind} '{}' output '{k}' is not a number at t = {t} s ({}).",
                            self.name,
                            v.repr().map(|r| r.to_string()).unwrap_or_default()
                        )
                    })?;
                }
            }
            Ok(())
        })
    }
}

impl DiscreteBlock for PyScriptHost {
    fn name(&self) -> &str {
        &self.name
    }
    fn period(&self) -> f64 {
        self.period
    }
    // today runs a Script at t = 0 (the start) and then every period
    fn offset(&self) -> f64 {
        self.offset
    }
    fn init(&mut self, t0: f64, inputs: &[f64], outputs: &mut [f64]) -> Result<(), String> {
        self.call(t0, inputs, outputs)
    }
    fn tick(&mut self, t: f64, inputs: &[f64], outputs: &mut [f64]) -> Result<(), String> {
        self.call(t, inputs, outputs)
    }
}

/// The host of a Script block: the one place it is chosen. The caller's
/// Python function for the part (`scripts`, by the part's id or label) is
/// what runs, when it gives one. A part given none runs its own code on
/// lsim-script's runner of a subset of Python with `native` (the caller's
/// choice: that runner reaches nothing outside the script; its results
/// are bitwise the app's Script runner's), and fails plainly when its code
/// is outside that subset; without `native` it is a plain error.
fn script_host(
    spec: &SampledSpec,
    scripts: &Scripts,
    native: bool,
    dropped: Option<&Py<PyAny>>,
) -> Result<core::ScriptHost, Failure> {
    let Some(f) = scripts.get(&spec.element).or_else(|| scripts.get(&spec.label)) else {
        if native && let SampledKind::Script { code } = &spec.kind {
            return match lsim_script::ScriptBlock::new(
                code,
                &spec.label,
                spec.period,
                spec.inputs.clone(),
                spec.outputs.clone(),
                &spec.params,
            ) {
                Ok(mut block) => {
                    if let Some(f) = dropped {
                        let (f, part) =
                            (Python::attach(|py| f.clone_ref(py)), spec.element.clone());
                        // (the caller's own function: what it raises is not the run's)
                        block.on_unknown_output(Box::new(move |key| {
                            Python::attach(|py| {
                                let _ = f.call1(py, (part.as_str(), key));
                            })
                        }));
                    }
                    let flag = block.outside_flag();
                    Ok((Box::new(block), "native", Some(flag)))
                }
                Err(lsim_script::ScriptError::Unsupported(m)) => {
                    Err(core::script_outside(&spec.element, m))
                }
                Err(lsim_script::ScriptError::Failed(m)) => {
                    Err(core::script_failed(&spec.element, m))
                }
            };
        }
        return Err(Failure::Value(format!(
            "The Script part '{}' (id '{}') needs a Python function: pass \
             scripts={{'{}': f}} to simulate (f(t, dt, inputs) returns a dict of outputs or None), \
             or native_scripts=True to run its own code on the engine's runner.",
            spec.label, spec.element, spec.element
        )));
    };
    let host = PyScriptHost {
        kind: "Script",
        name: spec.label.clone(),
        period: spec.period,
        offset: spec.period,
        inputs: spec.inputs.clone(),
        outputs: spec.outputs.clone(),
        f: Python::attach(|py| f.clone_ref(py)),
    };
    Ok((Box::new(host), "python", None))
}

/// The host of an FMU part: the caller's Python function for it (`fmus`,
/// by the part's id or label), called once at the start and at every
/// multiple of its period (its Communication Step, else 10 ms) from 0 s,
/// as `f(t, h, inputs)`: the function steps the FMU (the app: in today's
/// locked-down FMPy worker) and returns its outputs at `t`. The engine loads
/// no FMU's code itself, so a part given none is a plain error.
fn fmu_host(spec: &SampledSpec, fmus: &Scripts) -> Result<Box<dyn DiscreteBlock>, Failure> {
    let Some(f) = fmus.get(&spec.element).or_else(|| fmus.get(&spec.label)) else {
        let mut d = Diagnostic::error(
            "RUN-FMU",
            format!(
                "The FMU part '{}' (id '{}') needs a host: the engine does not load an FMU's code \
                 itself.",
                spec.label, spec.element
            ),
        )
        .with_hint(format!(
            "pass fmus={{'{}': f}} to simulate, f(t, h, inputs) stepping the FMU to t and \
             returning a dict of its outputs",
            spec.element
        ));
        d.parts = vec![spec.element.clone()];
        return Err(Failure::Model(vec![d]));
    };
    Ok(Box::new(PyScriptHost {
        kind: "FMU",
        name: spec.label.clone(),
        period: spec.period,
        offset: 0.0,
        inputs: spec.inputs.clone(),
        outputs: spec.outputs.clone(),
        f: Python::attach(|py| f.clone_ref(py)),
    }))
}

fn host_factory(
    scripts: Scripts,
    fmus: Scripts,
    dropped: Option<Py<PyAny>>,
) -> impl Fn(&core::Built, bool) -> Result<core::Hosts, Failure> + Sync {
    move |built, native| {
        core::block_hosts(
            built,
            &|spec, n| script_host(spec, &scripts, n, dropped.as_ref()),
            &|spec| fmu_host(spec, &fmus),
            native,
        )
    }
}

// ---- results ---------------------------------------------------------------

fn array<'py>(py: Python<'py>, v: Vec<f64>) -> Bound<'py, PyAny> {
    PyArray1::from_vec(py, v).into_any()
}

/// A copy of a run's series as a NumPy array: a `MemoryError` when the
/// memory left does not hold it.
fn copy<'py>(
    py: Python<'py>,
    v: &[f64],
    what: impl FnOnce() -> String,
) -> PyResult<Bound<'py, PyAny>> {
    Ok(array(py, core::copied(v, |x| x, what).map_err(no_room)?))
}

fn no_room(e: core::NoRoom) -> PyErr {
    PyMemoryError::new_err(e.0)
}

fn arrays<'py>(py: Python<'py>, items: Vec<(String, Vec<f64>)>) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(py);
    for (k, v) in items {
        out.set_item(k, array(py, v))?;
    }
    Ok(out)
}

fn energy_dict<'py>(py: Python<'py>, e: &EnergyBooks) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("supplied_J", e.supplied)?;
    d.set_item("lost_J", e.lost)?;
    d.set_item("event_loss_J", e.event_loss)?;
    d.set_item("impulse_loss_J", e.impulse_loss)?;
    d.set_item("impulse_link_loss_J", e.impulse_link_loss)?;
    d.set_item("stored_integral_J", e.stored_integral)?;
    d.set_item("stored_change_J", e.stored_change)?;
    d.set_item("throughput_J", e.throughput)?;
    d.set_item("closure_J", e.closure)?;
    d.set_item("relative_closure", e.relative_closure)?;
    d.set_item("drift_J", e.drift)?;
    d.set_item("relative_drift", e.relative_drift)?;
    d.set_item("error_controlled", e.error_controlled)?;
    d.set_item("summary", e.summary())?;
    let parts = PyList::empty(py);
    for p in &e.parts {
        let q = PyDict::new(py);
        q.set_item("path", &p.path)?;
        q.set_item("name", &p.name)?;
        q.set_item("declared", p.declared)?;
        q.set_item("energy_in_J", p.energy_in)?;
        q.set_item("throughput_J", p.throughput)?;
        q.set_item("lost_J", p.lost)?;
        q.set_item("stored_change_J", p.stored_change)?;
        q.set_item("event_change_J", p.event_change)?;
        q.set_item("stored_integral_J", p.stored_integral)?;
        q.set_item("impulse_lost_J", p.impulse_lost)?;
        q.set_item("closure_J", p.closure)?;
        q.set_item("drift_J", p.drift)?;
        let series = |what: &str| format!("{}'s {what}", p.path);
        q.set_item("energy_in_t", copy(py, &p.energy_in_t, || series("energy in"))?)?;
        q.set_item("lost_t", copy(py, &p.lost_t, || series("losses"))?)?;
        q.set_item("stored_t", copy(py, &p.stored_t, || series("stored energy"))?)?;
        parts.append(q)?;
    }
    d.set_item("parts", parts)?;
    Ok(d)
}

/// A finished run.
#[pyclass(module = "lightsim_engine", frozen)]
struct Run {
    built: Arc<core::Built>,
    out: Arc<RunOutput>,
    times: PyOnceLock<Py<PyAny>>,
    channels: PyOnceLock<Py<PyDict>>,
    engine_channels: PyOnceLock<Py<PyDict>>,
    min: PyOnceLock<Py<PyDict>>,
    max: PyOnceLock<Py<PyDict>>,
    mean: PyOnceLock<Py<PyDict>>,
}

impl Run {
    fn new(built: Arc<core::Built>, out: RunOutput) -> Run {
        Run {
            built,
            out: Arc::new(out),
            times: PyOnceLock::new(),
            channels: PyOnceLock::new(),
            engine_channels: PyOnceLock::new(),
            min: PyOnceLock::new(),
            max: PyOnceLock::new(),
            mean: PyOnceLock::new(),
        }
    }

    fn series(
        &self,
        py: Python<'_>,
        cell: &PyOnceLock<Py<PyDict>>,
        which: Series,
    ) -> PyResult<Py<PyDict>> {
        if let Some(d) = cell.get(py) {
            return Ok(d.clone_ref(py));
        }
        let channels =
            core::today_channels(&self.built, &self.out.result, which).map_err(no_room)?;
        let d = arrays(py, channels)?.unbind();
        // another thread may have filled it meanwhile: keep that one
        let _ = cell.set(py, d.clone_ref(py));
        Ok(cell.get(py).map_or(d, |d| d.clone_ref(py)))
    }
}

#[pymethods]
impl Run {
    /// The output times, s (NumPy float64 array).
    #[getter]
    fn times(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        if let Some(t) = self.times.get(py) {
            return Ok(t.clone_ref(py));
        }
        let t = copy(py, &self.out.result.times, || "the output times".into())?.unbind();
        let _ = self.times.set(py, t.clone_ref(py));
        Ok(self.times.get(py).map_or(t, |t| t.clone_ref(py)))
    }

    /// Today's channels (`element:port`) in today's display units, as
    /// NumPy arrays over `times`.
    #[getter]
    fn channels(&self, py: Python<'_>) -> PyResult<Py<PyDict>> {
        self.series(py, &self.channels, Series::Values)
    }

    /// The engine's own channels (full variable names, SI).
    #[getter]
    fn engine_channels(&self, py: Python<'_>) -> PyResult<Py<PyDict>> {
        if let Some(d) = self.engine_channels.get(py) {
            return Ok(d.clone_ref(py));
        }
        let r = &self.out.result;
        let d = PyDict::new(py);
        for (name, v) in r.names.iter().zip(&r.values) {
            d.set_item(name, copy(py, v, || format!("the variable {name}"))?)?;
        }
        let d = d.unbind();
        let _ = self.engine_channels.set(py, d.clone_ref(py));
        Ok(self.engine_channels.get(py).map_or(d, |d| d.clone_ref(py)))
    }

    /// Lowest value of each channel over the output interval ending at
    /// each time (like `channels`).
    #[getter]
    fn min(&self, py: Python<'_>) -> PyResult<Py<PyDict>> {
        self.series(py, &self.min, Series::Min)
    }

    /// Highest value over each output interval.
    #[getter]
    fn max(&self, py: Python<'_>) -> PyResult<Py<PyDict>> {
        self.series(py, &self.max, Series::Max)
    }

    /// Time-mean over each output interval.
    #[getter]
    fn mean(&self, py: Python<'_>) -> PyResult<Py<PyDict>> {
        self.series(py, &self.mean, Series::Mean)
    }

    /// Each of today's channels (by `element:port`, in its display unit)
    /// and each of the engine's variables (by its own name, SI) over the
    /// run: dicts with `integral` (∫ x dt, from the intervals' means),
    /// `square` (∫ x² dt) and `magnitude` (∫ |x| dt; NaN for a unit with
    /// an offset), the last two of the line through every point the
    /// integrator visited, and `max` and `min` (the intervals' extremes).
    /// A duty's figures, and the energy a flow carried each way, come from
    /// them.
    #[getter]
    fn integrals<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let out = PyDict::new(py);
        for (name, [integral, square, magnitude, hi, lo]) in
            core::integrals(&self.built, &self.out.result)
        {
            let d = float_dict(
                py,
                &[
                    ("integral", integral),
                    ("square", square),
                    ("magnitude", magnitude),
                    ("max", hi),
                    ("min", lo),
                ],
            )?;
            out.set_item(name, d)?;
        }
        Ok(out)
    }

    /// The channels `simulate(trace=...)` asked for, sampled from the dense
    /// output every `trace_step` s and at the run's end: a dict of NumPy
    /// arrays, `times` and each name asked for (a channel in its display
    /// unit, an engine variable in SI); None without a trace.
    #[getter]
    fn trace<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyDict>>> {
        let (Some(tr), Some(names)) = (&self.out.result.trace, &self.out.trace_names) else {
            return Ok(None);
        };
        let d = PyDict::new(py);
        d.set_item("times", copy(py, &tr.times, || "the trace's times".into())?)?;
        for (name, values) in names.iter().zip(&tr.values) {
            let unit = core::trace_unit(&self.built, name);
            let v =
                core::copied(values, unit, || format!("the trace of {name}")).map_err(no_room)?;
            d.set_item(name, array(py, v))?;
        }
        Ok(Some(d))
    }

    /// The highest moving averages `simulate(windows=...)` asked for: a
    /// dict by each name asked for of dicts with `window` (s), `peak` (a
    /// channel in its display unit, an engine variable in SI; the line
    /// through every point the integrator visited, read at each, nothing
    /// before the start; −inf for a run with no point) and `t` (when the
    /// window it was over ended, s).
    #[getter]
    fn windows<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let out = PyDict::new(py);
        for (name, w) in self.out.window_names.iter().zip(&self.out.result.windows) {
            let unit = core::trace_unit(&self.built, name);
            out.set_item(
                name,
                float_dict(py, &[("window", w.window), ("peak", unit(w.peak)), ("t", w.t)])?,
            )?;
        }
        Ok(out)
    }

    /// Each table axis the run read outside its data (on an axis whose
    /// setting lets the run go on): dicts with `table`, `part` (the element
    /// id, or None), `axis` (0 or 1), `first` and `total` (s), and in the
    /// unit the engine reads the axis in (SI, but the climate demand's
    /// outside temperature in °C) `furthest` (the axis argument furthest
    /// outside at the steps' ends,
    /// NaN when not seen), `edge` (the data's edge it was past), `t_furthest`,
    /// `lo` and `hi` (the axis's first and last point), and `warning` (the
    /// run's words for it, among `report["warnings"]`).
    #[getter]
    fn table_outside<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let out = PyList::empty(py);
        for t in &self.out.result.report.table_outside {
            let d = float_dict(
                py,
                &[
                    ("first", t.first),
                    ("total", t.total),
                    ("furthest", t.furthest),
                    ("edge", t.edge),
                    ("t_furthest", t.t_furthest),
                    ("lo", t.lo),
                    ("hi", t.hi),
                ],
            )?;
            d.set_item("table", &t.table)?;
            d.set_item("part", core::part_of(&self.built, &t.table))?;
            d.set_item("axis", t.axis)?;
            d.set_item("warning", &t.warning)?;
            out.append(d)?;
        }
        Ok(out)
    }

    /// Each table read of the run's model, one for each place a part reads
    /// a table (an Engine reads its fuel map at three torques) and each
    /// axis of it: dicts with `table`, `part` (the element id, or None),
    /// `axis` (0 or 1) and `values`, the abscissa it read that axis at at
    /// each of `times` (a NumPy array, in the unit `table_outside` gives
    /// that axis in; NaN where the run did not record what it needs).
    #[getter]
    fn table_reads<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let out = PyList::empty(py);
        for (table, axis, values) in core::table_reads(&self.built, &self.out) {
            let d = PyDict::new(py);
            d.set_item("part", core::part_of(&self.built, &table))?;
            d.set_item("values", copy(py, &values, || format!("the reads of {table}"))?)?;
            d.set_item("table", table)?;
            d.set_item("axis", axis)?;
            out.append(d)?;
        }
        Ok(out)
    }

    /// The range table `table`'s axis `axis` covers where the run reads it
    /// at `before`, the arguments of the axes before it (one sequence each,
    /// of equal length, in the unit `table_outside` gives those axes in):
    /// where the axis's data cover different ranges (a two-axis table whose
    /// sheets do), the overlap of those the read uses with a nonzero weight
    /// (`lsim_ir::interp::Table::range_at`), else its first and last point.
    /// Two NumPy arrays, the range's start and end at each point; None for
    /// a table the run's model does not have.
    #[pyo3(signature = (table, axis, before))]
    fn table_range<'py>(
        &self,
        py: Python<'py>,
        table: &str,
        axis: usize,
        before: Vec<Vec<f64>>,
    ) -> PyResult<Option<(Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
        use lsim_ir::runtime::ModelFunctions;
        let model = &self.built.model;
        let Some(k) = model.info.table_names.iter().position(|n| n == table) else {
            return Ok(None);
        };
        let Some(t) = model.jit.table_interp(k as u32) else { return Ok(None) };
        if axis >= t.dims() || before.len() != axis {
            return Err(PyValueError::new_err(format!(
                "table_range: {table} has {} axes; axis {axis} needs {axis} sequences before it",
                t.dims()
            )));
        }
        let n = before.first().map_or(1, Vec::len);
        let (mut lo, mut hi) = (Vec::with_capacity(n), Vec::with_capacity(n));
        let mut args = vec![0.0; axis + 1];
        for i in 0..n {
            for (j, b) in before.iter().enumerate() {
                args[j] = b.get(i).copied().unwrap_or(f64::NAN);
            }
            let (a, b) = t.range_at(axis, &args);
            lo.push(a);
            hi.push(b);
        }
        let what = || format!("the ranges of {table}");
        Ok(Some((copy(py, &lo, what)?, copy(py, &hi, what)?)))
    }

    /// The events, in order: dicts with `t`, `label` and `kind`.
    #[getter]
    fn events<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let out = PyList::empty(py);
        for e in &self.out.result.events {
            let d = PyDict::new(py);
            d.set_item("t", e.t)?;
            d.set_item("label", &e.label)?;
            d.set_item(
                "kind",
                match e.kind {
                    lsim_solve::EventKind::When(_) => "when",
                    lsim_solve::EventKind::Mode(_) => "mode",
                    lsim_solve::EventKind::Block(_) => "block",
                    lsim_solve::EventKind::Time(_) => "time",
                    lsim_solve::EventKind::States(_) => "states",
                    lsim_solve::EventKind::Cell(_) => "cell",
                    lsim_solve::EventKind::Params(_) => "params",
                },
            )?;
            out.append(d)?;
        }
        Ok(out)
    }

    /// What the run did: steps, events, backend, wall seconds, notes,
    /// warnings, the integrator's error estimate and the energy closure;
    /// where a RunControl stopped it (`stopped`, s, or None) and the
    /// parameter changes it made (`edits`: dicts with `t`, the point the
    /// run had reached when it took the change, `at`, when it made it, and
    /// `params`, each parameter that changed there by engine name, SI;
    /// `simulate(edits=[(t, params), ...])` makes them again, bit for bit).
    #[getter]
    fn report<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let (o, r) = (&self.out, &self.out.result);
        let s = &r.report;
        let d = PyDict::new(py);
        d.set_item("stopped", s.stopped)?;
        let edits = PyList::empty(py);
        let names = self.built.model.param_names();
        let mut before: &[f64] = &o.params;
        for (t, made, p) in &o.edits {
            let x = PyDict::new(py);
            x.set_item("t", *t)?;
            x.set_item("at", *made)?;
            let changed = PyDict::new(py);
            for ((name, a), b) in names.iter().zip(before).zip(p) {
                if a.to_bits() != b.to_bits() {
                    changed.set_item(*name, *b)?;
                }
            }
            x.set_item("params", changed)?;
            edits.append(x)?;
            before = p;
        }
        d.set_item("edits", edits)?;
        d.set_item("steps", r.stats.steps)?;
        d.set_item("events", r.events.len())?;
        d.set_item("backend", r.backend)?;
        d.set_item("method", &s.method)?;
        d.set_item("wall_seconds", o.wall_seconds)?;
        d.set_item("rtol", s.rtol)?;
        d.set_item("atol", s.atol)?;
        d.set_item("t_end", o.t_end)?;
        d.set_item("output_step", o.output_step)?;
        d.set_item("reran_to_finish", o.reran)?;
        let scripts = PyDict::new(py);
        for (label, runner) in &o.scripts {
            scripts.set_item(label, *runner)?;
        }
        d.set_item("scripts", scripts)?;
        d.set_item("rhs_evals", r.stats.rhs_evals)?;
        d.set_item("jac_evals", r.stats.jac_evals)?;
        d.set_item("err_test_fails", r.stats.err_test_fails)?;
        d.set_item("restarts", r.stats.restarts)?;
        d.set_item("block_ticks", s.block_ticks)?;
        d.set_item("impulses", s.impulses)?;
        d.set_item("notes", &s.notes)?;
        d.set_item("warnings", &s.warnings)?;
        let asserts = PyList::empty(py);
        for a in &s.asserts {
            let x = PyDict::new(py);
            x.set_item("t", a.t)?;
            x.set_item("message", &a.message)?;
            asserts.append(x)?;
        }
        d.set_item("asserts", asserts)?;
        let acc = PyDict::new(py);
        acc.set_item("worst_local", s.error.worst_local)?;
        acc.set_item("worst_local_var", &s.error.worst_local_var)?;
        d.set_item("accuracy", acc)?;
        d.set_item("energy_closure", r.energy.as_ref().map(|e| e.relative_closure))?;
        if let Some(f) = &o.fast {
            // a fast-mode run's (`fast`): its step, work, flags and events
            let x = PyDict::new(py);
            x.set_item("step", f.step)?;
            x.set_item("method", f.report.method)?;
            x.set_item("steps", f.report.steps)?;
            x.set_item("newton_restarts", f.report.newton_restarts)?;
            x.set_item("step_redos", f.report.step_redos)?;
            x.set_item("max_error", f.report.max_error)?;
            x.set_item("max_error_at", f.report.max_error_at)?;
            let flags = PyList::empty(py);
            for g in &f.flags {
                let y = float_dict(
                    py,
                    &[("t_start", g.t_start), ("t_end", g.t_end), ("worst_excess", g.worst_excess)],
                )?;
                y.set_item("label", &g.label)?;
                y.set_item("part", &g.part)?;
                y.set_item("upper", g.upper)?;
                y.set_item("unit", &g.unit)?;
                flags.append(y)?;
            }
            x.set_item("flags", flags)?;
            let events = PyList::empty(py);
            for e in &f.events {
                let y = PyDict::new(py);
                y.set_item("t", e.t)?;
                y.set_item("label", &e.label)?;
                events.append(y)?;
            }
            x.set_item("events", events)?;
            d.set_item("fast", x)?;
        }
        Ok(d)
    }

    /// The energy books (see DESIGN.md), or None when the run kept none.
    #[getter]
    fn energy<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyDict>>> {
        self.out.result.energy.as_ref().map(|e| energy_dict(py, e)).transpose()
    }

    /// Today's summary figures: dicts with `key`, `label`, `value`, `unit`.
    #[getter]
    fn figures<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let out = PyList::empty(py);
        for Figure { key, label, value, unit } in &self.out.figures {
            let d = PyDict::new(py);
            d.set_item("key", key)?;
            d.set_item("label", label)?;
            d.set_item("value", *value)?;
            d.set_item("unit", unit)?;
            out.append(d)?;
        }
        Ok(out)
    }

    fn __repr__(&self) -> String {
        let r = &self.out.result;
        format!(
            "<lightsim_engine.Run {} points to t = {} s, {} steps>",
            r.times.len(),
            r.times.last().copied().unwrap_or(0.0),
            r.stats.steps
        )
    }
}

// ---- the model -------------------------------------------------------------

/// The parameter values a model runs with: what `set_params` set (kept by
/// name so that the model's own base values stay the base) and the whole
/// vector they give.
#[derive(Default)]
struct ParamState {
    set: BTreeMap<String, f64>,
    values: Vec<f64>,
}

/// The run a RunControl serves: its model, and every parameter change set
/// so far (the model's own `set_params` first).
type Serving = (Arc<core::Built>, Vec<(String, f64)>);

/// One run's control: stop it, take its output points as it records
/// them, change its parameters while it goes (`model.simulate(control=c)`,
/// one run each). Safe to call from any thread while the run goes in
/// another: the run never waits for the interpreter's lock on it, and
/// `points` lets go of the lock while it waits. The points go through a
/// queue of at most `queue` points (0, the default: none are kept, for a
/// stop and changes alone): while it is full the run waits for its reader
/// (who paces the run so), unless the run was told to stop or the reader
/// closed the control.
#[pyclass(module = "lightsim_engine", frozen)]
struct RunControl {
    inner: Arc<core::Control>,
    /// the run it serves, once given to one: its model, and every
    /// parameter change set so far (the model's own `set_params` first)
    serving: Mutex<Option<Serving>>,
}

#[pymethods]
impl RunControl {
    #[new]
    #[pyo3(signature = (queue=0))]
    fn new(queue: usize) -> RunControl {
        RunControl { inner: Arc::new(core::Control::new(queue)), serving: Mutex::new(None) }
    }

    /// Stops the run where it is: it ends at the end of the step it takes,
    /// with a last output point there (`run.report["stopped"]`).
    fn cancel(&self) {
        self.inner.cancel();
    }

    /// The reader goes: the run waits for no point any more.
    fn close(&self) {
        self.inner.close();
    }

    /// Whether the run was told to stop.
    #[getter]
    fn cancelled(&self) -> bool {
        self.inner.cancelled()
    }

    /// Whether the run has ended (every point it gives is waiting in the
    /// queue, or taken).
    #[getter]
    fn finished(&self) -> bool {
        self.inner.finished()
    }

    /// The time the run reached, s (its progress: `t / t_end`).
    #[getter]
    fn t(&self) -> f64 {
        self.inner.progress().0
    }

    /// The end of the run going, s.
    #[getter]
    fn t_end(&self) -> f64 {
        self.inner.progress().1
    }

    /// The channels each point holds, in order: today's names
    /// (`element:port`), the values in today's display units.
    #[getter]
    fn channels(&self) -> Vec<String> {
        self.inner.channel_names()
    }

    /// The output points recorded since the last call, each `(t, values)`
    /// (in `channels`' order; the result's values bit for bit): waits up
    /// to `timeout` s for the first while the run goes, without the
    /// interpreter's lock; an empty list when none came.
    #[pyo3(signature = (timeout=0.1))]
    fn points(&self, py: Python<'_>, timeout: f64) -> Vec<core::Point> {
        let wait = std::time::Duration::from_secs_f64(timeout.clamp(0.0, 3600.0));
        let inner = Arc::clone(&self.inner);
        py.detach(move || inner.take(wait))
    }

    /// Changes parameters of the run going (engine names, SI values) from
    /// its next output time on, an event there (`run.report["edits"]` says
    /// when). Checked as `Model.set_params` checks them, on top of the
    /// changes made before; a value bound to another parameter may be
    /// given only as the others make it. All or none: a bad name or value
    /// raises ValueError and changes nothing.
    fn set_params(&self, py: Python<'_>, values: &Bound<'_, PyAny>) -> PyResult<()> {
        let changes = changes_of(values)?.map_err(PyValueError::new_err)?;
        let mut serving = self.serving.lock().unwrap_or_else(|e| e.into_inner());
        let Some((built, set)) = serving.as_mut() else {
            return Err(PyValueError::new_err(
                "the control serves no run yet: give it to Model.simulate(control=...)",
            ));
        };
        if self.inner.finished() {
            return Err(PyValueError::new_err("the run has ended"));
        }
        let built = Arc::clone(built);
        let mut next = set.clone();
        let params = py
            .detach(|| core::params_after(&built, &mut next, &changes))
            .map_err(PyValueError::new_err)?;
        self.inner
            .give(lsim_solve::ParamEdit { from: 0.0, at: None, params })
            .map_err(PyValueError::new_err)?;
        *set = next;
        Ok(())
    }

    fn __repr__(&self) -> String {
        let (t, t_end) = self.inner.progress();
        format!("<lightsim_engine.RunControl at t = {t} s of {t_end} s>")
    }
}

/// A case built and ready to run.
#[pyclass(module = "lightsim_engine", frozen)]
struct Model {
    built: Arc<core::Built>,
    params: Mutex<ParamState>,
}

impl Model {
    fn state(&self) -> std::sync::MutexGuard<'_, ParamState> {
        self.params.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[allow(clippy::too_many_arguments)]
fn run_options(
    rtol: f64,
    atol: f64,
    output_step: Option<f64>,
    t_end: Option<f64>,
    native_scripts: bool,
    time_limit: Option<f64>,
    memory_limit: Option<f64>,
) -> RunOptions {
    RunOptions {
        rtol,
        atol,
        output_step,
        t_end,
        native_scripts,
        time_limit,
        memory_limit: memory_limit.unwrap_or(core::MAX_RESULT_BYTES),
        ..Default::default()
    }
}

#[pymethods]
impl Model {
    /// How it was built: sizes, prepare and compile seconds, cache hit,
    /// structure key, warnings (a list of diagnostic dicts), the case.
    #[getter]
    fn report<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let b = &self.built;
        let r = b.build_report();
        let d = PyDict::new(py);
        let sizes = PyDict::new(py);
        sizes.set_item("states", r.sizes.0)?;
        sizes.set_item("iteration_variables", r.sizes.1)?;
        sizes.set_item("assignments", r.sizes.2)?;
        sizes.set_item("aliases", r.sizes.3)?;
        sizes.set_item("flat_variables", r.flat.0)?;
        sizes.set_item("flat_equations", r.flat.1)?;
        sizes.set_item("parameters", b.model.info.params.len())?;
        sizes.set_item("code_bytes", r.code_bytes)?;
        d.set_item("sizes", sizes)?;
        d.set_item("import_seconds", b.import_seconds)?;
        d.set_item("prepare_seconds", r.prepare_seconds)?;
        d.set_item("compile_seconds", r.compile_seconds)?;
        d.set_item("build_seconds", r.build_seconds + b.import_seconds)?;
        d.set_item("cache_hit", r.cache_hit)?;
        d.set_item("cache_key", &r.cache_key)?;
        d.set_item("structure_key", &r.structure_key)?;
        d.set_item("warnings", diag_list(py, &b.warnings())?)?;
        d.set_item("instances", &b.rep.instances)?;
        let run = &b.rep.run;
        let case = PyDict::new(py);
        case.set_item("id", &b.case_id)?;
        case.set_item("name", &run.name)?;
        case.set_item("kind", format!("{:?}", run.kind).to_lowercase())?;
        case.set_item("duration", run.duration)?;
        case.set_item("output_step", run.output_dt())?;
        let blocks = PyList::empty(py);
        for s in &b.rep.sampled {
            let x = PyDict::new(py);
            x.set_item("id", &s.element)?;
            x.set_item("label", &s.label)?;
            x.set_item(
                "kind",
                match s.kind {
                    lsim_project::import::SampledKind::Script { .. } => "script",
                    lsim_project::import::SampledKind::Fmu { .. } => "fmu",
                    lsim_project::import::SampledKind::TractionControl => "traction_control",
                    lsim_project::import::SampledKind::Pid => "pid",
                    lsim_project::import::SampledKind::Hold => "hold",
                },
            )?;
            x.set_item("period", s.period)?;
            blocks.append(x)?;
        }
        case.set_item("sampled_blocks", blocks)?;
        d.set_item("case", case)?;
        Ok(d)
    }

    /// The engine's variables (what `simulate(trace=...)` and
    /// `run.engine_channels` name), and today's channels (`element:port`).
    fn var_names(&self) -> (Vec<String>, Vec<String>) {
        let b = &self.built;
        (b.model.info.var_names.clone(), b.rep.channels.keys().cloned().collect())
    }

    /// The engine names of the parameters.
    fn param_names(&self) -> Vec<String> {
        self.built.model.param_names().into_iter().map(String::from).collect()
    }

    /// The parameters' current values (SI) by engine name: the model's
    /// own, with what `set_params` set.
    fn params<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let values = self.state().values.clone();
        let out = PyDict::new(py);
        for (name, v) in self.built.model.param_names().into_iter().zip(values) {
            out.set_item(name, v)?;
        }
        Ok(out)
    }

    /// Sets parameters by their engine names (SI values) for the runs that
    /// follow; no rebuild. All or none: a bad name or value raises
    /// ValueError with the engine's message and changes nothing.
    fn set_params(&self, values: &Bound<'_, PyAny>) -> PyResult<()> {
        let changes = changes_of(values)?.map_err(PyValueError::new_err)?;
        let mut st = self.state();
        let mut set = st.set.clone();
        set.extend(changes);
        let list: Vec<(String, f64)> = set.iter().map(|(k, v)| (k.clone(), *v)).collect();
        let values = self.built.model.params_with(&list).map_err(PyValueError::new_err)?;
        *st = ParamState { set, values };
        Ok(())
    }

    /// Runs the case and returns a Run. The GIL is released while the
    /// engine runs. `scripts` maps a Script part's id (or label) to a
    /// function `f(t, dt, inputs: dict) -> dict | None`, which is what runs
    /// for it; with `native_scripts` (the default) a part given none runs
    /// its own code on the engine's runner of a subset of Python, and fails
    /// plainly when the code is outside it. `run.report["scripts"]` says
    /// which ran; a key of `scripts` that names no Script part, or a part
    /// named by two keys (its id and its label), is a ValueError. A grid of
    /// more than 1e7 output points, or whose results would take more than
    /// `memory_limit` bytes (default 4 GB), is refused, and a run whose
    /// events would take more fails `RUN-MEMORY-LIMIT`; results read without
    /// the memory left for them raise MemoryError. A run that takes longer
    /// than `time_limit` s by the wall clock (default: no limit) fails
    /// `RUN-TIME-LIMIT` (a ModelError, the time it reached in its message).
    /// `trace` names channels
    /// (today's `element:port`, or the engine's own variables) to sample
    /// from the dense output every `trace_step` s and at the run's end,
    /// besides the output grid and without changing it (`run.trace`).
    /// `windows` maps names of the same kind to a span of time, s (0 or
    /// more), whose highest moving average to keep (`run.windows`).
    /// `control` (a RunControl, one run each) stops the run, takes its
    /// output points as it records them and changes its parameters while it
    /// goes, from another thread; `edits` are parameter changes at times of
    /// their own, a list of `(t, {engine name: SI value})`, each on top of
    /// the ones before and checked as `set_params` checks them (a run's
    /// live changes made again: `run.report["edits"]` gives them). `fmus`
    /// maps an FMU part's id (or label) to a function `f(t, h, inputs: dict)
    /// -> dict`, called at the start and at every multiple of the part's
    /// period from 0 s, which steps the FMU to `t` and returns its outputs
    /// there (held until the next call); the engine loads no FMU's code, so
    /// an FMU part given none fails the run (`RUN-FMU`), and a key that
    /// names no FMU part is a ValueError. `dropped(part id, key)` is called
    /// the first time a part on the engine's runner returns a key that is
    /// not one of its outputs (its value is dropped, as a function's is).
    #[pyo3(signature = (rtol=1e-6, atol=1e-8, output_step=None, t_end=None, scripts=None, native_scripts=true, trace=None, trace_step=0.1, windows=None, control=None, edits=None, fmus=None, time_limit=None, memory_limit=None, dropped=None))]
    #[allow(clippy::too_many_arguments)]
    fn simulate(
        &self,
        py: Python<'_>,
        rtol: f64,
        atol: f64,
        output_step: Option<f64>,
        t_end: Option<f64>,
        scripts: Option<&Bound<'_, PyAny>>,
        native_scripts: bool,
        trace: Option<Vec<String>>,
        trace_step: f64,
        windows: Option<BTreeMap<String, f64>>,
        control: Option<Py<RunControl>>,
        edits: Option<Vec<(f64, Bound<'_, PyAny>)>>,
        fmus: Option<&Bound<'_, PyAny>>,
        time_limit: Option<f64>,
        memory_limit: Option<f64>,
        dropped: Option<Py<PyAny>>,
    ) -> PyResult<Run> {
        let scripts = scripts_of(scripts, "scripts")?;
        core::check_script_keys(&self.built, scripts.keys(), false).map_err(|f| to_err(py, f))?;
        let fmus = scripts_of(fmus, "fmus")?;
        core::check_script_keys(&self.built, fmus.keys(), true).map_err(|f| to_err(py, f))?;
        let factory = host_factory(scripts, fmus, dropped);
        let params = self.state().values.clone();
        let built = Arc::clone(&self.built);
        let mut opts =
            run_options(rtol, atol, output_step, t_end, native_scripts, time_limit, memory_limit);
        let mut set: Vec<(String, f64)> =
            self.state().set.iter().map(|(k, v)| (k.clone(), *v)).collect();
        for (t, changes) in edits.unwrap_or_default() {
            if !t.is_finite() {
                return Err(PyValueError::new_err(format!(
                    "edits: a time must be a number, not {t}"
                )));
            }
            let changes = changes_of(&changes)?.map_err(PyValueError::new_err)?;
            let p = core::params_after(&built, &mut set, &changes)
                .map_err(|m| PyValueError::new_err(format!("edits at t = {t} s: {m}")))?;
            opts.edits.push((t, p));
        }
        if let Some(c) = &control {
            let c = c.get();
            let mut serving = c.serving.lock().unwrap_or_else(|e| e.into_inner());
            if serving.is_some() {
                return Err(PyValueError::new_err(
                    "this RunControl serves a run already: one each",
                ));
            }
            *serving = Some((Arc::clone(&built), set));
            opts.control = Some(Arc::clone(&c.inner));
        }
        if let Some(names) = &trace {
            let channels = core::trace_channels(&built, names).map_err(|f| to_err(py, f))?;
            opts.trace = Some(lsim_solve::TraceSpec { step: trace_step, channels });
        }
        let (window_names, spans): (Vec<String>, Vec<f64>) =
            windows.unwrap_or_default().into_iter().unzip();
        let channels = core::trace_channels(&built, &window_names).map_err(|f| to_err(py, f))?;
        opts.windows = channels.into_iter().zip(spans).collect();
        let ran = py.detach(|| core::run(&built, &params, &opts, &factory));
        if let Some(c) = &opts.control {
            c.end(); // (however it ended: its reader stops waiting)
        }
        let mut out = ran.map_err(|f| to_err(py, f))?;
        out.trace_names = trace;
        out.window_names = window_names;
        Ok(Run::new(built, out))
    }

    /// Runs the case for several parameter sets (dicts of engine names →
    /// SI values, on top of what `set_params` set), in parallel on up to
    /// `threads` threads with the GIL released. Returns a list with a Run,
    /// or the exception it would have raised, for each set. Script parts
    /// run as in `simulate` (a key of `scripts` that names no Script part,
    /// or a part named twice, is a ValueError); a Script function is shared
    /// by all the runs: give
    /// a sweep stateless functions.
    #[pyo3(signature = (sets, threads=4, rtol=1e-6, atol=1e-8, output_step=None, t_end=None, scripts=None, native_scripts=true, time_limit=None, memory_limit=None))]
    #[allow(clippy::too_many_arguments)]
    fn sweep(
        &self,
        py: Python<'_>,
        sets: &Bound<'_, PyAny>,
        threads: usize,
        rtol: f64,
        atol: f64,
        output_step: Option<f64>,
        t_end: Option<f64>,
        scripts: Option<&Bound<'_, PyAny>>,
        native_scripts: bool,
        time_limit: Option<f64>,
        memory_limit: Option<f64>,
    ) -> PyResult<Vec<Py<PyAny>>> {
        if threads == 0 {
            return Err(PyValueError::new_err("threads must be at least 1"));
        }
        let mut parsed: Vec<Result<Vec<(String, f64)>, String>> = vec![];
        for item in sets.try_iter()? {
            parsed.push(changes_of(&item?)?);
        }
        let scripts = scripts_of(scripts, "scripts")?;
        core::check_script_keys(&self.built, scripts.keys(), false).map_err(|f| to_err(py, f))?;
        // (an FMU part's host keeps the FMU's state: a sweep's runs could not
        // share one, so a sweep gives none and such a part fails RUN-FMU)
        let factory = host_factory(scripts, Scripts::new(), None);
        let current: Vec<(String, f64)> =
            self.state().set.iter().map(|(k, v)| (k.clone(), *v)).collect();
        let built = Arc::clone(&self.built);
        let opts =
            run_options(rtol, atol, output_step, t_end, native_scripts, time_limit, memory_limit);
        let results = py.detach(|| {
            core::par_map(parsed.len(), threads, |i| {
                let changes = parsed[i].clone().map_err(Failure::Value)?;
                let mut all = current.clone();
                all.extend(changes);
                let params = built.model.params_with(&all).map_err(Failure::Value)?;
                core::run(&built, &params, &opts, &factory)
            })
        });
        results
            .into_iter()
            .map(|r| match r {
                Ok(out) => Ok(Py::new(py, Run::new(Arc::clone(&self.built), out))?.into_any()),
                Err(f) => Ok(to_err(py, f).into_value(py).into_any()),
            })
            .collect()
    }

    fn __repr__(&self) -> String {
        let b = &self.built;
        format!("<lightsim_engine.Model case '{}' ({})>", b.case_id, b.rep.run.name)
    }
}

/// A dict of parameter changes: Err (inside) when a value is not a number,
/// so a sweep can report it for its set alone.
fn changes_of(item: &Bound<'_, PyAny>) -> PyResult<Result<Vec<(String, f64)>, String>> {
    let dict = item
        .cast::<PyDict>()
        .map_err(|_| PyTypeError::new_err("a parameter set must be a dict of name → value"))?;
    let mut out = vec![];
    for (k, v) in dict.iter() {
        let name: String =
            k.extract().map_err(|_| PyTypeError::new_err("parameter names must be text"))?;
        match v.extract::<f64>() {
            Ok(x) => out.push((name, x)),
            Err(_) => return Ok(Err(format!("'{name}' must be a number"))),
        }
    }
    Ok(Ok(out))
}

// ---- functions -------------------------------------------------------------

/// Text components (`texts`): element id → the part's component in the
/// text format, built in the place of the definition the import makes for
/// it (core::with_texts).
fn texts_of(texts: Option<BTreeMap<String, String>>) -> BTreeMap<String, String> {
    texts.unwrap_or_default()
}

/// Imports, prepares (through `cache_dir` when given) and compiles a case
/// of a project (its JSON text). The GIL is released. `cycles_dir` is the
/// folder of the bundled drive cycles (default: the repository's).
/// `table_cells`: which table reads at a state are held in their cells
/// (DESIGN.md §8.2): `"auto"` (the default: every read that jumps, on
/// either form), `"off"`, `"jumps"` or `"kinks"`; another word raises
/// `ValueError`.
/// `texts` maps a part's element id to a component in the text format
/// (engine/docs/text-format.md) the part is built from in the place of the
/// definition the import makes for it (`part_text` prints that one): the
/// same ports, every parameter the part's values set; a ModelError
/// `TEXT-PARSE`, `TEXT-PORTS`, `TEXT-PARAMS`, `TEXT-NO-PART` or
/// `TEXT-SAMPLED` (a Script, an FMU, a Traction Control) otherwise.
#[pyfunction]
#[pyo3(signature = (project_json, case_id, cache_dir=None, cycles_dir=None, table_cells="auto", texts=None))]
fn build(
    py: Python<'_>,
    project_json: &str,
    case_id: &str,
    cache_dir: Option<PathBuf>,
    cycles_dir: Option<PathBuf>,
    table_cells: &str,
    texts: Option<BTreeMap<String, String>>,
) -> PyResult<Model> {
    let cells = lsim_engine::TableCells::from_name(table_cells).ok_or_else(|| {
        PyValueError::new_err(format!(
            "table_cells is \"auto\", \"off\", \"jumps\" or \"kinks\", not {table_cells:?}"
        ))
    })?;
    let texts = texts_of(texts);
    let built = py
        .detach(|| core::build(project_json, case_id, cache_dir, cycles_dir, cells, &texts))
        .map_err(|f| to_err(py, f))?;
    let values = built.model.info.params.clone();
    Ok(Model {
        built: Arc::new(built),
        params: Mutex::new(ParamState { set: BTreeMap::new(), values }),
    })
}

/// The definition the import makes for one part of a case (by its element
/// id), printed in the text format: a text component `build(texts=...)`
/// builds the part from in its place, the same model.
#[pyfunction]
fn part_text(py: Python<'_>, project_json: &str, case_id: &str, element: &str) -> PyResult<String> {
    py.detach(|| core::part_text(project_json, case_id, element)).map_err(|f| to_err(py, f))
}

/// A lap case's model (lsim-lap): the case's car as fast mode's inverse
/// model with the lap variants of its Race Track, Vehicle and wheels,
/// solved one instant at a time for a lap's speed profile
/// (`LapModel.solve`). `texts` as `build`'s.
#[pyfunction]
#[pyo3(signature = (project_json, case_id, cycles_dir=None, texts=None))]
fn lap_model(
    py: Python<'_>,
    project_json: &str,
    case_id: &str,
    cycles_dir: Option<PathBuf>,
    texts: Option<BTreeMap<String, String>>,
) -> PyResult<LapModel> {
    let texts = texts_of(texts);
    let (built, parts) = py
        .detach(|| core::build_lap(project_json, case_id, cycles_dir, &texts))
        .map_err(|f| to_err(py, f))?;
    let values = built.model.info.params.clone();
    Ok(LapModel {
        built: Arc::new(built),
        parts,
        params: Mutex::new(ParamState { set: BTreeMap::new(), values }),
    })
}

/// The laps driven so far, the parameters the next lap takes, and the
/// last profile solved.
#[derive(Default)]
struct DriveState {
    params: ParamState,
    car: Option<lsim_lap::State>,
    track: Option<lsim_lap::Track>,
    opt: lsim_lap::LapOptions,
    prof: Option<lsim_lap::Profile>,
    run: Option<lsim_engine::lsim_fast::FastResult>,
    seconds: f64,
}

/// A lap case's laps driven one after another (`LapModel.laps()`):
/// `solve` a lap's profile from the car's state where the last lap
/// ended, `drive` it (its energy pass, joined onto the laps before),
/// `finish` for the run.
#[pyclass(module = "lightsim_engine", frozen)]
struct LapDrive {
    built: Arc<core::Built>,
    parts: lsim_lap::Parts,
    quantities: Vec<lsim_engine::lsim_ir::expr::Expr>,
    state: Mutex<DriveState>,
}

fn books_map(b: &lsim_engine::FastBooks) -> BTreeMap<String, f64> {
    [
        ("supplied", b.supplied),
        ("lost", b.lost),
        ("stored_change", b.stored_change),
        ("settling", b.settling),
        ("closure", b.closure),
        ("throughput", b.throughput),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect()
}

#[pymethods]
impl LapDrive {
    /// Sets runtime parameters (engine names, SI) on top of those set
    /// before, for the laps solved from now on (a live edit, taken at the
    /// next lap's start); one bound to another parameter may be given only
    /// as the others make it (a model built with the edit gives them all).
    fn set_params(&self, values: BTreeMap<String, f64>) -> PyResult<()> {
        let mut st = self.state.lock().map_err(|_| PyValueError::new_err("poisoned"))?;
        let mut set: Vec<(String, f64)> = st.params.set.clone().into_iter().collect();
        let changes: Vec<(String, f64)> = values.into_iter().collect();
        st.params.values =
            core::params_after(&self.built, &mut set, &changes).map_err(PyValueError::new_err)?;
        st.params.set = set.into_iter().collect();
        Ok(())
    }

    /// The next lap's profile, as `LapModel.solve`'s, from the car's state
    /// where the last lap driven ended (the model's own start before the
    /// first).
    #[pyo3(signature = (kappa, sin_t, ds, closed, v_start, coast=0.0, more=false, stop=false))]
    #[allow(clippy::too_many_arguments)]
    fn solve<'py>(
        &self,
        py: Python<'py>,
        kappa: Vec<f64>,
        sin_t: Vec<f64>,
        ds: f64,
        closed: bool,
        v_start: f64,
        coast: f64,
        more: bool,
        stop: bool,
    ) -> PyResult<Bound<'py, PyDict>> {
        let mut st = self.state.lock().map_err(|_| PyValueError::new_err("poisoned"))?;
        let track = lsim_lap::Track { kappa, sin_t, ds, closed };
        let opt = lsim_lap::LapOptions { v_start, coast, more, stop, ..Default::default() };
        let t0 = std::time::Instant::now();
        let (model, params, parts, car) =
            (&self.built.model, &st.params.values, &self.parts, st.car.as_ref());
        let prof = py
            .detach(|| lsim_lap::solve(model, params, parts, &track, &opt, car))
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        let seconds = t0.elapsed().as_secs_f64();
        st.seconds += seconds;
        st.track = Some(track);
        st.opt = opt;
        st.prof = Some(prof.clone());
        profile_dict(py, prof, seconds)
    }

    /// The energy pass along the last profile solved: with `keep` it is
    /// joined onto the laps before and the next lap starts where it ends;
    /// without, it is only measured (a lift-and-coast share tried). A dict
    /// of the lap's `books` (supplied, lost, stored_change, closure,
    /// throughput, J), the `end` values of the channels `names` (SI, NaN
    /// for a name not recorded), its `flags` (each as `Run.report`'s, its
    /// times from the lap's start) and its `seconds`.
    #[pyo3(signature = (keep=true, names=vec![]))]
    fn drive<'py>(
        &self,
        py: Python<'py>,
        keep: bool,
        names: Vec<String>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let mut st = self.state.lock().map_err(|_| PyValueError::new_err("poisoned"))?;
        let (Some(track), Some(prof)) = (st.track.as_ref(), st.prof.as_ref()) else {
            return Err(PyValueError::new_err("no lap solved to drive"));
        };
        let t0 = std::time::Instant::now();
        let (model, params, q, car, parts, opt) = (
            &self.built.model,
            &st.params.values,
            &self.quantities,
            st.car.as_ref(),
            &self.parts,
            &st.opt,
        );
        let (prof, r, resolves) = py
            .detach(|| lsim_lap::drive_resolving(model, params, parts, track, prof, opt, car, q))
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        let seconds = t0.elapsed().as_secs_f64();
        st.seconds += seconds;
        let d = PyDict::new(py);
        d.set_item("books", books_map(&model.books(&r)))?;
        let end = PyDict::new(py);
        for n in &names {
            let x = r.channel(n).and_then(|c| c.last().copied()).unwrap_or(f64::NAN);
            end.set_item(n, x)?;
        }
        d.set_item("end", end)?;
        let flags = PyList::empty(py);
        for f in &r.flags {
            flags.append((
                f.t_start,
                f.t_end,
                f.label.clone(),
                f.part.clone(),
                f.upper,
                f.worst_excess,
                f.unit.clone(),
            ))?;
        }
        d.set_item("flags", flags)?;
        d.set_item("seconds", seconds)?;
        // where the lap was solved again: how many times, and its profile now
        d.set_item("resolves", resolves)?;
        if resolves > 0 {
            d.set_item("profile", profile_dict(py, prof.clone(), 0.0)?)?;
        }
        if keep {
            st.car = Some(lsim_lap::State::end_of(&r));
            st.run = Some(lsim_lap::join(st.run.take(), r));
        }
        Ok(d)
    }

    /// The laps' energy books together, as `drive`'s (None before a lap
    /// is kept).
    fn books(&self) -> PyResult<Option<BTreeMap<String, f64>>> {
        let st = self.state.lock().map_err(|_| PyValueError::new_err("poisoned"))?;
        Ok(st.run.as_ref().map(|r| books_map(&self.built.model.books(r))))
    }

    /// The laps kept, as one run (the `Run` that `fast` gives: channels,
    /// figures, the energy passes' flags, events and report, its step the
    /// energy pass's longest), or None before a lap is kept. The laps can
    /// go on after.
    fn finish(&self, py: Python<'_>) -> PyResult<Option<Run>> {
        let st = self.state.lock().map_err(|_| PyValueError::new_err("poisoned"))?;
        let Some(r) = st.run.clone() else { return Ok(None) };
        let t_end = *r.times.last().unwrap_or(&0.0);
        let (b, params, seconds) = (&self.built, st.params.values.clone(), st.seconds);
        let out = py
            .detach(|| {
                core::fast_output(
                    &b.project,
                    &b.rep,
                    &b.model,
                    params,
                    r,
                    lsim_lap::BOOKS_STEP,
                    t_end,
                    seconds,
                )
            })
            .map_err(|f| to_err(py, f))?;
        let mut out = out;
        out.result.energy =
            Some(self.built.model.fast_energy_books(&st.run.clone().unwrap_or_default()));
        Ok(Some(Run::new(Arc::clone(&self.built), out)))
    }

    fn __repr__(&self) -> String {
        format!("LapDrive({:?})", self.built.case_id)
    }
}

/// A lap case's model (`lap_model`).
#[pyclass(module = "lightsim_engine", frozen)]
struct LapModel {
    built: Arc<core::Built>,
    parts: lsim_lap::Parts,
    params: Mutex<ParamState>,
}

#[pymethods]
impl LapModel {
    /// Sets runtime parameters by their engine names (SI values) on top of
    /// those set before, for the next solves (Calibrate lap's grip scale
    /// and downforce); a structural one, a table or an unknown name is a
    /// ValueError.
    fn set_params(&self, values: BTreeMap<String, f64>) -> PyResult<()> {
        let mut st = self.params.lock().map_err(|_| PyValueError::new_err("poisoned"))?;
        let mut all = st.set.clone();
        all.extend(values);
        let pairs: Vec<(String, f64)> = all.iter().map(|(k, v)| (k.clone(), *v)).collect();
        let values = self.built.model.params_with(&pairs).map_err(PyValueError::new_err)?;
        st.set = all;
        st.values = values;
        Ok(())
    }

    /// One lap's speed profile on a track given point by point (`kappa`,
    /// 1/m, + left, and `sin_t`, the slope's sine, + uphill, a point every
    /// `ds` m), from `v_start` (m/s): a dict with `v` and `t` at each point,
    /// `code` and `cause` for each stretch (lsim_lap::Code, Cause), `apex`
    /// at each point (inf on a straight), `v_cap` (the highest speed the
    /// model solves at), `stats` (the point solver's work) and `seconds`.
    /// `coast` the share of lift-and-coast before each braking point,
    /// `more` a lap follows, `stop` it ends at a standstill. A car that
    /// cannot drive it is a ValueError saying where it stops.
    #[pyo3(signature = (kappa, sin_t, ds, closed, v_start, coast=0.0, more=false, stop=false))]
    #[allow(clippy::too_many_arguments)]
    fn solve<'py>(
        &self,
        py: Python<'py>,
        kappa: Vec<f64>,
        sin_t: Vec<f64>,
        ds: f64,
        closed: bool,
        v_start: f64,
        coast: f64,
        more: bool,
        stop: bool,
    ) -> PyResult<Bound<'py, PyDict>> {
        let params =
            self.params.lock().map_err(|_| PyValueError::new_err("poisoned"))?.values.clone();
        let track = lsim_lap::Track { kappa, sin_t, ds, closed };
        let opt = lsim_lap::LapOptions { v_start, coast, more, stop, ..Default::default() };
        let t0 = std::time::Instant::now();
        let built = Arc::clone(&self.built);
        let parts = self.parts.clone();
        let prof = py
            .detach(move || lsim_lap::solve(&built.model, &params, &parts, &track, &opt, None))
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        let seconds = t0.elapsed().as_secs_f64();
        profile_dict(py, prof, seconds)
    }

    /// A lap case's laps, driven one after another (`LapDrive`): each
    /// lap's profile from the car's state at its start, then its energy
    /// pass, joined into one run. With the parameters set now.
    fn laps(&self) -> PyResult<LapDrive> {
        let st = self.params.lock().map_err(|_| PyValueError::new_err("poisoned"))?;
        let (quantities, _) = self.built.model.books_quantities();
        Ok(LapDrive {
            built: Arc::clone(&self.built),
            parts: self.parts.clone(),
            quantities,
            state: Mutex::new(DriveState {
                params: ParamState { set: st.set.clone(), values: st.values.clone() },
                ..Default::default()
            }),
        })
    }

    /// The car at one instant: speed `v` (m/s), acceleration `a` (m/s²),
    /// on curvature `kappa` and slope `sin_t`, its states at the start: a
    /// dict with `sites` (each limit's label, part, value, lower and upper
    /// bound) and `vars` (every variable by name, SI), or None where the
    /// model has no answer there.
    #[pyo3(signature = (v, a, kappa=0.0, sin_t=0.0))]
    fn point<'py>(
        &self,
        py: Python<'py>,
        v: f64,
        a: f64,
        kappa: f64,
        sin_t: f64,
    ) -> PyResult<Option<Bound<'py, PyDict>>> {
        let params =
            self.params.lock().map_err(|_| PyValueError::new_err("poisoned"))?.values.clone();
        let m = &self.built.model;
        let mut s = m
            .point_solver(&params, &lsim_lap::prescribed(v, 0.0, kappa, sin_t))
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        if s.solve(&lsim_lap::prescribed(v, a, kappa, sin_t)).is_err() {
            return Ok(None);
        }
        let sites = s.sites();
        let d = PyDict::new(py);
        let list = PyList::empty(py);
        for (l, x) in m.limits.iter().zip(&sites) {
            list.append((l.label.clone(), l.part.clone(), x[0], x[1], x[2]))?;
        }
        d.set_item("sites", list)?;
        let vars = PyDict::new(py);
        for (name, x) in m.info.var_names.iter().zip(s.last_vars()) {
            vars.set_item(name, *x)?;
        }
        d.set_item("vars", vars)?;
        Ok(Some(d))
    }

    /// The parameters' current values (SI) by engine name: the model's
    /// own, with what `set_params` set (a live edit is the difference to
    /// these of a model built with it).
    fn params<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let values =
            self.params.lock().map_err(|_| PyValueError::new_err("poisoned"))?.values.clone();
        let out = PyDict::new(py);
        for (name, v) in self.built.model.param_names().into_iter().zip(values) {
            out.set_item(name, v)?;
        }
        Ok(out)
    }

    /// Each element id's instance name in the model (engine names are
    /// `instance.parameter`).
    #[getter]
    fn instances(&self) -> BTreeMap<String, String> {
        self.built.rep.instances.clone()
    }

    /// The parameters' values now (SI), by engine name: those set and the
    /// model's own; an unknown name is a ValueError.
    fn values(&self, names: Vec<String>) -> PyResult<BTreeMap<String, f64>> {
        let st = self.params.lock().map_err(|_| PyValueError::new_err("poisoned"))?;
        let flat = &self.built.model.prepared.flat;
        names
            .into_iter()
            .map(|n| match flat.find_param(&n) {
                Some(id) => Ok((n, st.values[id.0 as usize])),
                None => Err(PyValueError::new_err(format!("no parameter '{n}'"))),
            })
            .collect()
    }

    fn __repr__(&self) -> String {
        format!("LapModel({:?})", self.built.case_id)
    }
}

/// Fast mode (DESIGN.md section 10) on a drive-cycle case of a project (its
/// JSON text): the vehicle's speed prescribed from the cycle its Driver
/// follows, the Driver's pedal solved for, every `step` s (default 1 s), the
/// limits flagged, not acted on. A Run with today's channels and figures;
/// `report["fast"]` holds the step, the work, the `flags` (each stretch the
/// vehicle could not have followed: `t_start`, `t_end`, `label`, `part`,
/// `upper`, `worst_excess`, `unit`) and the `events`; `table_outside` the
/// table axes it read past their data, as a full run's, from its points.
/// Refused with a ModelError: `FAST-NO-CYCLE` (no cycle to prescribe: an
/// acceleration test, no Driver or Driving Task),
/// `FAST-SAMPLED-CONTROL` (a sampled block reads the pedal), `FAST-SAMPLED` (any other sampled block: fast
/// mode is given no host for one), `FAST-TABLE-ERROR` (a table axis set to
/// Error read outside its data: a full run stops there), `FAST-RUN` (the
/// run stopped). `texts`
/// as `build`'s. The GIL is released.
#[pyfunction]
#[pyo3(signature = (project_json, case_id, cycles_dir=None, step=None, texts=None))]
fn fast(
    py: Python<'_>,
    project_json: &str,
    case_id: &str,
    cycles_dir: Option<PathBuf>,
    step: Option<f64>,
    texts: Option<BTreeMap<String, String>>,
) -> PyResult<Run> {
    let texts = texts_of(texts);
    let (built, out) = py
        .detach(|| core::fast(project_json, case_id, cycles_dir, &texts, step))
        .map_err(|f| to_err(py, f))?;
    Ok(Run::new(Arc::new(built), out))
}

/// Structural and unit checks of a case, without building it: a list of
/// diagnostic dicts (empty when there is nothing to say).
#[pyfunction]
#[pyo3(signature = (project_json, case_id, cycles_dir=None))]
fn diagnose<'py>(
    py: Python<'py>,
    project_json: &str,
    case_id: &str,
    cycles_dir: Option<PathBuf>,
) -> PyResult<Bound<'py, PyList>> {
    let ds = py
        .detach(|| core::diagnose(project_json, case_id, cycles_dir))
        .map_err(|f| to_err(py, f))?;
    diag_list(py, &ds)
}

/// Every table read in the library's blocks, in each configuration that
/// changes which tables they read or where (`lsim_lib::blocks::table_sites`):
/// dicts with `component` (today's component id), `table` and `at`, the
/// abscissa of each axis as the block's equations write it (a list).
#[pyfunction]
fn table_sites(py: Python<'_>) -> PyResult<Bound<'_, PyList>> {
    let out = PyList::empty(py);
    for s in lsim_lib::blocks::table_sites() {
        let d = PyDict::new(py);
        d.set_item("component", s.component)?;
        d.set_item("table", s.table)?;
        d.set_item("at", s.at)?;
        out.append(d)?;
    }
    Ok(out)
}

/// The engine's version.
#[pyfunction]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Builds and runs the Stage 1 spike at `rtol` (the GIL is released
/// while it runs). Returns (solve seconds, worst relative error against
/// the exact answer, event time error in s).
#[pyfunction]
fn spike(py: Python<'_>, rtol: f64) -> PyResult<(f64, f64, f64)> {
    py.detach(|| {
        let p = Params::default();
        let model = Engine::standard()
            .build(&battery_drive(&p), &BuildOptions::default())
            .map_err(|d| PyRuntimeError::new_err(format!("{d:?}")))?;
        let grid = OutputGrid { t0: 0.0, t_end: 4.0, dt: 0.01 };
        let run = model
            .simulate(&SolverOptions { rtol, atol: rtol, ..Default::default() }, grid)
            .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        let exact = Exact::new(&p);
        let mut worst = 0.0f64;
        for (j, name) in CHANNELS.iter().enumerate() {
            let ch = run.channel(name).expect("channel");
            let scale = run.times.iter().map(|t| exact.at(*t)[j].abs()).fold(0.0, f64::max);
            for (k, t) in run.times.iter().enumerate() {
                worst = worst.max((ch[k] - exact.at(*t)[j]).abs() / scale);
            }
        }
        let event = run.events.first().map(|e| (e.t - exact.t_event).abs()).unwrap_or(f64::NAN);
        Ok((run.wall_seconds, worst, event))
    })
}

/// The Python module.
#[pymodule]
fn lightsim_engine(m: &Bound<'_, PyModule>) -> PyResult<()> {
    // the arrays need NumPy: without it a clear ImportError now, not a
    // panic at the first result
    m.py().import("numpy")?;
    m.add_function(wrap_pyfunction!(build, m)?)?;
    m.add_function(wrap_pyfunction!(diagnose, m)?)?;
    m.add_function(wrap_pyfunction!(fast, m)?)?;
    m.add_function(wrap_pyfunction!(lap_model, m)?)?;
    m.add_function(wrap_pyfunction!(part_text, m)?)?;
    m.add_function(wrap_pyfunction!(table_sites, m)?)?;
    m.add_function(wrap_pyfunction!(version, m)?)?;
    m.add_function(wrap_pyfunction!(spike, m)?)?;
    m.add_class::<Model>()?;
    m.add_class::<LapModel>()?;
    m.add_class::<LapDrive>()?;
    m.add_class::<Run>()?;
    m.add_class::<RunControl>()?;
    m.add("ModelError", m.py().get_type::<ModelError>())?;
    Ok(())
}

/// One lap's profile (`lsim_lap::Profile`) as `LapModel.solve` gives it.
fn profile_dict(
    py: Python<'_>,
    prof: lsim_lap::Profile,
    seconds: f64,
) -> PyResult<Bound<'_, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("v", prof.v)?;
    d.set_item("t", prof.t)?;
    d.set_item("code", prof.code.iter().map(|c| *c as u32).collect::<Vec<_>>())?;
    d.set_item("cause", prof.cause.iter().map(|c| *c as u32).collect::<Vec<_>>())?;
    d.set_item("apex", prof.apex)?;
    d.set_item("v_cap", prof.v_cap)?;
    let s = prof.stats;
    d.set_item(
        "stats",
        [
            ("solves", s.solves),
            ("cold", s.cold),
            ("failed", s.failed),
            ("iterations", s.iterations),
            ("residuals", s.residuals),
            ("refreshes", s.refreshes),
        ]
        .into_iter()
        .collect::<BTreeMap<_, _>>(),
    )?;
    d.set_item("seconds", seconds)?;
    Ok(d)
}
