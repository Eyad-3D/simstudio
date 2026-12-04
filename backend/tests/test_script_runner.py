"""Which runs a Script block (docs/SCRIPT-RUNNER-DECISION.md, the owner's
B + D of 3 December 2026): on the app's engine, the engine's own runner of
a subset of Python runs a script inside that subset, and the worker (a
separate Python process) one outside it, at its start or at the call that
leaves it, the run then started again. A result never depends on which
ran, and the result says which did. On Windows the worker of every run, a
person's too, is the AppContainer (no network, none of the person's files),
and a run whose worker cannot be confined so is refused.

Needs the compiled module ``lightsim_engine`` (as test_new_engine_flag.py)."""
from __future__ import annotations

import hashlib
import json
import math
import sys
import threading

import pytest
from helpers import bev_axle, series, sig_port
from test_new_engine_flag import needs_engine

from app import script_trust
from app.schemas import ElementInstance, RunSnapshot, SimCase
from app.solver import new_engine, replay, simulate
from app.solver.sandbox import SANDBOX_UNAVAILABLE, STRICT, ScriptSandbox, ScriptSpec
from app.storage import load_example
from app.version import VERSION

pytestmark = needs_engine

#: a line that takes a script out of the subset and changes nothing it
#: returns: the same script, run by the worker
TO_THE_WORKER = "import math\n_W = math.sin(0.0)\n"


@pytest.fixture(autouse=True)
def _new(monkeypatch):
    monkeypatch.setenv(new_engine.ENV_VAR, "new")


@pytest.fixture
def workers(monkeypatch):
    """``strict`` of each Script worker a run starts, and the scripts' labels."""
    seen: list = []

    class Recorded(ScriptSandbox):
        def __init__(self, specs, *a, **k):
            seen.append((k.get("strict", False), [s.label for s in specs]))
            super().__init__(specs, *a, **k)
    monkeypatch.setattr(new_engine, "ScriptSandbox", Recorded)
    return seen


def _scripted(code: str, *more: tuple[str, str]):
    """The driven axle with a Script 'Probe' (and others: (label, code))."""
    proj = bev_axle()
    for k, (label, text) in enumerate([("Probe", code), *more]):
        proj.systems[0].elements.append(ElementInstance(
            id="scr" if k == 0 else f"scr{k}", componentDefId="signal.script", label=label,
            position={"x": 0, "y": 0}, parameterOverrides={"code": text},
            dynamicPorts=[sig_port("cmd_in", "input"), sig_port("cmd_out", "output")]))
    return proj


def _step(body: str, head: str = "") -> str:
    return f"{head}def step(t, dt, inputs, state, params):\n{body}"


SINE = _step("    return {'cmd_out': math.sin(t)}\n", "import math\n")
PLAIN = _step("    return {'cmd_out': t}\n")


def _same(a, b) -> None:
    """The same results to the bit: every channel and summary figure."""
    assert a.status == b.status
    assert [(c.elementId, c.portId, c.timeSeries, c.min, c.max, c.mean) for c in a.channels] == \
        [(c.elementId, c.portId, c.timeSeries, c.min, c.max, c.mean) for c in b.channels]
    assert [(s.key, s.value) for s in a.summary] == [(s.key, s.value) for s in b.summary]


def _texts(result, level=None) -> list[str]:
    return [m.text for m in result.messages if level is None or m.level == level]


def _sha(result) -> str:
    return hashlib.sha256(json.dumps(result.model_dump(mode="json"), sort_keys=True,
                                     separators=(",", ":")).encode()).hexdigest()


# -- the hybrid ---------------------------------------------------------------


def _hybrid(duration: float, code_head: str = ""):
    hybrid = load_example("hybrid-car")
    for s in hybrid.systems:
        for el in s.elements:
            if el.componentDefId == "signal.script":
                el.parameterOverrides["code"] = code_head + el.parameterOverrides["code"]
    hybrid.cases = [c.model_copy(update={"duration": duration, "realtimeFactor": 0.0})
                    for c in hybrid.cases if c.id == "case-udds"]
    return hybrid


