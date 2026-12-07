"""Run verdict: did the vehicle actually drive the cycle?

A run used to be a "success" whenever no warning text was printed, so a
car with its motor deleted reported success after driving 0 km. The
verdict is computed from the recorded data at the end of every run (and a
light version of it while the run goes, so a live run warns early):

- speed trace against the Driver's target: largest and RMS error, and the
  time outside the WLTP tolerance band (±2 km/h, ±1 s) and the EPA band
  (±2 mph, ±1 s). At each instant the band spans the target's lowest and
  highest value within ±1 s of it, widened by the speed tolerance (40 CFR
  1066.425(b)(1)-(2); Regulation (EU) 2017/1151 Annex XXI Sub-Annex 6
  2.6.8.3.1), and the time outside is that of the lines through the
  trace's samples, exactly (trace_metrics). The trace is sampled every
  TRACE_STEP_S of solver time, not at the case step, so the verdict does
  not depend on how often results are stored;
- distance driven against the distance the target asks for;
- non-finite (NaN / inf) values in any channel.

A Driving Task whose Profile Axis is Distance sets a speed against the
distance driven: its trace is judged against distance (distance_trace_metrics),
each point's band spanning the target's lowest and highest value within the
distance the car covers in ±1 s at the target speed (at least ±BAND_MIN_M).

A run whose trace leaves the WLTP band for more than 1 % of its duration
(at least 2 s) did not follow the cycle: its status is at best "warning"
and the figures per distance are flagged not valid. That allowance is
LightSim's own rule, and its message says so: the EPA accepts speeds
beyond the limits for up to 2.0 s on any one occasion (40 CFR
1066.425(b)(4)(i)), the WLTP for up to 1 s on any one occasion and ten
such a cycle (2.6.8.3.1). A run that covers less
than 5 % of the cycle's distance, or produces non-finite values, "failed".

A performance-test case (SimCase.kind "performance": a step in the target
speed, driven at full throttle until the car gets there) is not judged on
the band: it reports its maximum speed and the time from t = 0 to the
target's highest value, or says that it never got there. Its trace has a
point every 0.01 s (on the older engine, every solver step), so that time is
read where the speed crosses the target, not on a line to a 0.1 s sample
taken after the Driver lifted off.

The verdict reads the run only through an engine-neutral evidence object
(evidence.Evidence, the trace's ``ctx``), which today's engine fills from
its RunContext and the new engine from its run (new_engine.py).

The physics stayed in range: a motor, engine, battery or fuel cell that ran
past the data of one of its tables, or above its maximum speed (the
counters in the evidence's map_use), for longer than the trace's allowance
(1 % of the run, at least 2 s) makes the run at best "warning", and the
figures per distance and a performance test's rows are flagged not valid,
naming the element, how far past and for how long.

A battery with an Output Power Limit or a Voltage Class gets its checks as
summary rows with the limit and pass/fail (terminal_checks): its terminal
power (V·I), averaged over the check window, against the limit; its highest
voltage (open-circuit at 100 % SOC, or at its terminals while recuperating)
against the class; and whether it kept energy above its minimum SOC. A
failed power or voltage check makes the run at best "warning".
"""
from __future__ import annotations

import math
from bisect import bisect_left, bisect_right
from dataclasses import dataclass, field
from typing import Callable, Iterable

from .maps import MapUse, past_value
from .profiles import distance_axis
from .runtime import TerminalCheck

WLTP_TOL_KMH = 2.0
EPA_TOL_KMH = 2.0 * 1.609344  # ±2 mph
BAND_S = 1.0  # ± time tolerance of both bands
BAND_MIN_M = 2.0  # ± distance tolerance at least, for a trace against distance
OUTSIDE_SHARE = 0.01  # share of the duration the trace may spend outside the band
OUTSIDE_MIN_S = 2.0
NOT_DRIVEN_SHARE = 0.05  # below this share of the cycle distance the car did not drive
LIVE_AFTER_S = 60.0  # the live check waits this long before it judges
TRACE_STEP_S = 0.1  # the trace's sampling cadence, independent of the case step


@dataclass
class TraceMetrics:
    duration_s: float
    cycle_km: float
    max_err_kmh: float
    t_max_err: float
    rms_kmh: float
    outside_wltp_s: float
    outside_epa_s: float


