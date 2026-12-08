"""Shared lookup-table parsing and interpolation.

Table parameters are stored as dicts keyed by the independent variable
(JSON object keys, i.e. numeric text): table1d = {x: y}, table2d =
{x_outer: {x_inner: y}}. Interpolation is linear. Each axis of a table has
an "outside the data" setting (MOD-18): Error stops the run, Clamp holds the
edge value (the flat extrapolation every table had before 0.3) and Linear
extends the edge segment's slope. An axis with a single point is a
constant: it is never outside. Every map-based component goes through this
module so behavior cannot drift between components.
"""
from __future__ import annotations

from bisect import bisect_left
from dataclasses import dataclass
from math import isfinite
from operator import itemgetter
from typing import Optional

Points1D = list[tuple[float, float]]
Sheets2D = list[tuple[float, Points1D]]
_X = itemgetter(0)  # a point's or a sheet's key


class TableError(ValueError):
    """Raised when tabular parameter data cannot be parsed."""


class OutsideDataError(RuntimeError):
    """A table was read outside the data of an axis set to Error."""


def parse_table1d(raw: object) -> Points1D:
    if not isinstance(raw, dict) or not raw:
        raise TableError("table1d data must be a non-empty {x: value} mapping")
    points: Points1D = []
    for k, v in raw.items():
        try:
            points.append((float(k), float(v)))  # type: ignore[arg-type]
        except (TypeError, ValueError):
            raise TableError(f"table1d entry '{k}: {v}' is not numeric")
    points.sort(key=lambda p: p[0])
    for (xa, _), (xb, _) in zip(points, points[1:]):
        if xa == xb:
            raise TableError(f"table1d has duplicate key {xa:g}")
    return points


def parse_table2d(raw: object) -> Sheets2D:
    if not isinstance(raw, dict) or not raw:
        raise TableError("table2d data must be a non-empty {x: {y: value}} mapping")
    sheets: Sheets2D = []
    for k, inner in raw.items():
        try:
            x = float(k)  # type: ignore[arg-type]
        except (TypeError, ValueError):
            raise TableError(f"table2d outer key '{k}' is not numeric")
        sheets.append((x, parse_table1d(inner)))
    sheets.sort(key=lambda s: s[0])
    for (xa, _), (xb, _) in zip(sheets, sheets[1:]):
        if xa == xb:
            raise TableError(f"table2d has duplicate outer key {xa:g}")
    return sheets


def _fmt(x: float) -> str:
    return f"{x:g}"


def empty_cells(raw: object, depth: int, names: tuple[str, ...] | list[str] = (),
                units: tuple[str, ...] | list[str] = ()) -> list[str]:
    """The points of a nested table's grid that hold no value, as "Speed 0
    rpm, Torque 50 N·m". The grid is every breakpoint any part of the table
    has, per axis: what a table editor shows, a missing point as an empty
    cell (the editors store an emptied cell by leaving its point out)."""
    def nums(node: object) -> dict[float, object]:
        out: dict[float, object] = {}
        for k, v in (node.items() if isinstance(node, dict) else ()):
            try:
                out.setdefault(float(k), v)
            except (TypeError, ValueError):
                pass
        return out

    axes: list[set[float]] = [set() for _ in range(depth)]

    def collect(node: object, level: int) -> None:
        if level < depth:
            for x, v in nums(node).items():
                axes[level].add(x)
                collect(v, level + 1)

    collect(raw, 0)
    order = [sorted(a) for a in axes]
    found: list[str] = []

    def label(level: int, x: float) -> str:
        name = names[level] if level < len(names) else f"axis {level + 1}"
        unit = f" {units[level]}" if level < len(units) and units[level] else ""
        return f"{name} {_fmt(x)}{unit}"

    def visit(node: object, level: int, path: list[str]) -> None:
        here = nums(node)
        for x in order[level]:
            at = [*path, label(level, x)]
            v = here.get(x)
            if level < depth - 1:
                visit(v, level + 1, at)
            elif v is None or v == "":
                found.append(", ".join(at))

    if depth >= 1:
        visit(raw, 0, [])
    return found


def empty_text(cells: list[str]) -> str:
    """"2 cells are empty: at …", naming the first three."""
    n = len(cells)
    more = " …" if n > 3 else ""
    return f"{n} cell{'s are' if n > 1 else ' is'} empty: at {'; '.join(cells[:3])}{more}"