def test_the_hybrid_runs_on_the_engines_runner_and_says_so(workers):
    result = simulate(_hybrid(60.0), "case-udds")
    assert result.status != "failed", _texts(result)
    assert result.scriptRunners == {"el-hcu": "engine"}
    assert workers == [], "no worker started"
    assert not any("ran in Python" in t for t in _texts(result))


def test_the_hybrid_gives_the_same_results_in_the_worker(workers):
    engine = simulate(_hybrid(120.0), "case-udds")
    worker = simulate(_hybrid(120.0, TO_THE_WORKER), "case-udds")
    assert (engine.scriptRunners, worker.scriptRunners) == ({"el-hcu": "engine"}, {"el-hcu": "worker"})
    # (a worker for each of charge balancing's runs, all of the second run's)
    assert workers and all(labels == ["Hybrid Control Unit"] for _, labels in workers)
    _same(engine, worker)


# -- a script outside the subset -------------------------------------------------


def test_a_script_outside_the_subset_runs_in_the_worker_and_gives_its_result(workers):
    code = _step("    return {'cmd_out': math.sin(1.0) + 0.0 * t}\n", "import math\n")
    result = simulate(_scripted(code), "case")
    assert result.status != "failed", _texts(result)
    assert result.scriptRunners == {"scr": "worker"}
    assert [labels for _, labels in workers] == [["Probe"]]
    # the worker's own number: CPython's math.sin, to the bit
    assert {p["value"] for p in series(result, "scr", "cmd_out")} == {math.sin(1.0)}
    note = next(t for t in _texts(result, "info") if "ran in Python" in t)
    assert note.startswith("Script 'Probe' ran in Python, in a separate process") and "'.sin'" in note


def test_only_the_script_outside_the_subset_goes_to_the_worker(workers):
    plain = _step("    return {'cmd_out': t}\n")
    result = simulate(_scripted(plain, ("Sine", _step("    return {'cmd_out': math.sin(t)}\n",
                                                        "import math\n"))), "case")
    assert result.scriptRunners == {"scr": "engine", "scr1": "worker"}
    assert [labels for _, labels in workers] == [["Sine"]]


def test_a_call_that_leaves_the_subset_part_way_gives_the_workers_result(workers):
    # an integer beyond 64 bits from t = 3 s: the engine's runner stops
    # there, and the run is made again with the script in the worker
    body = "    n = 2 ** 70 if t > 3.0 else 1\n    return {'cmd_out': float(n % 7)}\n"
    left = simulate(_scripted(_step(body)), "case")
    worker = simulate(_scripted(_step(body, TO_THE_WORKER)), "case")
    assert left.scriptRunners == worker.scriptRunners == {"scr": "worker"}
    _same(left, worker)
    assert [v["value"] for v in series(left, "scr", "cmd_out")][-1] == float(2 ** 70 % 7)
    note = next(t for t in _texts(left, "info") if "ran in Python" in t)
    assert note.endswith("does not run itself (line 2: an integer beyond 64 bits)."), note


def test_a_live_run_that_leaves_the_subset_shows_each_point_once_and_keeps_its_edits():
    # a live run whose script leaves part-way is made again from its start:
    # the view gets no point twice, a live edit made before the leave is
    # made again where it was taken, and the replay of its snapshot is the
    # same result, bit for bit
    body = "    n = 2 ** 70 if t > 6.0 else 1\n    return {'cmd_out': float(n % 7)}\n"
    project = _scripted(_step(body))
    case = project.cases[0]
    case.realtimeFactor = 20.0
    stream, lock = [], threading.Lock()
    edit = [{"type": "set_param", "elementId": "veh", "key": "cd", "value": 0.4}]

    def emit(msg):
        with lock:
            stream.append(msg)

    def control():
        with lock:
            if edit and any(m["type"] == "step" and m["t"] >= 2.0 for m in stream):
                return [edit.pop()]
        return []

    result = simulate(project, case.id, emit, control)
    assert result.status != "failed", _texts(result)
    assert result.scriptRunners == {"scr": "worker"}
    times = [m["t"] for m in stream if m["type"] == "step"]
    assert times == sorted(set(times)) and times[-1] == pytest.approx(case.duration)
    assert [(e.elementId, e.key, e.value) for e in result.liveEdits] == [("veh", "cd", 0.4)]
    assert 2.0 <= result.liveEdits[0].t < 6.0
    again = replay(RunSnapshot.of(project, case, result, VERSION))
    assert _sha(again) == _sha(result)


