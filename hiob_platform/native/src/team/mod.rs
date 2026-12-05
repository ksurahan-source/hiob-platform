use crate::runs::{data, first, insert, table, update};
use pyo3::{prelude::*, types::PyDict};
type Obj<'p> = Bound<'p, PyAny>;
macro_rules! fields {($py:expr; $($key:literal => $value:expr),+ $(,)?) => {{
    let fields=PyDict::new($py);
    $(fields.set_item($key,$value)?;)+
    fields
}};}
mod binding;
mod coverage;
mod records;
mod timeline;
#[pymodule]
fn _team_records(m: &Bound<'_, PyModule>) -> PyResult<()> {
    records::register(m)?;
    timeline::register(m)?;
    coverage::register(m)?;
    binding::register(m)
}
