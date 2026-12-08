"""The second Script isolation layer: the subprocess sandbox.

These prove the OS-level guarantees that back up the in-process restriction
(covered in test_script_safety.py). Where a test needs code the in-process AST
filter would reject (opening a file, a socket), it drives the worker directly
with ``trusted=True``, which bypasses that first layer — so what stops the code
here is the worker's own isolation, not the allow-list.
"""
import multiprocessing
import os
import subprocess
import sys
import time
from pathlib import Path

import pytest
from helpers import bev_axle, sig_port

from app.schemas import ElementInstance
from app.solver import ScriptError, simulate
from app.solver.sandbox import ScriptSandbox, ScriptSpec

STEP = "def step(t, dt, inputs, state, params):\n    return {'cmd_out': 0.1}\n"


def _scripted(code: str):
    proj = bev_axle()
    proj.systems[0].elements.append(ElementInstance(
        id="scr", componentDefId="signal.script", label="Probe",
        position={"x": 0, "y": 0}, parameterOverrides={"code": code},
        dynamicPorts=[sig_port("cmd_in", "input"), sig_port("cmd_out", "output")],
    ))
    return proj


def _trusted_run(body: str, time_limit: float = 0.4):
    """Run raw step() code in the worker with the in-process layer bypassed."""
    code = "def step(t, dt, inputs, state, params):\n" + body
    sb = ScriptSandbox([ScriptSpec("s", "Probe", code, [], {})],
                       time_limit=time_limit, trusted=True)
    try:
        return sb.run("s", "Probe", 0.0, 0.01, {}, {})
    finally:
        sb.close()


def _landlock_available() -> bool:
    if not sys.platform.startswith("linux"):
        return False
    try:
        import ctypes
        libc = ctypes.CDLL(None, use_errno=True)
        libc.syscall.restype = ctypes.c_long
        return libc.syscall(444, None, ctypes.c_size_t(0), ctypes.c_uint32(1)) >= 0
    except Exception:  # noqa: BLE001
        return False


landlock = pytest.mark.skipif(
    not _landlock_available(),
    reason="filesystem/network confinement needs Landlock (Linux >= 5.13)")


posix = pytest.mark.skipif(sys.platform == "win32", reason="POSIX resource limits")


# ---- the worker cannot touch the filesystem or network ------------------------

# Linux by its file-size limit, Windows by the low integrity level, macOS by
# its sandbox (PLT-35)
def test_worker_cannot_write_a_file(tmp_path):
    marker = tmp_path / "marker.txt"
    with pytest.raises(ScriptError):
        _trusted_run(f"    open({str(marker)!r}, 'w').write('x')\n    return {{}}\n")
    assert not marker.exists() or marker.stat().st_size == 0


@landlock
def test_worker_cannot_read_a_file():
    with pytest.raises(ScriptError) as exc:
        _trusted_run("    return {'y': float(len(open('/etc/hostname').read()))}\n")
    assert "denied" in str(exc.value).lower() or "permitted" in str(exc.value).lower()


@landlock
def test_worker_cannot_list_a_directory():
    with pytest.raises(ScriptError) as exc:
        _trusted_run("    import os\n    return {'y': float(len(os.listdir('/')))}\n")
    assert "denied" in str(exc.value).lower() or "permitted" in str(exc.value).lower()


@landlock
def test_worker_cannot_open_a_tcp_socket():
    body = ("    import socket\n"
            "    s = socket.socket(); s.settimeout(2)\n"
            "    s.connect(('127.0.0.1', 9))\n"
            "    return {'y': 1.0}\n")
    with pytest.raises(ScriptError) as exc:
        _trusted_run(body)
    assert "denied" in str(exc.value).lower() or "permitted" in str(exc.value).lower()


mac = pytest.mark.skipif(sys.platform != "darwin", reason="macOS sandbox")
can_block_programs = pytest.mark.skipif(
    not (_landlock_available() or sys.platform in ("win32", "darwin")),
    reason="needs Landlock on Linux")


