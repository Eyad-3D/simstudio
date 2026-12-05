"""FastAPI's OpenTelemetry support is off in the engine (app/main.py), all of
it: nothing goes to any provider, and no exporter is set up from the
environment (FASTAPI_OTEL_AUTO_CONFIGURE, OTEL_EXPORTER_OTLP_ENDPOINT). The
frozen engine also holds no OpenTelemetry SDK or exporter, and sends nothing
when started with that environment."""
import importlib.util
import json
import os
import re
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

import pytest

BACKEND = Path(__file__).resolve().parents[1]
#: a frozen engine to check (the "Backend on Windows" CI job freezes one)
FROZEN = os.environ.get("LIGHTSIM_FROZEN_ENGINE")


def _sink() -> socket.socket:
    """A listening socket an exporter would connect to; nothing else does."""
    return socket.create_server(("127.0.0.1", 0))


def _exporting_env(sink: socket.socket) -> dict[str, str]:
    url = f"http://127.0.0.1:{sink.getsockname()[1]}"
    return {**os.environ, "FASTAPI_OTEL_AUTO_CONFIGURE": "true", "OTEL_EXPORTER_OTLP_ENDPOINT": url,
            "OTEL_SERVICE_NAME": "lightsim", "OTEL_METRIC_EXPORT_INTERVAL": "200",
            "OTEL_BSP_SCHEDULE_DELAY": "100", "OTEL_BLRP_SCHEDULE_DELAY": "100"}


def _connected(sink: socket.socket) -> bool:
    sink.settimeout(0.5)
    try:
        sink.accept()[0].close()
        return True
    except TimeoutError:
        return False


# Run in a child Python: it sets OpenTelemetry's global providers, which a
# process can set only once. They count what FastAPI asks them for, and FastAPI
# logs a warning when it tries to set up exporters from the environment (no SDK
# is installed). A plain FastAPI() is the control: it does both.
PROBE = """
import json, logging
from opentelemetry import logs, metrics, trace

asked = set()
class Tracers(trace.TracerProvider):
    def get_tracer(self, *a, **k):
        asked.add("traces"); return trace.NoOpTracer()
class Meters(metrics.MeterProvider):
    def get_meter(self, name, *a, **k):
        asked.add("metrics"); return metrics.NoOpMeter(name)
class Loggers(logs.LoggerProvider):
    def get_logger(self, name, *a, **k):
        asked.add("logs"); return logs.NoOpLogger(name)
trace.set_tracer_provider(Tracers()); metrics.set_meter_provider(Meters())
logs.set_logger_provider(Loggers())
warned = []
class Warned(logging.Handler):
    def emit(self, record):
        warned.append(record.getMessage())
logging.getLogger("fastapi").addHandler(Warned())

from fastapi import FastAPI
from fastapi.testclient import TestClient
from app.main import app

def probe(application):
    asked.clear(); warned.clear()
    with TestClient(application) as client:  # its start-up is where FastAPI sets up exporters
        client.get("/api/health"); client.get("/no-such-page"); client.get("/api/projects/%00")
    return {"asked": sorted(asked), "warned": [w for w in warned if "telemetry" in w]}

control = FastAPI()
control.get("/api/health")(lambda: {})
print(json.dumps({"ours": probe(app), "control": probe(control)}))
"""


def test_the_engine_gives_fastapi_telemetry_nothing_and_sets_up_no_exporter():
    with _sink() as sink:
        done = subprocess.run([sys.executable, "-c", PROBE], cwd=BACKEND, env=_exporting_env(sink),
                              capture_output=True, text=True, encoding="utf-8", timeout=120)
        assert done.returncode == 0, done.stderr
        seen = json.loads(done.stdout.strip().splitlines()[-1])
        assert not _connected(sink)
    # the probe sees FastAPI's telemetry where it is on...
    assert seen["control"]["asked"] == ["logs", "metrics", "traces"] and seen["control"]["warned"], seen
    # ...and the engine's is off
    assert seen["ours"] == {"asked": [], "warned": []}, seen


def _frozen_files():
    spec = importlib.util.spec_from_file_location(
        "third_party_notices", BACKEND.parent / "scripts" / "third-party-notices.py")
    notices = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = notices  # dataclasses look their module up there
    try:
        spec.loader.exec_module(notices)
        return notices.frozen_files(BACKEND / "build" / "lightsim-backend")
    finally:
        del sys.modules[spec.name]


def _free_port() -> int:
    with socket.create_server(("127.0.0.1", 0)) as s:
        return s.getsockname()[1]


@pytest.mark.skipif(not FROZEN, reason="set LIGHTSIM_FROZEN_ENGINE to a frozen engine to check")
def test_the_frozen_engine_holds_no_telemetry_exporter_and_sends_nothing(tmp_path):
    # what PyInstaller put in (its build's tables of contents, as the notices read them):
    # OpenTelemetry's API, which FastAPI imports, and nothing that could export
    names = [name for name, _, _ in _frozen_files()]
    assert any(re.match(r"opentelemetry[./\\]", n) for n in names)
    assert not [n for n in names if re.match(r"opentelemetry[./\\](sdk|exporter|proto)", n)]

    port = _free_port()
    with _sink() as sink:
        env = {**_exporting_env(sink), "LIGHTSIM_DATA_DIR": str(tmp_path / "d"),
               "LIGHTSIM_PROJECTS_DIR": str(tmp_path / "p")}
        engine = subprocess.Popen([str(Path(FROZEN).resolve()), "--port", str(port), "--host", "127.0.0.1"],
                                  env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            base, deadline = f"http://127.0.0.1:{port}", time.monotonic() + 90
            while True:
                assert engine.poll() is None, f"the frozen engine stopped ({engine.returncode})"
                try:
                    with urllib.request.urlopen(f"{base}/api/health", timeout=5):
                        break
                except OSError:
                    assert time.monotonic() < deadline, "the frozen engine did not start"
                    time.sleep(0.5)
            for path in ("/api/health", "/no-such-page"):
                try:
                    urllib.request.urlopen(base + path, timeout=5).close()
                except urllib.error.HTTPError:
                    pass
            time.sleep(2)  # longer than the export intervals set above
        finally:
            engine.terminate()
            engine.wait(timeout=30)
        assert not _connected(sink)