def test_a_stop_while_the_run_starts_again_stops_it_where_the_view_was(monkeypatch):
    body = "    n = 2 ** 70 if t > 6.0 else 1\n    return {'cmd_out': float(n % 7)}\n"
    project = _scripted(_step(body))
    project.cases[0].realtimeFactor = 20.0
    real, asked = new_engine._Live.again, []

    def again(self):  # the person presses Stop as the run starts again
        asked.append(self.shown)
        real(self)
        self.stop = True
    monkeypatch.setattr(new_engine._Live, "again", again)
    stream = []
    result = simulate(project, "case", stream.append, lambda: [])
    assert asked and result.status == "cancelled"
    times = [m["t"] for m in stream if m["type"] == "step"]
    assert times == sorted(set(times))
    # it stops once the run is back at the last point the view showed
    assert asked[0] <= series(result, "scr", "cmd_out")[-1]["t"] < asked[0] + 2.0


# -- the same result on both runners ------------------------------------------------


def test_an_output_that_is_not_a_port_is_dropped_and_said_on_both_runners():
    body = "    return {'cmd_out': t, 'extra': 1.0}\n"
    engine = simulate(_scripted(_step(body)), "case")
    worker = simulate(_scripted(_step(body, TO_THE_WORKER)), "case")
    said = "Script 'Probe' returned 'extra' which is not one of its output ports — value dropped."
    assert engine.scriptRunners == {"scr": "engine"} and said in _texts(engine, "warning")
    assert _texts(worker, "warning") == _texts(engine, "warning")
    _same(engine, worker)


def _acceleration(code: str):
    proj = _scripted(code)
    proj.cases = [SimCase(id="acc", name="Acc", kind="acceleration", duration=20, timeStep=0.1,
                          endDistance=75.0)]
    return proj


def test_an_acceleration_test_starts_its_scripts_afresh_on_both_runners():
    # the engine runs an acceleration test again to the moment it crosses
    # the finish; the worker kept the first run's state into the second (its
    # first value was 2001 here, not 1)
    body = "    state['n'] = state.get('n', 0) + 1\n    return {'cmd_out': float(state['n'])}\n"
    engine = simulate(_acceleration(_step(body)), "acc")
    worker = simulate(_acceleration(_step(body, TO_THE_WORKER)), "acc")
    assert (engine.scriptRunners, worker.scriptRunners) == ({"scr": "engine"}, {"scr": "worker"})
    assert series(worker, "scr", "cmd_out")[0]["value"] == 1.0
    _same(engine, worker)


def test_a_script_that_fails_says_the_same_on_both_runners():
    for body in ("    return {'cmd_out': 1 / (t - t)}\n", "    return 5\n",
                 "    return {'cmd_out': 'x'}\n"):
        engine = simulate(_scripted(_step(body)), "case")
        worker = simulate(_scripted(_step(body, TO_THE_WORKER)), "case")
        assert engine.status == worker.status == "failed", body
        assert _texts(engine, "error") == _texts(worker, "error"), body


def test_a_script_the_check_refuses_runs_on_neither_runner(workers):
    # Data Checks' check of the code comes before either runner, as before
    result = simulate(_scripted(_step("    return {'cmd_out': open('x').read()}\n")), "case")
    assert result.status == "failed"
    assert "'open' is not available in scripts" in " ".join(_texts(result))
    assert workers == []