def parse_grid(raw: object, depth: int, names: tuple[str, ...] | list[str] = ()
               ) -> tuple[list[list[float]], list[float]]:
    """A table of depth axes that is a full grid (docs/spec/tables.md):
    its breakpoints per axis, increasing, and its values row-major with the
    first axis outermost. names name the axes in the messages."""
    if depth < 1:
        raise TableError("a table needs at least one axis")
    axes: list[Optional[list[float]]] = [None] * depth
    values: list[float] = []

    def name(level: int) -> str:
        return names[level] if level < len(names) else f"axis {level + 1}"

    def where(path: list[str]) -> str:
        return " at " + ", ".join(path) if path else ""

    def walk(node: object, level: int, path: list[str]) -> None:
        if not isinstance(node, dict) or not node:
            raise TableError(f"the table must be nested one level per axis, with at least one "
                             f"{name(level)} breakpoint{where(path)}")
        keys: list[tuple[float, str]] = []
        for k in node:
            try:
                x = float(k)
            except (TypeError, ValueError):
                raise TableError(f"the {name(level)} breakpoint '{k}'{where(path)} is not a number")
            if not isfinite(x):
                raise TableError(f"the {name(level)} breakpoint '{k}'{where(path)} is not a number")
            keys.append((x, k))
        keys.sort(key=_X)
        for (xa, _), (xb, _) in zip(keys, keys[1:]):
            if xa == xb:
                raise TableError(f"{name(level)} {_fmt(xa)} is there twice{where(path)}")
        xs = [x for x, _ in keys]
        if axes[level] is None:
            axes[level] = xs
        elif axes[level] != xs:
            # breakpoints that differ are cells left empty, as an editor shows them
            raise TableError(f"it is not a full grid: {empty_text(empty_cells(raw, depth, names))}")
        for x, k in keys:
            here = [*path, f"{name(level)} {_fmt(x)}"]
            if level < depth - 1:
                walk(node[k], level + 1, here)
                continue
            v = node[k]
            try:
                if isinstance(v, (dict, list)):
                    raise ValueError
                y = float(v)  # type: ignore[arg-type]
            except (TypeError, ValueError):
                raise TableError(f"the value{where(here)} is not a number")
            if not isfinite(y):
                raise TableError(f"the value{where(here)} is not a number")
            values.append(y)

    walk(raw, 0, [])
    return [a or [] for a in axes], values


def depth_of(raw: object) -> int:
    """How many levels a nested table has, along its first keys."""
    n = 0
    while isinstance(raw, dict) and raw:
        raw, n = next(iter(raw.values())), n + 1
    return n


MAP_BLOCK = "signal.map"  # the Map block (docs/spec/tables.md)


def map_problems(label: str, ports: list, maps: object) -> list[str]:
    """What is wrong with a Map block's ports and tables: no input or no
    output, a port that is not a signal input or output, a table missing or
    of no output, a table that is not a full grid over the inputs, or
    tables whose grids differ."""
    out: list[str] = []
    inputs = [p for p in ports if p.direction == "input"]
    outputs = [p for p in ports if p.direction == "output"]
    for p in ports:
        if p.direction not in ("input", "output"):
            out.append(f"'{label}': its port '{p.name}' must be an input or an output.")
    if not inputs:
        out.append(f"'{label}' has no input: add one in its parameters (each input is an axis of "
                   f"its tables).")
    if not outputs:
        out.append(f"'{label}' has no output: add one in its parameters (each output has a table).")
    tables = maps if isinstance(maps, dict) else {}
    if not isinstance(maps, dict):
        out.append(f"'{label}': its Maps must be an object of a table per output.")
    ids = [p.id for p in outputs]
    for i in ids:
        if i not in tables:
            out.append(f"'{label}' has no table for its output '{i}'.")
    for k in tables:
        if k not in ids:
            out.append(f"'{label}' has a table for '{k}', which is not one of its outputs.")
    if not inputs:
        return out
    names = [p.name for p in inputs]
    grid, first = None, None
    for o in outputs:
        if o.id not in tables:
            continue
        try:
            axes, _ = parse_grid(tables[o.id], len(inputs), names)
        except TableError as e:
            out.append(f"'{label}', output '{o.name}': {e}.")
            continue
        if grid is None:
            grid, first = axes, o.name
        elif axes != grid:
            axis = next(n for n, a, b in zip(names, axes, grid) if a != b)
            out.append(f"'{label}': the outputs '{first}' and '{o.name}' have different {axis} "
                       f"breakpoints; a Map block's outputs share one grid.")
    return out