@dataclass
class Trace:
    """The Driver's target and the vehicle's speed (km/h) and distance (m)
    at the times a run was sampled: what the verdict judges, from either
    engine. ``ctx`` is the run's evidence (evidence.Evidence)."""

    ctx: object
    by_distance: bool = False
    times: list[float] = field(default_factory=list)
    target: list[float] = field(default_factory=list)
    speed: list[float] = field(default_factory=list)
    dist: list[float] = field(default_factory=list)

    def metrics(self) -> TraceMetrics | None:
        if self.by_distance:
            return distance_trace_metrics(self.times, self.dist, self.target, self.speed)
        return trace_metrics(self.times, self.target, self.speed)


class CycleTrace:
    """Samples the Driver's target and the vehicle speed of a run on
    today's engine that has both, every TRACE_STEP_S of solver time (at the
    first solver step on or after each multiple of it; at every solver step
    in a performance test) and at the run's first and last instant."""

    def __init__(self, ctx):
        model = ctx.model
        self.ctx = ctx
        self.src = (model.signal_route.get((model.driver, "sig_target_in"))
                    if model.driver and ctx.veh_id else None)
        # a Constant or Driving Task target is evaluated at the sample's own
        # time; any other source is read as last published (≤ 1 solver step old)
        self.src_kind = dict(ctx.sources).get(self.src[0]) if self.src else None
        # a Driving Task's speed against distance is judged against distance
        self.by_distance = (self.src_kind == "signal.driving_task"
                            and distance_axis(ctx.params(self.src[0])))
        self.times: list[float] = []
        self.target: list[float] = []
        self.speed: list[float] = []
        self.dist: list[float] = []  # distance driven, m
        self.next_t = 0.0
        self.cycle_m = 0.0  # distance the target asks for so far
        self.live_warned = False

    def sample(self, t: float, last: bool = False) -> None:
        """Called after every solver step with its end time ``t``; records a
        sample when ``t`` reaches the next multiple of TRACE_STEP_S, or when
        ``last`` (the run's final instant)."""
        full = self.ctx.full_throttle  # an acceleration test needs no target
        if self.src is None and not full:
            return
        if (t < self.next_t - 1e-9 and not self.ctx.performance
                and not (last and self.times and t > self.times[-1] + 1e-9)):
            return
        self.next_t = (math.floor(t / TRACE_STEP_S + 1e-6) + 1) * TRACE_STEP_S
        if full:
            target = 0.0  # not driven to: no cycle distance to judge
        elif self.src_kind is not None:
            target = self.ctx.source_value(self.src[0], self.src_kind, t)
        else:
            target = self.ctx.rt.signal_values.get(self.src)
        if target is None:
            return
        if self.times:
            self.cycle_m += 0.5 * (target + self.target[-1]) / 3.6 * (t - self.times[-1])
        self.times.append(t)
        self.target.append(target)
        self.speed.append(self.ctx.v * 3.6)
        self.dist.append(self.ctx.distance)

    def live_problem(self) -> str | None:
        """A problem worth telling the user while a run goes (once; asked
        at the end of every output step of every run, live or not)."""
        if self.live_warned or not self.times:
            return None
        problem = not_driven(self.times[-1], self.cycle_m, self.ctx.distance)
        self.live_warned = problem is not None
        return problem

    def metrics(self) -> TraceMetrics | None:
        if self.by_distance:
            return distance_trace_metrics(self.times, self.dist, self.target, self.speed)
        return trace_metrics(self.times, self.target, self.speed)

    def judged(self, ev) -> Trace:
        """The samples, with the run's evidence ``ev``, for the verdict."""
        return Trace(ctx=ev, by_distance=bool(self.by_distance), times=self.times,
                     target=self.target, speed=self.speed, dist=self.dist)


def not_driven(t: float, cycle_m: float, distance: float) -> str | None:
    """The run's check while it goes, at ``t`` (from LIVE_AFTER_S on): the
    drive cycle has asked for more than 100 m so far (``cycle_m``) and the
    vehicle has driven less than NOT_DRIVEN_SHARE of it."""
    if t < LIVE_AFTER_S or not (cycle_m > 100.0 and distance < NOT_DRIVEN_SHARE * cycle_m):
        return None
    return (f"No distance covered after {t:.0f} s although the drive cycle asks for "
            f"{cycle_m / 1000.0:.2f} km so far — check that a motor or engine drives the "
            f"wheels and gets a command.")