# -- the limits hold on the engine's runner as on the worker ------------------------


@pytest.mark.parametrize("body", [
    "    while True:\n        pass\n",                    # 2 s a call
    "    x = [0] * (10 ** 8)\n    return {'cmd_out': len(x)}\n",  # 512 MB
], ids=["time", "memory"])
def test_the_limits_fail_a_run_on_the_engines_runner_as_on_the_worker(body, workers):
    # past either limit the engine's runner leaves the script to Python, and
    # the worker's own limit fails the run, in its words
    engine = simulate(_scripted(_step(body)), "case")
    worker = simulate(_scripted(_step(body, TO_THE_WORKER)), "case")
    assert engine.status == worker.status == "failed"
    assert _texts(engine, "error") == _texts(worker, "error")
    assert [labels for _, labels in workers] == [["Probe"], ["Probe"]]


# -- trust, today's engine ---------------------------------------------------------------


def test_an_unapproved_script_runs_on_neither_runner(tmp_path, monkeypatch, workers):
    monkeypatch.delenv("LIGHTSIM_SCRIPT_TRUST", raising=False)
    monkeypatch.delenv("LIGHTSIM_POLICY", raising=False)
    monkeypatch.setenv("LIGHTSIM_PROJECTS_DIR", str(tmp_path))
    script_trust._reset_for_tests()
    try:
        # it would fail as it starts on either runner, saying so
        code = _step("    return {'cmd_out': 0.0}\n", "_X = 1 / 0\n")
        result = simulate(_scripted(code), "case")
        assert result.status == "failed"
        text = " ".join(_texts(result))
        assert "not been approved" in text and "division" not in text
        assert workers == []
        script_trust.approve([code])
        assert "division by zero" in " ".join(_texts(simulate(_scripted(code), "case")))
    finally:
        script_trust._reset_for_tests()


def test_todays_engine_keeps_the_worker(monkeypatch):
    from helpers import todays

    from app.solver import domains
    seen = []

    class Recorded(ScriptSandbox):
        def __init__(self, specs, *a, **k):
            seen.append([s.label for s in specs])
            super().__init__(specs, *a, **k)
    monkeypatch.setattr(domains, "ScriptSandbox", Recorded)
    monkeypatch.setenv(new_engine.ENV_VAR, "today")
    result = simulate(todays(_scripted(PLAIN)), "case")
    assert result.status != "failed", _texts(result)
    assert seen == [["Probe"]] and result.scriptRunners is None


# -- the worker's confinement ---------------------------------------------------------


@pytest.fixture
def no_sandbox(monkeypatch):
    monkeypatch.setattr(new_engine, "why_no_strict_sandbox",
                        lambda *a: f"no sandbox here [{SANDBOX_UNAVAILABLE}]")


def test_a_persons_worker_is_confined_where_the_platform_says(monkeypatch, workers):
    for confined in (True, False):
        monkeypatch.setattr(new_engine, "WORKER_CONFINED", confined)
        if confined and new_engine.why_no_strict_sandbox() is not None:
            continue  # (this machine cannot confine it: the test below)
        result = simulate(_scripted(SINE), "case")
        assert result.status != "failed", _texts(result)
        assert workers[-1] == (confined, ["Probe"])


def test_windows_confines_the_worker_of_a_persons_run():
    assert new_engine.WORKER_CONFINED is (sys.platform == "win32")


def test_a_persons_run_whose_worker_cannot_be_confined_is_refused(monkeypatch, no_sandbox, workers):
    # never run in the weaker worker instead: refused with the code and words
    # a person can act on, before any worker starts
    monkeypatch.setattr(new_engine, "WORKER_CONFINED", True)
    result = simulate(_scripted(SINE), "case")
    assert result.status == "failed" and workers == []
    text = " ".join(_texts(result, "error"))
    assert SANDBOX_UNAVAILABLE in text
    assert text.startswith("Script 'Probe' uses Python that LightSim does not run itself "
                           "(line 3: the attribute '.sin'), so it runs in the Windows sandbox")
    # a script in the subset needs no worker: it runs
    plain = simulate(_scripted(PLAIN), "case")
    assert plain.status != "failed" and plain.scriptRunners == {"scr": "engine"}