@can_block_programs
def test_worker_cannot_start_a_program():
    # Landlock denies running any file, the Windows job allows one process,
    # the macOS sandbox denies fork and exec (PLT-35).
    try:
        out = _trusted_run("    import os\n    return {'y': float(os.system('echo started'))}\n")
    except ScriptError:
        return
    assert out["y"] != 0.0


@mac
def test_mac_worker_cannot_open_a_tcp_socket():
    body = ("    import socket\n"
            "    s = socket.socket(); s.settimeout(2)\n"
            "    s.connect(('127.0.0.1', 9))\n"
            "    return {'y': 1.0}\n")
    with pytest.raises(ScriptError) as exc:
        _trusted_run(body)
    assert "not permitted" in str(exc.value).lower() or "denied" in str(exc.value).lower()


def test_worker_cannot_read_the_environment(monkeypatch):
    # A secret in the engine's environment is not visible to the worker.
    monkeypatch.setenv("LIGHTSIM_SANDBOX_SECRET", "top-secret")
    out = _trusted_run(
        "    import os\n"
        "    return {'y': 1.0 if os.getenv('LIGHTSIM_SANDBOX_SECRET') else 0.0}\n")
    assert out == {"y": 0.0}


@posix
def test_worker_has_no_cpu_time_cap():
    # The worker busy-waits between steps, so its CPU time tracks the run's
    # length; a CPU cap would end a long run that is fine.
    out = _trusted_run(
        "    import resource\n"
        "    soft, hard = resource.getrlimit(resource.RLIMIT_CPU)\n"
        "    return {'y': 1.0 if soft == resource.RLIM_INFINITY else 0.0}\n")
    assert out == {"y": 1.0}


ONE_CPU_ROUND_TRIPS = """
import os, time
from app.solver.sandbox import ScriptSandbox, ScriptSpec
def main():
    os.sched_setaffinity(0, {min(os.sched_getaffinity(0))})  # the worker inherits it
    code = "def step(t, dt, inputs, state, params):\\n    return {'y': inputs.get('x', 0.0)}\\n"
    sb = ScriptSandbox([ScriptSpec("s", "Probe", code, ["x"], {})])
    try:
        sb.run("s", "Probe", 0.0, 0.01, {"x": 0.0}, {})
        t0 = time.perf_counter()
        for k in range(500):
            sb.run("s", "Probe", k * 0.01, 0.01, {"x": float(k)}, {})
        print(len(os.sched_getaffinity(0)), time.perf_counter() - t0)
    finally:
        sb.close()
if __name__ == "__main__":
    main()
"""


@pytest.mark.skipif(not hasattr(os, "sched_setaffinity"), reason="needs CPU affinity (Linux)")
def test_round_trips_stay_quick_on_one_cpu():
    # A process allowed one CPU (taskset, a small CI runner, a busy laptop's
    # share) must not busy-wait for the worker's reply: the worker cannot
    # answer while the engine holds that CPU, and the worker then spins in
    # turn, so each round trip cost about 2 ms (the hybrid's 120 s run took
    # 50 s instead of 3). Blocking reads take tens of µs a round trip.
    backend = Path(__file__).parent.parent
    out = subprocess.run([sys.executable, "-c", ONE_CPU_ROUND_TRIPS], cwd=backend,
                         env={**os.environ, "PYTHONPATH": str(backend)},
                         capture_output=True, text=True, timeout=120)
    assert out.returncode == 0, out.stderr
    cpus, seconds = out.stdout.split()
    assert cpus == "1"
    assert float(seconds) < 0.3, f"500 round trips on one CPU took {float(seconds):.2f} s"


@pytest.mark.skipif(sys.platform != "win32", reason="Windows job object")
def test_windows_worker_is_in_the_engines_job():
    # The engine holds the job, so the worker is capped and dies with it.
    sb = ScriptSandbox([ScriptSpec("s", "P", STEP, [], {})])
    try:
        assert sb._job is not None
        assert sb.run("s", "P", 0.0, 0.01, {}, {}) == {"cmd_out": 0.1}
    finally:
        sb.close()
    assert sb._job is None


