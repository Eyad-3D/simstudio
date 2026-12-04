"""new_lap.thin, every channel at once, gives what one channel at a time
gives, to the last bit; a channel with a NaN goes the one-at-a-time way."""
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


def _case(seed: int, with_nan: bool):
    rng = random.Random(seed)
    n = 997
    times = [0.0]
    for _ in range(n - 1):  # uneven steps, a repeated time among them
        times.append(times[-1] + rng.choice([0.0, 1e-3, 0.37, 0.0101, 2.5]))
    names = [f"c{i}" for i in range(9)]
    vmin, vmax, vmean, raw = {}, {}, {}, {}
    for i, k in enumerate(names):
        nan_at = rng.randrange(n) if with_nan and i % 3 == 0 else None
        vmin[k], vmax[k], vmean[k] = (_series(rng, n, nan_at) for _ in range(3))
        raw[k] = _series(rng, n)
    return times, raw, vmin, vmax, vmean


def test_thin_is_one_channel_at_a_time_to_the_bit():
    for seed in range(4):
        for with_nan in (False, True):
            for every in (1, 7, 25, 2000):
                args = _case(seed, with_nan)
                assert _same(thin(*args, every), _thin_each(*args, every)), (seed, with_nan, every)