def first_not_driven(trace: Trace) -> str | None:
    """not_driven at each of a finished run's traced points, the target's
    distance by the trapezoid rule over them as CycleTrace.sample adds it
    up: the first problem (the new engine's path, whose run is over before
    it is judged; today's engine asks at the end of each output step)."""
    cycle_m = 0.0
    for k, t in enumerate(trace.times):
        if k:
            cycle_m += 0.5 * (trace.target[k] + trace.target[k - 1]) / 3.6 * (t - trace.times[k - 1])
        problem = not_driven(t, cycle_m, trace.dist[k])
        if problem:
            return problem
    return None


def _line(ts: list[float], vs: list[float], t: float, shift: float = 0.0) -> tuple[float, float]:
    """The line through the samples' piece that holds ``t + shift``, as a
    function of t: (slope, value at t = 0)."""
    k = min(max(bisect_right(ts, t + shift) - 1, 0), len(ts) - 2)
    dt = ts[k + 1] - ts[k]
    m = (vs[k + 1] - vs[k]) / dt if dt > 0 else 0.0
    return m, vs[k] - m * (ts[k] - shift)


def _where(conds: list[tuple[float, float]], u0: float, u1: float) -> float:
    """How long, in [u0, u1], every line m·t + c of ``conds`` is above 0."""
    lo, hi = u0, u1
    for m, c in conds:
        if m == 0.0:
            if c <= 0.0:
                return 0.0
        elif m > 0.0:
            lo = max(lo, -c / m)
        else:
            hi = min(hi, -c / m)
    return max(0.0, hi - lo)


def band_outside(ts: list[float], tgt: list[float], spd: list[float],
                 tols: tuple[float, ...]) -> list[float]:
    """For each speed tolerance of ``tols`` (km/h), the time the speed
    ``spd`` spends beyond the band around the target ``tgt`` (both km/h,
    sampled at ``ts``), exactly, for the lines through the samples: at every
    instant t the band spans the target's lowest and highest value within
    ±BAND_S of t (cut to the trace's span), widened by the tolerance (40 CFR
    1066.425(b)(1)-(2); WLTP 2.6.8.3.1). Over each piece between the
    samples, the samples shifted by ±BAND_S and the trace's ends, the
    band's edges are the extremes of a constant (the samples inside the
    window) and the target's two lines at the window's ends, so where the
    speed's line lies beyond them all is an interval."""
    n = len(ts)
    out = [0.0] * len(tols)
    if n < 2:
        return out
    t0, t1 = ts[0], ts[-1]
    try:
        import numpy as np
    except ImportError:
        np = None
    rng = _RangeMinMax(tgt)
    cuts = sorted({c for t in ts for c in (t - BAND_S, t, t + BAND_S) if t0 <= c <= t1})
    zero = _zero_pieces(ts, tgt, spd, tols, cuts, rng)
    # (the pieces that add 0.0 for every tolerance are skipped: the same bits)
    pieces = range(len(cuts) - 1) if zero is None else np.flatnonzero(~zero.all(axis=1)).tolist()
    for p in pieces:
        u0, u1 = cuts[p], cuts[p + 1]
        if u1 <= u0:
            continue
        mid = 0.5 * (u0 + u1)
        a, b = mid - BAND_S, mid + BAND_S
        i, j = bisect_right(ts, a), bisect_left(ts, b)  # the samples inside (a, b)
        lines = [(0.0, v) for v in (rng(i, j) if j > i else ())]
        # the window's ends: the target there (a line), or its end value
        # where the window is cut at the trace's span
        lines.append((0.0, tgt[0]) if a <= t0 else _line(ts, tgt, mid, -BAND_S))
        lines.append((0.0, tgt[-1]) if b >= t1 else _line(ts, tgt, mid, BAND_S))
        sm, sc = _line(ts, spd, mid)
        for k, tol in enumerate(tols):
            if zero is not None and zero[p][k]:
                continue  # (it would add 0.0 to out[k]: the same bits)
            # below every candidate less tol, or above every one plus tol
            below = [(m - sm, c - tol - sc) for m, c in lines]
            above = [(sm - m, sc - c - tol) for m, c in lines]
            out[k] += _where(below, u0, u1) + _where(above, u0, u1)
    return out