# ---- runaway scripts fail the run within the limit ----------------------------

def test_c_level_endless_loop_fails_within_the_limit():
    # any(iter(int, 1)) loops in C (int() is always 0) without allocating, so
    # only the time limit can end it; the in-process tracer never could, so only
    # the worker being killed can. It passes the AST filter, so this runs as an
    # ordinary (checked) script through simulate(). (A growing loop such as
    # list(iter(int, 1)) may hit the memory cap first, which fails the run too.)
    import app.solver.scripting as scripting
    from app.solver import new_engine
    code = ("def step(t, dt, inputs, state, params):\n"
            "    return {'cmd_out': float(any(iter(int, 1)))}\n")
    orig = scripting.TIME_LIMIT_S
    scripting.TIME_LIMIT_S = 0.3
    try:
        result = simulate(_scripted(code), "case")
    finally:
        scripting.TIME_LIMIT_S = orig
    assert result.status == "failed"
    assert any("did not return within 0.3 s" in m.text for m in result.messages)
    # The kill itself is timed on a worker that has started, as a run starts
    # it (on Windows inside the AppContainer): 0.3 s and the 0.5 s margin,
    # then the worker's end. The whole run above is not timed: a container's
    # Python takes seconds to start on a busy machine (the sandbox allows it
    # 30 s), and twice in CI that took the run past the 10 s this test once
    # gave it (10.96 s and 10.92 s).
    sb = ScriptSandbox([ScriptSpec("s", "Probe", code, [], {})], time_limit=0.3,
                       strict=new_engine.WORKER_CONFINED)
    try:
        t0 = time.perf_counter()
        with pytest.raises(ScriptError, match="did not return within 0.3 s"):
            sb.run("s", "Probe", 0.0, 0.01, {}, {})
        assert time.perf_counter() - t0 < 5
    finally:
        sb.close()


def test_memory_bomb_fails_the_run():
    # A huge allocation hits the worker's address-space cap (a MemoryError, or
    # the worker stopping) instead of taking the machine down.
    result = simulate(_scripted(
        "def step(t, dt, inputs, state, params):\n"
        "    x = [0] * (10 ** 9)\n"
        "    return {'cmd_out': float(len(x))}\n"), "case")
    assert result.status == "failed"
    assert any("Probe" in m.text for m in result.messages if m.level == "error")


def test_an_output_too_large_for_a_number_fails_the_run_plainly():
    # 10 ** 400 is past the largest float: the run fails saying so, in the
    # worker and in-process alike (the worker used to stop, and the run said
    # it may have run out of memory). Found by the differential fuzzing of
    # the engine's own Script runner (lsim-script/tests/fuzz.rs).
    from app.solver import scripting  # noqa: PLC0415
    code = "def step(t, dt, inputs, state, params):\n    return {'cmd_out': 10 ** 400}\n"
    result = simulate(_scripted(code), "case")
    assert result.status == "failed"
    errors = [m.text for m in result.messages if m.level == "error"]
    assert any("Script 'Probe' output 'cmd_out' is too large to be a number" in t for t in errors), errors
    with pytest.raises(ScriptError, match="output 'cmd_out' is too large to be a number"):
        scripting.run_script(scripting.compile_script(code, "Probe"), "Probe", 0.0, 0.01, {}, {}, {})


# ---- lifecycle: no orphan workers ---------------------------------------------

def test_no_worker_for_a_model_without_scripts():
    from app.solver.core import RunContext  # noqa: PLC0415
    from app.solver.network import build_model  # noqa: PLC0415
    proj = bev_axle()
    gear_of: dict = {}
    model = build_model(proj, gear_of, {})
    from app.solver.runtime import Runtime  # noqa: PLC0415
    ctx = RunContext(proj, model, Runtime(model, None), gear_of, {})
    assert ctx.sandbox is None


