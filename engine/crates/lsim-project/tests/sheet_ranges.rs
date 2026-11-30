//! A table whose sheets cover different ranges of an axis: a read is
//! outside the data where a sheet it uses with a nonzero weight is read past
//! its own range (`lsim_ir::TableAxis::own`), whatever the number of axes.
//! An axis set to Error stops the run at the crossing, also where the read
//! crosses a point of an axis before it into a sheet that does not cover
//! it; Clamp counts only that time.

use lsim_ir::table::{Outside, TableData};
use lsim_lib::table::{StoredAxis, stored_data};
use lsim_solve::SolverOptions;
use serde_json::{Value, json};

mod common;

/// The table `table` in its stored form, its axes' rules `outside`.
fn data(table: Value, outside: &[Outside]) -> TableData {
    let one = lsim_lib::blocks::catalog::app_unit("");
    let axes: Vec<StoredAxis> = outside
        .iter()
        .enumerate()
        .map(|(k, &o)| StoredAxis { name: format!("axis {k}"), unit: one, outside: o })
        .collect();
    stored_data(&table, &axes, one).expect("the table").with_units(&["1", "1", "1"])
}

/// x = t; y = f(x, 20 + 1e-3·x), or f(x, 1, 20 + 1e-3·x) for three axes
/// (the last argument moves a little with the state).
fn run(data: TableData, t_end: f64) -> Result<lsim_solve::SimResult, String> {
    use lsim_lib::x::*;
    let last = c(20.0) + c(1e-3) * n("x");
    let at = if data.dims() == 3 { vec![n("x"), c(1.0), last] } else { vec![n("x"), last] };
    let def = lsim_ir::ComponentDef {
        name: "Test.Sheets".into(),
        doc: "a table of sheets of different ranges".into(),
        params: vec![lsim_lib::table::table_param("f", "1", data, "the table")],
        vars: vec![state("x", "1", 0.0, "the first argument"), var("y", "1", "the table's value")],
        equations: vec![
            eq(der("x"), c(1.0), "x = t"),
            eq(n("y"), lsim_ir::expr::table("f", at), "the table"),
        ],
        ..Default::default()
    };
    let mut lib = common::lib();
    lib.add(def);
    let top = common::model("M", vec![common::part("s", "Test.Sheets", &[])], &[]);
    let built = lsim_project::model::Model::build(&lib, &top).unwrap_or_else(|e| {
        panic!("{}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n"))
    });
    let opts = SolverOptions { rtol: 1e-8, atol: 1e-10, ..Default::default() };
    built
        .run(&opts, lsim_solve::OutputGrid { t0: 0.0, t_end, dt: 0.5 }, &mut [])
        .map_err(|e| e.to_string())
}

/// Where a run stopped: the time its error names (`at t = … s`).
fn stopped_at(e: &str) -> f64 {
    let rest = &e[e.find("at t = ").expect("a time") + 7..];
    rest[..rest.find(' ').expect("its end")].parse().expect("a number")
}

/// Sheets at x = 0, 1, 2 and 3, the one at 2 covering 50 to 300 of the
/// inner axis, the others 0 to 300.
fn sheets() -> Value {
    let sheet = |from: &str| json!({ from: 1.0, "300": 2.0 });
    json!({ "0": sheet("0"), "1": sheet("0"), "2": sheet("50"), "3": sheet("0") })
}

#[test]
fn an_error_axis_stops_where_the_read_crosses_into_a_sheet_that_does_not_cover_it() {
    // up to x = 1 the read uses the sheets at 0 and 1 (at 1 exactly that
    // sheet alone): inside; past 1 the sheet at 2 too, which starts at 50:
    // outside, and the run stops there, not a step later and not before
    // (before: the import refused the table; today's engine stops at the
    // start, 20 being outside the narrowest range, 50 to 300)
    let e = run(data(sheets(), &[Outside::Clamp, Outside::Error]), 5.0).map(|_| ()).unwrap_err();
    assert!(e.contains("outside its data") && e.contains("second"), "{e}");
    let t = stopped_at(&e);
    assert!((1.0..1.0 + 1e-6).contains(&t), "stopped at {t}: {e}");
    // its data where it stopped: the sheets at 1 and 2 overlap on 50 to 300
    assert!(e.contains("its data 50 to 300"), "{e}");
}

#[test]
fn a_clamp_axis_counts_only_where_a_sheet_the_read_uses_is_past_its_own_range() {
    // outside from x = 1 to 3 (the sheet at 2 used; at 3 exactly the sheet
    // there alone, and past it, held, that one alone): 2 s of the 4 s run;
    // today's engine counts all 4 s (20 is outside the narrowest range)
    let r = run(data(sheets(), &[Outside::Clamp, Outside::Clamp]), 4.0).unwrap();
    let inner: Vec<_> = r.report.table_outside.iter().filter(|o| o.axis == 1).collect();
    assert_eq!(inner.len(), 1, "{:?}", r.report.table_outside);
    let o = inner[0];
    assert!((o.total - 2.0).abs() < 1e-6 && (o.first - 1.0).abs() < 1e-6, "{o:?}");
    // the edge it was past is the start of the sheets it read (the axis's
    // own first and last point stay its whole range)
    assert_eq!((o.edge, o.lo, o.hi), (50.0, 0.0, 300.0), "{o:?}");
    // sheets that all cover 20: nothing counted on that axis
    let even = json!({ "0": {"0": 1.0, "300": 2.0}, "3": {"0": 1.0, "300": 2.0} });
    let r = run(data(even, &[Outside::Clamp, Outside::Clamp]), 4.0).unwrap();
    assert!(r.report.table_outside.iter().all(|o| o.axis != 1), "{:?}", r.report.table_outside);
}

#[test]
fn a_table_of_three_axes_stops_where_the_read_crosses_into_a_sheet_that_does_not_cover_it() {
    // a (1, 2) × b (0, 2) × c: the sheet at a = 2, b = 2 from 50, the others
    // from 0; read at (x, 1, 20): before a = 1 held (Clamp), the sheets at
    // a = 1 alone, which cover 20; from a = 1 on, the one at a = 2, b = 2
    // too: the run stops there
    let table = json!({
        "1": {"0": {"0": 1.0, "300": 2.0}, "2": {"0": 1.0, "300": 2.0}},
        "2": {"0": {"0": 1.0, "300": 2.0}, "2": {"50": 1.0, "300": 2.0}}
    });
    let e = run(data(table, &[Outside::Clamp, Outside::Linear, Outside::Error]), 5.0)
        .map(|_| ())
        .unwrap_err();
    assert!(e.contains("outside its data") && e.contains("third"), "{e}");
    let t = stopped_at(&e);
    assert!((1.0..1.0 + 1e-6).contains(&t), "stopped at {t}: {e}");
}
