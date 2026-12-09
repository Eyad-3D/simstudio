"""A value a part shows only with another setting (showIf): no run reads it,
so its limits refuse no run."""

from __future__ import annotations

import copy
import json

import pytest

from app.library import library_by_id
from app.solver import new_engine, simulate
from app.storage import load_example
from app.validation import validate_project, value_problems

# one part of each kind that hides values: (example, element's part, the setting)
PARTS = [("bev-car", "vehicle.body", "road_load_mode"),
         ("bev-car", "battery.generic", "pack_model"),
         ("bev-car", "mech.differential", "type")]


def _part(proj, def_id):
    return next(e for s in proj.systems for e in s.elements if e.componentDefId == def_id)


def _hidden_numbers(cdef, setting_key, choice):
    return [p for p in cdef.parameters if p.type == "number" and p.showIf is not None
            and p.showIf.key == setting_key and choice not in p.showIf.values]


def _another(pdef, value: float) -> float:
    """A value other than ``value``, inside the limits."""
    return next(v for v in (value * 1.37 + 0.11, value * 0.61, value + 1.0)
                if v != value and pdef.range_problem(v) is None)


def _result(proj, case_id) -> str:
    result = simulate(proj, case_id)
    assert result.status == "success", result.messages
    return json.dumps(result.model_dump(), sort_keys=True, default=str)


def test_every_part_that_hides_values_is_in_this_file():
    hiding = {c.id for c in library_by_id().values() if any(p.showIf for p in c.parameters)}
    assert hiding == {def_id for _, def_id, _ in PARTS}


@pytest.mark.parametrize("example, def_id, setting_key", PARTS)
def test_a_run_does_not_read_a_value_its_setting_hides(example, def_id, setting_key):
    """With each choice of the setting, every number hidden then is changed
    (inside its limits) and the run's result is the same to the last digit.
    A hidden value a run did read would have to keep its limits."""
    cdef = library_by_id()[def_id]
    choices = next(p for p in cdef.parameters if p.key == setting_key).options
    seen = 0
    for choice in choices:
        proj = load_example(example)
        case_id = proj.cases[0].id
        el = _part(proj, def_id)
        el.parameterOverrides[setting_key] = choice
        hidden = _hidden_numbers(cdef, setting_key, choice)
        if not hidden or new_engine.unsupported(proj, case_id) is not None:
            continue
        base = _result(proj, case_id)
        for p in hidden:
            el.parameterOverrides[p.key] = _another(p, float(el.parameterOverrides.get(p.key, p.default)))
        assert _result(proj, case_id) == base, (def_id, choice)
        seen += len(hidden)
    assert seen


def test_a_hidden_value_outside_its_limits_refuses_no_run():
    """A Cd of -1 typed with drag and rolling resistance, then road load set
    to coefficients: the window no longer shows Cd, the run does not read
    it, and Data Checks said "Drag Coefficient ... must be at least 0" of a
    value the user could not see. Shown again, it is refused again; so is a
    case that brings it back into use."""
    proj = load_example("bev-car")
    case_id = proj.cases[0].id
    veh = _part(proj, "vehicle.body")
    veh.parameterOverrides["cd"] = -1.0

    def refused(p):
        return [c.text for c in validate_project(p) if c.level == "error"
                and ("Drag Coefficient" in c.text or "Frontal Area" in c.text)]

    assert refused(proj) and value_problems(proj, case_id)
    veh.parameterOverrides["road_load_mode"] = "Coefficients A/B/C"
    assert refused(proj) == [] and value_problems(proj, case_id) == []
    assert simulate(proj, case_id).status == "success"
    # a case that sets road load back to drag and rolling resistance reads the Cd
    back = copy.deepcopy(proj)
    case = next(c for c in back.cases if c.id == case_id)
    case.parameterOverrides = {**(case.parameterOverrides or {}),
                               veh.id: {"road_load_mode": "Drag and rolling resistance"}}
    assert value_problems(back, case_id)
    # a case's own value of a hidden parameter breaks no limit either
    own = copy.deepcopy(proj)
    case = next(c for c in own.cases if c.id == case_id)
    case.parameterOverrides = {**(case.parameterOverrides or {}), veh.id: {"frontal_area_m2": -2.0}}
    assert refused(own) == [] and value_problems(own, case_id) == []