def test_worker_is_gone_after_a_normal_run():
    before = set(multiprocessing.active_children())
    result = simulate(_scripted(STEP), "case")
    assert result.status in ("success", "warning")
    after = set(multiprocessing.active_children())
    assert not (after - before), "a sandbox worker was left running after the run"


def test_no_orphan_when_a_script_fails_to_compile():
    # RunContext aborts before it can hold the sandbox, so the worker must be
    # stopped from inside its start-up, not left for a later close().
    before = set(multiprocessing.active_children())
    result = simulate(_scripted("import os\n" + STEP), "case")
    assert result.status == "failed"
    time.sleep(0.2)
    after = set(multiprocessing.active_children())
    assert not (after - before), "a sandbox worker survived a failed compile"


def test_worker_is_gone_after_a_cancelled_run():
    before = set(multiprocessing.active_children())
    calls = {"n": 0}

    def control():
        calls["n"] += 1
        return [{"type": "cancel"}] if calls["n"] >= 2 else []

    result = simulate(_scripted(STEP), "case", control=control)
    assert any("cancelled" in m.text.lower() for m in result.messages)
    time.sleep(0.2)
    after = set(multiprocessing.active_children())
    assert not (after - before), "a sandbox worker survived a cancelled run"


def test_sandbox_result_matches_the_in_process_value():
    # The worker runs the very same compiled step(), so outputs are identical.
    sb = ScriptSandbox([ScriptSpec(
        "s", "P",
        "def step(t, dt, inputs, state, params):\n"
        "    state['n'] = state.get('n', 0) + 1\n"
        "    return {'y': inputs['x'] * 2.0 + state['n']}\n",
        ["x"], {})])
    try:
        assert sb.run("s", "P", 0.0, 0.01, {"x": 3.0}, {}) == {"y": 7.0}
        assert sb.run("s", "P", 0.01, 0.01, {"x": 3.0}, {}) == {"y": 8.0}
    finally:
        sb.close()


def test_live_param_edit_reaches_the_worker():
    sb = ScriptSandbox([ScriptSpec(
        "s", "P",
        "def step(t, dt, inputs, state, params):\n"
        "    return {'y': float(params.get('gain', 1.0))}\n",
        [], {"gain": 1.0})])
    try:
        assert sb.run("s", "P", 0.0, 0.01, {}, {"gain": 1.0}) == {"y": 1.0}
        assert sb.run("s", "P", 0.01, 0.01, {}, {"gain": 5.0}) == {"y": 5.0}
    finally:
        sb.close()


def test_tcp_socketpair_ignores_a_program_that_connects_first():
    """Python 3.11.9 (the Windows build) pairs the first connection it sees;
    ours must pair only the socket it made itself (CVE-2024-3219)."""
    import socket

    from app.solver.sandbox_worker import checked_socketpair
    intruders = []

    def race(addr):
        intruders.append(socket.create_connection(addr))

    a, b = checked_socketpair(tcp=True, _after_listen=race)
    try:
        a.sendall(b"hi")
        assert b.recv(2) == b"hi"
        intruders[0].settimeout(2)  # the intruder was dropped, not paired
        assert intruders[0].recv(1) == b""
    finally:
        for s in (a, b, *intruders):
            s.close()


def test_both_workers_pair_their_sockets_through_the_checked_helper(monkeypatch):
    """Putting socket.socketpair() back in either worker would reopen the
    Windows spoofing gap; the helper must be the call both make."""
    from types import SimpleNamespace

    from app.fmu.sandbox import FmuSandbox
    from app.solver import sandbox_worker

    class Used(Exception):
        pass

    calls = []

    def spy(*a, **k):
        calls.append(1)
        raise Used

    monkeypatch.setattr(sandbox_worker, "checked_socketpair", spy)
    with pytest.raises(Used):
        ScriptSandbox([ScriptSpec("s", "Probe", STEP, [], {})])
    with pytest.raises(Used):
        FmuSandbox(SimpleNamespace(unzip_dir="."))
    assert len(calls) == 2