def _zero_pieces(ts: list[float], tgt: list[float], spd: list[float], tols: tuple[float, ...],
                 cuts: list[float], rng: _RangeMinMax):
    """For each piece of band_outside (between ``cuts``) and each tolerance,
    whether band_outside's own arithmetic adds exactly 0.0 for it: its
    _where is 0.0 for the speed below every candidate less the tolerance
    and for it above every one plus it, where already the lowest and the
    highest target sample inside the window, each a candidate, gives that
    (the same expressions, so the same bits; most pieces of a run that
    follows its cycle). Worked out for all pieces at once with NumPy, which
    the new engine's module brings (an array of bools, piece by tolerance);
    None without it (each piece then computed in full: the same result,
    slower)."""
    try:
        import numpy as np
    except ImportError:
        return None
    t, g, s = (np.asarray(x, dtype=float) for x in (ts, tgt, spd))
    u = np.asarray(cuts, dtype=float)
    if len(u) < 2:
        return None
    u0, u1 = u[:-1], u[1:]
    mid = 0.5 * (u0 + u1)
    i, j = np.searchsorted(t, mid - BAND_S, "right"), np.searchsorted(t, mid + BAND_S, "left")
    have = j > i  # (no sample inside: no such candidate)
    # the lowest and highest sample inside, from the same sparse tables
    lo, hi = np.full(len(mid), np.nan), np.full(len(mid), np.nan)
    width = np.where(have, j - i, 1)
    level = np.frexp(width.astype(float))[1] - 1  # floor(log2(width))
    for lv in np.unique(level[have]):
        at = have & (level == lv)
        a, b = i[at], j[at] - (1 << int(lv))
        lows, highs = np.asarray(rng.lo[lv]), np.asarray(rng.hi[lv])
        lo[at] = np.where(lows[b] < lows[a], lows[b], lows[a])  # (as rng's min and max)
        hi[at] = np.where(highs[b] > highs[a], highs[b], highs[a])
    # the speed's line over the piece (_line at mid)
    n = len(t)
    k = np.clip(np.searchsorted(t, mid, "right") - 1, 0, n - 2)
    dt = t[k + 1] - t[k]
    with np.errstate(divide="ignore", invalid="ignore"):
        sm = np.where(dt > 0, (s[k + 1] - s[k]) / np.where(dt > 0, dt, 1.0), 0.0)
        sc = s[k] - sm * (t[k] - 0.0)

        def nothing(m, c):
            """_where of one candidate (m·t + c above 0) being 0.0 on [u0, u1]."""
            bound = -c / np.where(m == 0.0, 1.0, m)
            return np.where(m == 0.0, c <= 0.0, np.where(m > 0.0, bound >= u1, bound <= u0))

        out = np.empty((len(mid), len(tols)), dtype=bool)
        for q, tol in enumerate(tols):
            below = nothing(0.0 - sm, lo - tol - sc)
            above = nothing(sm - 0.0, sc - hi - tol)
            out[:, q] = have & below & above
    return out


def trace_metrics(ts: list[float], tgt: list[float], spd: list[float]) -> TraceMetrics | None:
    """Trace error of vehicle speeds ``spd`` against targets ``tgt`` (km/h)
    sampled at times ``ts``; point 0 is the initial state and not judged.
    The time outside each band is band_outside's, exact for the lines
    through the samples (until 28 October 2026 each sample outside counted
    its whole step, up to TRACE_STEP_S off at each crossing)."""
    n = len(ts)
    if n < 2:
        return None
    out_wltp, out_epa = band_outside(ts, tgt, spd, (WLTP_TOL_KMH, EPA_TOL_KMH))
    sq = 0.0
    worst, t_worst = 0.0, ts[0]
    for i in range(1, n):
        dt = ts[i] - ts[i - 1]
        err = spd[i] - tgt[i]
        sq += err * err * dt
        if abs(err) > abs(worst):
            worst, t_worst = err, ts[i]
    duration = ts[-1] - ts[0]
    cycle_m = sum(0.5 * (tgt[k] + tgt[k - 1]) / 3.6 * (ts[k] - ts[k - 1]) for k in range(1, n))
    return TraceMetrics(
        duration_s=duration,
        cycle_km=cycle_m / 1000.0,
        max_err_kmh=worst,
        t_max_err=t_worst,
        rms_kmh=math.sqrt(sq / duration) if duration > 0 else 0.0,
        outside_wltp_s=out_wltp,
        outside_epa_s=out_epa,
    )