def test_an_agents_run_needs_the_sandbox_only_for_the_worker(no_sandbox, workers):
    token = STRICT.set(True)
    try:
        plain = simulate(_scripted(PLAIN), "case")
        sine = simulate(_scripted(SINE), "case")
    finally:
        STRICT.reset(token)
    assert plain.status != "failed" and plain.scriptRunners == {"scr": "engine"}
    assert sine.status == "failed" and SANDBOX_UNAVAILABLE in " ".join(_texts(sine))
    assert _texts(sine, "error") == [f"no sandbox here [{SANDBOX_UNAVAILABLE}]"]
    assert workers == []


windows = pytest.mark.skipif(sys.platform != "win32", reason="the AppContainer sandbox is Windows-only")


@windows
def test_a_persons_script_outside_the_subset_runs_in_the_appcontainer(workers):
    from app.solver import win_sandbox
    assert win_sandbox.appcontainer_available()
    result = simulate(_scripted(SINE), "case")
    assert result.status != "failed", _texts(result)
    assert result.scriptRunners == {"scr": "worker"} and workers == [(True, ["Probe"])]
    assert any("inside the Windows sandbox" in t for t in _texts(result, "info"))


@windows
def test_a_persons_run_whose_appcontainer_fails_to_start_is_refused(monkeypatch, workers):
    # the gate said yes, then the AppContainer could not be made: refused,
    # never run in the weaker worker
    from app.solver import win_sandbox

    def fail(*a, **k):
        raise win_sandbox.SandboxSetupError("CreateAppContainerProfile failed (test)")
    monkeypatch.setattr(win_sandbox, "_PROBE_OK", True)
    monkeypatch.setattr(win_sandbox, "launch", fail)
    result = simulate(_scripted(SINE), "case")
    assert result.status == "failed" and SANDBOX_UNAVAILABLE in " ".join(_texts(result))
    assert workers == [(True, ["Probe"])], "only the strict worker was asked for"


@windows
def test_what_a_script_prints_in_the_appcontainer_does_not_reach_the_engine():
    # its stdout is the pipe to the engine: a print used to land in the frames
    code = _step("    print('x' * 10000)\n    return {'cmd_out': t * 2.0}\n")
    sb = ScriptSandbox([ScriptSpec("s", "P", code, [], {})], strict=True)
    try:
        for k in range(20):
            assert sb.run("s", "P", k * 0.01, 0.01, {}, {}) == {"cmd_out": k * 0.01 * 2.0}
    finally:
        sb.close()


@windows
def test_what_is_written_to_the_appcontainer_workers_descriptor_1_does_not_reach_the_engine():
    # past Python's print: bytes written to the process's standard output
    # itself (descriptor 1, as an FMU's native code would) went into the pipe
    # to the engine until the pipe ends moved off 0 and 1. A trusted script
    # (real builtins: the OS layer alone) writes more than a pipe's buffer.
    # The write itself may fail: on GitHub's Windows the null device does not
    # open inside the container, so descriptor 1 is a pipe nobody reads
    # ([Errno 22]); what is held is that every reply still comes back right
    code = _step("    try:\n"
                 "        os.write(1, b'x' * 70000)\n"
                 "    except OSError:\n"
                 "        pass\n"
                 "    return {'cmd_out': t * 2.0}\n", "import os\n")
    sb = ScriptSandbox([ScriptSpec("s", "P", code, [], {})], strict=True, trusted=True)
    try:
        for k in range(20):
            assert sb.run("s", "P", k * 0.01, 0.01, {}, {}) == {"cmd_out": k * 0.01 * 2.0}
    finally:
        sb.close()