def interp1(points: Points1D, x: float, linear: bool = False) -> float:
    """Piecewise-linear lookup; beyond the ends flat, or with ``linear`` on
    the slope of the end segment."""
    if not points:
        return 0.0
    if x <= points[0][0]:
        if linear and len(points) > 1 and x < points[0][0]:
            (xa, ya), (xb, yb) = points[0], points[1]
            return ya + (yb - ya) * (x - xa) / (xb - xa)
        return points[0][1]
    if x >= points[-1][0] or x != x:  # NaN: no segment holds it
        if linear and len(points) > 1 and x > points[-1][0]:
            (xa, ya), (xb, yb) = points[-2], points[-1]
            return yb + (yb - ya) * (x - xb) / (xb - xa)
        return points[-1][1]
    # bisection for the first point at or beyond x: it ends the segment that
    # holds x (an interior grid point belongs to the segment it ends)
    lo = bisect_left(points, x, 1, len(points) - 1, key=_X)
    xa, ya = points[lo - 1]
    xb, yb = points[lo]
    if xb == xa:
        return yb
    return ya + (yb - ya) * (x - xa) / (xb - xa)


def interp2(sheets: Sheets2D, x_outer: float, x_inner: float,
            linear: tuple[bool, bool] = (False, False)) -> float:
    """Bilinear lookup: interpolate along the inner axis on the two outer
    sheets bracketing x_outer, then linearly between them. Outside the grid
    each axis is held flat, or extended on its edge slope where ``linear``
    (outer, inner) says so."""
    if not sheets:
        return 0.0
    lin_outer, lin_inner = linear
    if not sheets[0][0] < x_outer < sheets[-1][0]:  # on or past an edge, or NaN
        edge = 0 if x_outer <= sheets[0][0] else -1
        if (not lin_outer or len(sheets) < 2 or x_outer == sheets[edge][0]
                or x_outer != x_outer):
            return interp1(sheets[edge][1], x_inner, lin_inner)
        lo = 1 if edge == 0 else len(sheets) - 1  # extend the edge pair of sheets
    else:
        lo = bisect_left(sheets, x_outer, 1, len(sheets) - 1, key=_X)  # as in interp1
    xa, pa = sheets[lo - 1]
    xb, pb = sheets[lo]
    ya = interp1(pa, x_inner, lin_inner)
    yb = interp1(pb, x_inner, lin_inner)
    if xb == xa:
        return yb
    return ya + (yb - ya) * (x_outer - xa) / (xb - xa)


def slug(text: str) -> str:
    """``text`` as a lower-case word for a summary key: "Full-Load Torque"
    → "full_load_torque"."""
    return "_".join("".join(c if c.isalnum() else " " for c in text.lower()).split())


def past_value(v: float, edge: float, unit: str, up: bool,
               fmt=lambda x: f"{x:.6g}") -> str:
    """``v``, read past a table's ``edge`` (above it when ``up``), as a message
    says it: "4000.5 1/min", or "just above 4000 1/min" where its digits are
    the edge's own (a run stops a hair past the edge, beyond the solver's
    tolerance: app pass 2, defect 14)."""
    if fmt(v) != fmt(edge):
        return f"{fmt(v)} {unit}"
    return f"just {'above' if up else 'below'} {fmt(edge)} {unit}"


@dataclass
class MapUse:
    """How far a run went past the data of one table axis, or past a
    machine's maximum speed (``what`` = "maximum speed"). Counted at the
    operating point the run used (not at trial lookups), for each solver
    step it was outside, whichever edge; ``value`` is the furthest point
    past ``edge`` and ``t`` when it was reached, both meaningful once
    ``outside_s`` > 0. An axis set to Error never counts: the run stops.
    RunContext.map_use holds every record of a run."""

    el_id: str
    what: str  # "'Full-Load Torque' table" or "maximum speed"
    axis: str  # the axis name, e.g. "Speed"
    unit: str  # its unit, e.g. "1/min"
    edge: float  # the edge of the data the furthest point lies past
    outside_s: float = 0.0  # solver seconds outside
    value: float = 0.0
    t: float = 0.0
    table: str = ""  # the table parameter's key ("" for the maximum speed)

    def count(self, value: float, edge: float, t: float, dt: float) -> bool:
        """Add a step outside at ``value``; True the first time."""
        first = self.outside_s == 0.0
        self.outside_s += dt
        if first or abs(value - edge) > abs(self.value - self.edge):
            self.value, self.edge, self.t = value, edge, t
        return first