class _RangeMinMax:
    """Lowest and highest of a list over any index range, in O(1) per query
    (sparse tables)."""

    def __init__(self, values: list[float]):
        self.lo, self.hi = [values], [values]  # (with NumPy, each level after the first an array)
        self.listed: dict[int, tuple[list[float], list[float]]] = {}
        try:
            import numpy as np
        except ImportError:
            np = None
        k = 1
        while 2 * k <= len(values):
            lo, hi = self.lo[-1], self.hi[-1]
            if np is not None:  # (min and max as Python's: the first unless the second is beyond)
                a, b = np.asarray(lo, dtype=float), np.asarray(hi, dtype=float)
                self.lo.append(np.where(a[k:] < a[:-k], a[k:], a[:-k]))
                self.hi.append(np.where(b[k:] > b[:-k], b[k:], b[:-k]))
            else:
                self.lo.append([min(lo[i], lo[i + k]) for i in range(len(lo) - k)])
                self.hi.append([max(hi[i], hi[i + k]) for i in range(len(hi) - k)])
            k *= 2

    def __call__(self, a: int, b: int) -> tuple[float, float]:
        """(min, max) of values[a:b], b > a."""
        j = (b - a).bit_length() - 1
        if j not in self.listed:  # (a list's item is read quicker than an array's)
            self.listed[j] = tuple(x if isinstance(x, list) else x.tolist()
                                   for x in (self.lo[j], self.hi[j]))
        lo, hi = self.listed[j]
        return min(lo[a], lo[b - (1 << j)]), max(hi[a], hi[b - (1 << j)])


def distance_trace_metrics(ts: list[float], xs: list[float], tgt: list[float],
                           spd: list[float]) -> TraceMetrics | None:
    """Trace error of a run whose target is a speed against distance: as
    trace_metrics, but each point's band spans the target's lowest and
    highest value over the samples within the distance driven in ±BAND_S at
    the point's target speed (at least ±BAND_MIN_M) of its distance ``xs``
    (m, never falling). The time outside the band still counts in s."""
    n = len(ts)
    if n < 2:
        return None
    rng = _RangeMinMax(tgt)
    out_wltp = out_epa = sq = 0.0
    worst, t_worst = 0.0, ts[0]
    for i in range(1, n):
        w = max(BAND_MIN_M, tgt[i] / 3.6 * BAND_S)
        a, b = bisect_left(xs, xs[i] - w - 1e-9), bisect_right(xs, xs[i] + w + 1e-9)
        t_lo, t_hi = rng(a, b)
        dt = ts[i] - ts[i - 1]
        if spd[i] < t_lo - WLTP_TOL_KMH or spd[i] > t_hi + WLTP_TOL_KMH:
            out_wltp += dt
        if spd[i] < t_lo - EPA_TOL_KMH or spd[i] > t_hi + EPA_TOL_KMH:
            out_epa += dt
        err = spd[i] - tgt[i]
        sq += err * err * dt
        if abs(err) > abs(worst):
            worst, t_worst = err, ts[i]
    duration = ts[-1] - ts[0]
    cycle_m = sum(0.5 * (tgt[k] + tgt[k - 1]) / 3.6 * (ts[k] - ts[k - 1]) for k in range(1, n))
    return TraceMetrics(
        duration_s=duration,
        cycle_km=cycle_m / 1000.0,
        max_err_kmh=worst,
        t_max_err=t_worst,
        rms_kmh=math.sqrt(sq / duration) if duration > 0 else 0.0,
        outside_wltp_s=out_wltp,
        outside_epa_s=out_epa,
    )


# label, value, unit, limit, passed, and the row's stable key (SummaryValue.key)
CheckRow = tuple[str, float, str, float | None, bool | None, str]


@dataclass
class Verdict:
    # (level, text): an "error" fails the run, a "warning" keeps it from success
    messages: tuple[tuple[str, str], ...] = ()
    cycle_not_followed: bool = False
    broke_down: bool = False  # non-finite values: no number of the run is valid
    # summary rows of a performance or acceleration test: (label, value,
    # unit, limit, passed, key)
    rows: tuple[CheckRow, ...] = ()
    beyond_reason: str = ""  # why data-dependent figures are not valid, or ""


def _num(x: float) -> str:
    return f"{x:,.0f}" if abs(x) >= 10 else f"{x:.2g}"


