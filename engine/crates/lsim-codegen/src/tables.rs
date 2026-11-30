//! The table runtime of the generated code: the `lsim_tab*` symbols it
//! calls and the store of a compiled model's interpolants (DESIGN.md,
//! *Code generation*). The interpolants themselves are `lsim-ir`'s
//! ([`lsim_ir::interp`]), shared with the interpreter, preparation and the
//! solver.

pub use lsim_ir::interp::{Table, steffen_slopes};
use lsim_ir::table::TableData;

/// The value of 1-D table `t` at `x`.
///
/// # Safety
/// `t` must point to a live [`Table`].
pub(crate) unsafe extern "C" fn lsim_tab1(t: *const Table, x: f64) -> f64 {
    // SAFETY: by the caller's contract (the generated code passes the
    // table store's pointers, which live as long as the compiled model).
    let t = unsafe { &*t };
    t.value(&[x])
}

/// The value of 1-D table `t` at `x`; writes the derivative to `d[0]`.
///
/// # Safety
/// `t` must point to a live [`Table`], `d` to one writable value.
pub(crate) unsafe extern "C" fn lsim_tab1d(t: *const Table, x: f64, d: *mut f64) -> f64 {
    // SAFETY: as in `lsim_tab1`; `d` is the generated code's scratch.
    unsafe {
        let mut g = [0.0];
        let v = (*t).eval_into(&[x], &mut g);
        *d = g[0];
        v
    }
}

/// The value of 2-D table `t` at `(x, y)`.
///
/// # Safety
/// `t` must point to a live [`Table`].
pub(crate) unsafe extern "C" fn lsim_tab2(t: *const Table, x: f64, y: f64) -> f64 {
    // SAFETY: as in `lsim_tab1`.
    unsafe { (*t).value(&[x, y]) }
}

/// The value of 2-D table `t` at `(x, y)`; writes the partial derivatives
/// to `d[0]` and `d[1]`.
///
/// # Safety
/// `t` must point to a live [`Table`], `d` to two writable values.
pub(crate) unsafe extern "C" fn lsim_tab2d(t: *const Table, x: f64, y: f64, d: *mut f64) -> f64 {
    // SAFETY: as in `lsim_tab1d`.
    unsafe {
        let mut g = [0.0; 2];
        let v = (*t).eval_into(&[x, y], &mut g);
        *d = g[0];
        *d.add(1) = g[1];
        v
    }
}

/// The value of table `t` (of `n` axes, three or more) at the `n`
/// arguments at `x`.
///
/// # Safety
/// `t` must point to a live [`Table`], `x` to `n` readable values.
pub(crate) unsafe extern "C" fn lsim_tabn(t: *const Table, x: *const f64, n: i64) -> f64 {
    // SAFETY: as in `lsim_tab1`; `x` is the generated code's scratch.
    unsafe { (*t).value(std::slice::from_raw_parts(x, n as usize)) }
}

/// The value of table `t` (of `n` axes, three or more) at the `n`
/// arguments at `x`; writes its partial derivatives to `d[0..n]`.
///
/// # Safety
/// `t` must point to a live [`Table`], `x` to `n` readable values and `d`
/// to `n` writable ones (not overlapping `x`).
pub(crate) unsafe extern "C" fn lsim_tabnd(
    t: *const Table,
    x: *const f64,
    n: i64,
    d: *mut f64,
) -> f64 {
    // SAFETY: as in `lsim_tabn`; `d` is the generated code's scratch.
    unsafe {
        let n = n as usize;
        (*t).eval_into(std::slice::from_raw_parts(x, n), std::slice::from_raw_parts_mut(d, n))
    }
}

/// Table `t`'s guard of axis `axis` at argument `a`.
///
/// # Safety
/// `t` must point to a live [`Table`].
pub(crate) unsafe extern "C" fn lsim_tab_guard(t: *const Table, axis: i64, a: f64) -> f64 {
    // SAFETY: as in `lsim_tab1`.
    unsafe { (*t).guard(axis as usize, a) }
}

/// Table `t`'s guard of axis `axis` at the `n` arguments at `x` (those up
/// to that axis: [`Table::guard_at`]).
///
/// # Safety
/// `t` must point to a live [`Table`] and `x` to `n` readable values.
pub(crate) unsafe extern "C" fn lsim_tab_guard_at(
    t: *const Table,
    axis: i64,
    x: *const f64,
    n: i64,
) -> f64 {
    // SAFETY: as in `lsim_tabn`.
    unsafe { (*t).guard_at(axis as usize, std::slice::from_raw_parts(x, n as usize)) }
}

/// The tables of a compiled model: built interpolants and the pointer
/// array the generated code indexes. After the flat tables come the
/// partial derivatives the model reads (index reduction through tables),
/// each the same interpolant giving that derivative
/// ([`Table::derivative`]).
pub(crate) struct TableStore {
    tables: Vec<Table>,
    ptrs: Vec<*const Table>,
    /// the derivatives' entries: `(table, order)`, in store order after
    /// the flat tables
    derived: Vec<(u32, Vec<u8>)>,
}

// SAFETY: the pointers point into `tables`, owned by the store and never
// mutated or resized after construction; sharing them across threads only
// reads immutable data.
unsafe impl Send for TableStore {}
// SAFETY: as above.
unsafe impl Sync for TableStore {}

impl TableStore {
    /// The interpolants of `data`, then the partial derivatives `derived`
    /// reads. A table read differentiated `r` times (in all) must be
    /// continuously differentiable `r - 1` times (index reduction's
    /// condition, checked here again for data given after preparation).
    pub(crate) fn new(
        data: &[&TableData],
        names: &[&str],
        derived: &[(u32, Vec<u8>)],
    ) -> Result<TableStore, String> {
        let mut tables = Vec::with_capacity(data.len() + derived.len());
        for (d, name) in data.iter().zip(names) {
            tables.push(Table::new(d).map_err(|e| format!("table '{name}': {e}"))?);
        }
        for (k, order) in derived {
            let k = *k;
            let base = tables.get(k as usize).ok_or_else(|| format!("no table {k}"))?;
            let r: u32 = order.iter().map(|&o| u32::from(o)).sum();
            let c = base.continuity();
            if r > c.saturating_add(1) {
                return Err(format!(
                    "table '{}': the model differentiates it {r} times (index reduction), but \
                     these data are continuously differentiable only {c} times",
                    names.get(k as usize).copied().unwrap_or("?")
                ));
            }
            tables.push(base.derivative(order));
        }
        // (the vector is never resized after this, so the pointers stay valid)
        let ptrs = tables.iter().map(|t| t as *const Table).collect();
        Ok(TableStore { tables, ptrs, derived: derived.to_vec() })
    }

    /// The derivatives' entries after the flat tables.
    pub(crate) fn derived(&self) -> &[(u32, Vec<u8>)] {
        &self.derived
    }

    /// The entry of `table`'s partial derivative of `order` (every order 0:
    /// the table itself).
    pub(crate) fn entry(&self, table: u32, order: &[u8]) -> Option<usize> {
        if lsim_ir::expr::is_value(order) {
            return Some(table as usize);
        }
        let n = self.tables.len() - self.derived.len();
        self.derived.iter().position(|(t, o)| *t == table && o == order).map(|i| n + i)
    }

    pub(crate) fn ptrs(&self) -> *const *const Table {
        self.ptrs.as_ptr()
    }

    pub(crate) fn get(&self, k: usize) -> &Table {
        &self.tables[k]
    }

    pub(crate) fn len(&self) -> usize {
        self.tables.len()
    }
}