def inner_range(sheets: Sheets2D) -> tuple[float, float] | None:
    """A 2D table's inner range on every sheet (its narrowest), so no sheet
    is read beyond its own data; None when no sheet has two points."""
    rows = [p for _, p in sheets if len(p) > 1]
    return (max(p[0][0] for p in rows), min(p[-1][0] for p in rows)) if rows else None


class Map:
    """A parsed table with its "outside the data" setting per axis
    ('error', 'clamp' or 'linear') and a MapUse record per axis. ``at``
    reads it (an Error axis raises OutsideDataError outside its data);
    ``count`` books the point a step's result was read at."""

    def __init__(self, pts: list, name: str, policy: list[str], uses: list[MapUse]):
        self.name = name  # e.g. "E-Motor 'E-Motor' Full-Load Torque"
        self.policy = policy
        self.uses = uses
        self.linear = tuple(p == "linear" for p in policy)
        self.error_axes = [i for i, p in enumerate(policy) if p == "error"]
        self.counted = [i for i, p in enumerate(policy) if p != "error"]
        self.set(pts)

    def set(self, pts: list) -> None:
        """New data (a live edit); the counts carry on."""
        self.pts = pts
        # the data's range per axis (a 2D table's inner one on every sheet),
        # and the bounds past which a value is outside it: float noise at an
        # edge, such as a motor at its last speed point, is inside
        self.ranges = [(pts[0][0], pts[-1][0]) if len(pts) > 1 else None]
        # a 2D table whose sheets cover different ranges of the inner axis
        # (today's engine judges it on the narrowest; the new engine judges
        # a read against the sheets it uses), and the widest range they span
        self.uneven, self.span = False, None
        if len(self.policy) == 2:
            self.ranges.append(inner_range(pts))
            rows = [p for _, p in pts if len(p) > 1]
            self.uneven = len({(p[0][0], p[-1][0]) for p in rows}) > 1
            if rows:
                self.span = (min(p[0][0] for p in rows), max(p[-1][0] for p in rows))
        self.bounds = []
        for r in self.ranges:
            tol = 1e-9 * max(abs(r[0]), abs(r[1])) if r else 0.0
            self.bounds.append((r[0] - tol, r[1] + tol) if r else None)

    def edge(self, i: int, x: float) -> float | None:
        """The edge of axis i's data that x lies past, or None inside it."""
        b = self.bounds[i]
        if b is None:
            return None
        return self.ranges[i][0] if x < b[0] else self.ranges[i][1] if x > b[1] else None

    def at(self, x: float, y: float | None = None) -> float:
        for i in self.error_axes:
            v = y if i else x
            b = self.bounds[i]  # (edge(i, v), inline: read every solver step)
            if b is not None and (v < b[0] or v > b[1]):
                lo, hi = self.ranges[i]
                use = self.uses[i]
                up = v > b[1]
                raise OutsideDataError(
                    f"{self.name}: {use.axis} {past_value(v, hi if up else lo, use.unit, up)}"
                    f" is outside its data "
                    f"({lo:g} to {hi:g} {use.unit})")
        if y is None:
            return interp1(self.pts, x, self.linear[0])
        return interp2(self.pts, x, y, self.linear)  # type: ignore[arg-type]

    def count(self, t: float, dt: float, *point: float) -> list[MapUse]:
        """Book ``point`` as where this step's result was read; returns the
        records first left now. (An Error axis never gets here outside its
        data: ``at`` stopped the run.)"""
        first = []
        for i in self.counted:
            v = point[i]
            b = self.bounds[i]  # (edge(i, v), inline: booked every solver step)
            if b is None or b[0] <= v <= b[1] or v != v:
                continue
            e = self.edge(i, v)
            if e is not None and self.uses[i].count(v, e, t, dt):
                first.append(self.uses[i])
        return first