def beyond_data(uses: Iterable[MapUse], duration_s: float,
                name: Callable[[str], str]) -> list[tuple[str, str]]:
    """(warning, reason) for each element that spent longer outside one of
    its tables' data, or above its maximum speed, than the trace may spend
    outside its band; judged on the element's longest record (its tables
    share one operating point, so their times are not added up)."""
    allowance = max(OUTSIDE_MIN_S, OUTSIDE_SHARE * duration_s)
    longest: dict[str, MapUse] = {}
    for use in sorted(uses, key=lambda u: u.outside_s):
        longest[use.el_id] = use
    out = []
    for use in longest.values():
        if use.outside_s <= allowance:
            continue
        up = use.value > use.edge
        reason = (f"{name(use.el_id)} ran {_num(abs(use.value - use.edge))} {use.unit} past "
                  f"its {use.what} for {_num(use.outside_s)} s")
        limit = ("its maximum speed is" if use.what == "maximum speed"
                 else f"its data {'ends' if up else 'starts'} at")
        out.append((f"{reason} of {_num(duration_s)} s ({use.axis} {'up' if up else 'down'} to "
                    f"{past_value(use.value, use.edge, use.unit, up, _num)} at t = {use.t:.1f} s; {limit} "
                    f"{_num(use.edge)} {use.unit}). Consumption figures per distance are not "
                    f"valid.", reason))
    return out


def terminal_checks(el_id: str, label: str, chk: TerminalCheck, left_kwh: float,
                    depleted: bool) -> tuple[list[CheckRow], list[str]]:
    """Summary rows and warnings of battery ``label`` (element ``el_id``)'s TerminalCheck; its
    usable energy left, kWh, passes unless it reached its minimum SOC
    (``depleted``). The power rows need a limit, the maximum voltage a class."""
    rows: list[CheckRow] = []
    warnings: list[str] = []
    if chk.limit_w > 0:
        limit_kw = chk.limit_w / 1000.0
        ok = chk.avg_peak_w <= chk.limit_w * (1.0 + 1e-9)
        rows += [
            (f"{label} — peak terminal power", chk.peak_w / 1000.0, "kW", None, None,
             f"{el_id}.peak_terminal_power_kw"),
            (f"{label} — peak terminal power, averaged", chk.avg_peak_w / 1000.0, "kW",
             limit_kw, ok, f"{el_id}.peak_terminal_power_averaged_kw"),
            (f"{label} — time held at the power cap (limit less margin)" if chk.enforced
             and chk.margin_pct > 0 else
             f"{label} — time {'held at' if chk.enforced else 'over'} the output power limit",
             chk.limit_s, "s", None, None, f"{el_id}.time_at_power_limit_s"),
        ]
        if not ok:
            over = f", averaged over {chk.window_s:g} s," if chk.window_s > 0 else ""
            warnings.append(f"Battery '{label}' broke its Output Power Limit: its terminal "
                            f"power{over} reached {chk.avg_peak_w / 1000.0:.1f} kW at "
                            f"t = {chk.t_avg_peak:.2f} s against {limit_kw:g} kW.")
    if chk.v_class > 0:
        v_max = max(chk.v_full, chk.v_peak)
        ok = v_max <= chk.v_class * (1.0 + 1e-9)
        rows.append((f"{label} — maximum pack voltage", v_max, "V", chk.v_class, ok,
                     f"{el_id}.max_pack_voltage_v"))
        if not ok:
            where = ("open-circuit at 100 % SOC" if chk.v_full >= chk.v_peak
                     else f"at its terminals {'while recuperating ' if chk.p_at_v_peak < 0 else ''}"
                          f"at t = {chk.t_v_peak:.2f} s")
            warnings.append(f"Battery '{label}' exceeds its Voltage Class of {chk.v_class:g} V: "
                            f"{v_max:.1f} V {where}.")
    rows += [
        (f"{label} — minimum pack voltage", chk.v_min, "V", None, None,
         f"{el_id}.min_pack_voltage_v"),
        (f"{label} — usable energy left", left_kwh, "kWh", None, not depleted,
         f"{el_id}.usable_energy_left_kwh"),
    ]
    return rows, warnings


def _time_to(ts: list[float], spd: list[float], level: float,
             also: list[float] | None = None) -> float | None:
    """When the speed (or the distance) first reaches ``level``: linear
    between the sample before and the first one at or above it; with
    ``also``, that series' value there instead of the time."""
    ys = ts if also is None else also
    for k, v in enumerate(spd):
        if v >= level:
            if k == 0:
                return ys[0]
            return ys[k - 1] + (level - spd[k - 1]) / (v - spd[k - 1]) * (ys[k] - ys[k - 1])
    return None


def _not_finite(values) -> bool:
    """Whether a value of ``values`` (None: a gap) is not a finite number;
    a NumPy array of floats (the new engine's channels) at once."""
    if getattr(getattr(values, "dtype", None), "kind", None) == "f":
        import numpy as np
        return not bool(np.isfinite(values).all())
    return any(v is not None and not math.isfinite(v) for v in values)


