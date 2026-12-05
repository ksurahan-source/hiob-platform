use crate::runs::{data, first, insert, table, update};
use pyo3::{prelude::*, types::PyDict};
type Obj<'p> = Bound<'p, PyAny>;
macro_rules! fields {($py:expr; $($key:literal => $value:expr),+ $(,)?) => {{
    let fields=PyDict::new($py);
    $(fields.set_item($key,$value)?;)+
    fields
}};}
mod alignment;
mod binding;
mod config;
mod coverage;
mod music;
mod records;
mod repack;
mod repack_io;
mod scenes;
mod subshots;
mod timeline;
#[pymodule]
fn team(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr("__name__", "hiob_platform.team")?;
    records::register(m)?;
    timeline::register(m)?;
    coverage::register(m)?;
    binding::register(m)?;
    repack::register(m)?;
    repack_io::register(m)?;
    alignment::register(m)?;
    music::register(m)?;
    scenes::register(m)?;
    config::register(m)?;
    subshots::register(m)
}
