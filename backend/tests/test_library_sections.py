"""The parameter window's sections (U-4.9): a part's parameters under plain
headings, the rarely used ones in a last section that starts folded. Library
data only: a wrong split is worse than none, so a small part has none."""
from __future__ import annotations

from app.library import load_library

# a part with fewer parameters than this shows them as one list
FEW = 10


def test_every_parameter_of_a_sectioned_part_is_under_one_of_its_sections():
    sectioned = [c for c in load_library() if c.sections]
    assert {c.id for c in sectioned} >= {"battery.generic", "vehicle.body", "propulsion.wheel"}
    for comp in sectioned:
        names = [s.name for s in comp.sections]
        assert len(set(names)) == len(names), comp.id
        used = [p.section for p in comp.parameters]
        missing = [p.key for p in comp.parameters if p.section not in names]
        assert not missing, f"{comp.id}: {missing} under no section of the part"
        # every heading has a parameter, and there are two at least
        assert set(used) == set(names) and len(names) >= 2, comp.id
        # only the last one may start folded, and something stays open
        assert not any(s.folded for s in comp.sections[:-1]), comp.id
        assert not comp.sections[0].folded, comp.id


def test_a_part_with_few_parameters_has_no_sections():
    for comp in load_library():
        if len(comp.parameters) < FEW:
            assert not comp.sections, f"{comp.id} has {len(comp.parameters)} parameters and sections"
        if not comp.sections:
            assert all(p.section is None for p in comp.parameters), comp.id


def test_a_value_shown_only_with_a_setting_names_a_choice_of_its_part():
    # a part's window shows a value only while the setting that uses it is
    # chosen (showIf); the setting is a choice of the same part, and each
    # value it names is one of that choice's options
    for comp in load_library():
        by_key = {p.key: p for p in comp.parameters}
        for p in comp.parameters:
            if p.showIf is None:
                continue
            choice = by_key.get(p.showIf.key)
            assert choice is not None and choice.type in ("enum", "boolean"), (comp.id, p.key)
            options = choice.options if choice.type == "enum" else [True, False]
            assert set(p.showIf.values) <= set(options), (comp.id, p.key)


def test_the_vehicle_shows_the_road_load_values_its_setting_uses():
    # the solver reads Cd and the frontal area only for drag and rolling
    # resistance, and A, B, C and "Coefficients Include Driveline Losses"
    # only for coefficients (network.py and facts.rs: lossless axle only with
    # coefficients) (round 2 item 4)
    (veh,) = [c for c in load_library() if c.id == "vehicle.body"]
    shown = {p.key: (p.showIf.values if p.showIf else None) for p in veh.parameters}
    assert shown == {
        "mass_kg": None, "cd": ["Drag and rolling resistance"],
        "frontal_area_m2": ["Drag and rolling resistance"], "road_load_mode": None,
        "road_load_a_N": ["Coefficients A/B/C"], "road_load_b_N_per_kmh": ["Coefficients A/B/C"],
        "road_load_c_N_per_kmh2": ["Coefficients A/B/C"],
        "abc_include_driveline_losses": ["Coefficients A/B/C"],
        "initial_speed_kmh": None, "cg_height_m": None, "wheelbase_m": None,
        "downforce_cza_m2": None, "aero_balance_front_pct": None,
        "track_front_m": None, "track_rear_m": None,
    }