def judge(trace: Trace, distance_m: float, series: dict, performance: bool = False,
          duration_s: float = 0.0, uses: Iterable[MapUse] = (), stopped: bool = False,
          case=None) -> Verdict:
    """The checks a finished run must pass to be called a success; the
    trace's ``ctx`` is the run's evidence (evidence.Evidence), ``series``
    its channels' values as the engine gave them (a value that is not a
    number is one: judged before any is shown as a gap), ``uses`` the
    run's MapUse records, ``duration_s`` the time it solved, ``stopped``
    whether a stop or an error cut it short and ``case`` the SimCase (for
    an acceleration test's line and reference time)."""
    messages: list[tuple[str, str]] = []
    rows: list[CheckRow] = []
    not_followed = False

    bad = sorted({f"{el}:{port}" for (el, port), values in series.items() if _not_finite(values)})
    if bad:
        messages.append(("error", f"Non-finite values (NaN or infinity) in {', '.join(bad[:5])}"
                                  f"{' …' if len(bad) > 5 else ''} — the solution broke down, "
                                  f"so no result of this run is valid."))

    m = trace.metrics()
    if m is not None and m.cycle_km > 0.1:
        km = distance_m / 1000.0
        if km < NOT_DRIVEN_SHARE * m.cycle_km:
            not_followed = True
            messages.append(("error", f"The vehicle did not drive the cycle: {km:.2f} of "
                                      f"{m.cycle_km:.2f} km covered. Check that a motor or engine "
                                      f"drives the wheels and gets a command; no result of this "
                                      f"run is valid."))
        elif not performance and m.outside_wltp_s > max(OUTSIDE_MIN_S,
                                                       OUTSIDE_SHARE * m.duration_s):
            not_followed = True
            messages.append(("warning", (
                f"Cycle not followed: the speed was outside the ±2 km/h, "
                f"{'±1 s of travel' if trace.by_distance else '±1 s'} trace tolerance "
                f"for {m.outside_wltp_s:.0f} s of {m.duration_s:.0f} s (EPA ±2 mph band: "
                f"{m.outside_epa_s:.0f} s), up to {abs(m.max_err_kmh):.1f} km/h "
                f"{'above' if m.max_err_kmh > 0 else 'below'} the target at "
                f"t = {m.t_max_err:g} s (RMS {m.rms_kmh:.2f} km/h); it drove {km:.2f} of "
                f"{m.cycle_km:.2f} km. Consumption figures per distance are not valid. "
                f"Allowing 1 % of the run, at least 2 s, outside the band is LightSim's own "
                f"rule; the EPA accepts speeds beyond its limits for up to 2.0 s on any one "
                f"occasion (40 CFR 1066.425(b)(4)(i)), the WLTP for up to 1 s on any one "
                f"occasion and ten such a cycle (2.6.8.3.1).")))
    end_d = trace.ctx.end_distance
    if (end_d is not None and not trace.ctx.full_throttle and not stopped
            and distance_m < end_d - 1e-6):
        # a case that ends at a distance or a lap count ran out of time first
        what = (f"{case.endLaps:g} laps ({end_d:,.0f} m)"
                if case is not None and not case.endDistance and case.endLaps else f"{end_d:,.0f} m")
        messages.append(("warning", f"The vehicle did not drive the case's {what} within its "
                                    f"{duration_s:g} s duration; it drove {distance_m:,.0f} m. "
                                    f"Make the Duration longer: it is the run's time limit "
                                    f"here."))
    if trace.ctx.full_throttle and trace.times:
        rows += _acceleration(trace, case, stopped, messages)
    elif performance and trace.times:
        level, v_max = max(trace.target), max(trace.speed)
        rows.append(("Maximum speed", v_max, "km/h", None, None, "max_speed_kmh"))
        t_level = _time_to(trace.times, trace.speed, level)
        if t_level is None:
            if not stopped:  # a stopped run only did not get there yet
                messages.append(("info", f"Performance test: the vehicle did not reach the "
                                         f"{level:.4g} km/h target; its maximum speed was "
                                         f"{v_max:.1f} km/h."))
        elif t_level > trace.times[0]:  # no time when it started at the target or above
            rows.append((f"Time to {level:.4g} km/h", t_level, "s", None, None,
                         "time_to_target_s"))
    model = trace.ctx.model
    beyond = beyond_data(uses, duration_s,
                         lambda el: f"{model.cdef_of[el].name} '{model.elements[el].label}'")
    messages += [("warning", text) for text, _ in beyond]
    return Verdict(messages=tuple(messages), cycle_not_followed=not_followed, broke_down=bool(bad),
                   rows=tuple(rows), beyond_reason="; ".join(reason for _, reason in beyond))


