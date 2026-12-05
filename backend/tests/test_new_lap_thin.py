"""new_lap.thin, every channel at once, gives what one channel at a time
gives, to the last bit and the sign of a zero; a channel with a NaN, or with
a -0.0 among its extremes, goes the one-at-a-time way."""
import math
import random

from app.solver.new_lap import _thin_each, thin


def _series(rng: random.Random, n: int, nan_at: int | None = None) -> list[float]:
    x = [rng.uniform(-50.0, 50.0) * 10.0 ** rng.randint(-6, 3) for _ in range(n)]
    if nan_at is not None:
        x[nan_at] = math.nan
    return x


def _same(a, b) -> bool:
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(_same(a[k], b[k]) for k in a)
    if isinstance(a, (list, tuple)):
        return len(a) == len(b) and all(_same(x, y) for x, y in zip(a, b))
    return (math.isnan(a) and math.isnan(b)) or (a == b and math.copysign(1, a) == math.copysign(1, b))


def _times(rng: random.Random, n: int) -> list[float]:
    times = [0.0]
    for _ in range(n - 1):  # uneven steps, repeated times among them
        times.append(times[-1] + rng.choice([0.0, 1e-3, 0.37, 0.0101, 2.5]))
    return times


def _case(seed: int, with_nan: bool):
    rng = random.Random(seed)
    n = 997
    times = _times(rng, n)
    names = [f"c{i}" for i in range(9)]
    vmin, vmax, vmean, raw = {}, {}, {}, {}
    for i, k in enumerate(names):
        nan_at = rng.randrange(n) if with_nan and i % 3 == 0 else None
        vmin[k], vmax[k], vmean[k] = (_series(rng, n, nan_at) for _ in range(3))
        raw[k] = _series(rng, n)
    return times, raw, vmin, vmax, vmean


def _zeros_case(seed: int):
    """Zeros of both signs: -0.0 only in the mean, in the minimum, in the
    maximum; a mean that is -0.0 throughout (every window's terms -0.0); a
    negative mean over repeated times (terms of -0.0 there)."""
    rng = random.Random(seed)
    n = 601
    times = _times(rng, n)
    zeros = lambda x: [rng.choice([0.0, -0.0, v]) for v in x]  # noqa: E731
    vmin, vmax, vmean, raw = {}, {}, {}, {}
    for k in ("mean_zeros", "min_zeros", "max_zeros", "mean_minus_zero", "repeated", "plain"):
        vmin[k], vmax[k], vmean[k], raw[k] = (_series(rng, n) for _ in range(4))
    vmean["mean_zeros"] = zeros(vmean["mean_zeros"])
    vmin["min_zeros"] = zeros(vmin["min_zeros"])
    vmax["max_zeros"] = zeros(vmax["max_zeros"])
    vmean["mean_minus_zero"] = [-0.0] * n
    vmean["repeated"] = [-abs(v) if k > 0 and times[k] == times[k - 1] else -0.0
                         for k, v in enumerate(vmean["repeated"])]
    return times, raw, vmin, vmax, vmean


def test_thin_is_one_channel_at_a_time_to_the_bit():
    for seed in range(4):
        for with_nan in (False, True):
            for every in (1, 7, 25, 2000):
                args = _case(seed, with_nan)
                assert _same(thin(*args, every), _thin_each(*args, every)), (seed, with_nan, every)


def test_thin_keeps_the_sign_of_zero():
    for seed in range(4):
        for every in (1, 2, 7, 25, 2000):
            args = _zeros_case(seed)
            got = thin(*args, every)
            assert _same(got, _thin_each(*args, every)), (seed, every)
            # (a mean of -0.0 terms over a window that takes time sums to +0.0)
            times, mu = got[0], got[4]["mean_minus_zero"]
            assert all(math.copysign(1, m) > 0 for a, b, m in zip(times, times[1:], mu[1:]) if b > a)