def _acceleration(trace: Trace, case, stopped: bool,
                  messages: list[tuple[str, str]]) -> list[CheckRow]:
    """The rows of an acceleration test (SimCase.kind "acceleration"): the
    time from the start line to the line ``endDistance`` past it, with the
    case duration as its limit, and the speed there, each read where the
    trace crosses the line; the time to 100 km/h from t = 0; each
    battery's peak terminal power (when its power check does not give it)
    and mean terminal power; and the share of the run a driven wheel spent
    at the tyres' grip limit."""
    ctx, rows = trace.ctx, []
    ts, dist = trace.times, trace.dist
    start = max(0.0, case.startLine)
    d = case.endDistance if case.endDistance and case.endDistance > 0 else None
    t_end = _time_to(ts, dist, start + d) if d else None
    if t_end is not None:
        timed = t_end - _time_to(ts, dist, start)
        rows += [(f"Time to {d:g} m", timed, "s", case.duration, True,
                  "accel_time_s"),
                 (f"Speed at {d:g} m", _time_to(ts, dist, start + d, trace.speed),
                  "km/h", None, None, "accel_end_speed_kmh")]
        if case.referenceTime and case.referenceTime > 0:  # the form marks 0 or less red
            rows.append(("Gap to reference time", timed - case.referenceTime, "s",
                         None, None, "accel_gap_to_reference_s"))
    elif d and not stopped:  # a stopped run only did not get there yet
        messages.append(("warning", f"Acceleration test: the vehicle did not reach the {d:g} m "
                                    f"line within the case's {case.duration:g} s (its time "
                                    f"limit); it drove {max(0.0, dist[-1] - start):.1f} m of "
                                    f"the {d:g} m."))
    t100 = _time_to(ts, trace.speed, 100.0)
    if t100 is not None and t100 > ts[0]:
        rows.append(("Time to 100 km/h", t100, "s", None, None, "time_to_100_kmh_s"))
    run_s = ts[-1] - ts[0]
    for b in ctx.batteries.values():
        label = ctx.model.elements[b.el_id].label
        if b.check is None or b.check.limit_w <= 0:
            rows.append((f"{label} — peak terminal power", b.p_peak_w / 1000.0, "kW",
                         None, None, f"{b.el_id}.peak_terminal_power_kw"))
        if run_s > 0:
            rows.append((f"{label} — mean terminal power",
                         (b.energy_out_wh - b.energy_in_wh) * 3.6 / run_s, "kW",
                         None, None, f"{b.el_id}.mean_terminal_power_kw"))
    if run_s > 0:
        rows.append(("Time at the tyres' grip limit",
                     100.0 * ctx.grip_limited_s / run_s, "%", None, None,
                     "grip_limit_time_pct"))
    if ctx.batteries and not any(b.check and b.check.limit_w > 0 for b in ctx.batteries.values()):
        messages.append(("info", "Acceleration test: no battery has an Output Power Limit, so "
                                 "the terminal power was not checked against one. Formula "
                                 "Student allows 80 kW at the accumulator outlet, judged on a "
                                 "500 ms moving average (FS Rules 2026 v1.1 (FSG) EV 2.2.1 and "
                                 "D 10.4.1; FSUK and FSAE may differ, check the current "
                                 "season's rules): apply the battery's 'Formula Student "
                                 "Electric' preset."))
    h = float(ctx.params(ctx.veh_id).get("cg_height_m", 0) or 0) if ctx.veh_id else 0.0
    load = ("load transfer is included" if h > 0 else
            "the wheel loads do not shift as the car accelerates (the Vehicle's Centre of "
            "Gravity Height is 0), so a rear-driven car's launch grip is pessimistic and a "
            "front-driven car's optimistic")
    messages.append(("info", f"Acceleration test results are estimates: {load}; the tyres' grip "
                             f"depends on their load only through a Wheel's Load Sensitivity; and "
                             f"nothing limits wheelspin, so at "
                             f"the grip limit the power figures include the power that spins "
                             f"the wheels."))
    return rows
