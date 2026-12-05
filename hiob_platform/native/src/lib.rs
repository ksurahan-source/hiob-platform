use pyo3::{exceptions::PyRuntimeError, prelude::*, types::PyDict};

#[pyfunction]
fn _required(name: &str) -> PyResult<String> {
    std::env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| PyRuntimeError::new_err(format!("{name} is not configured")))
}

#[pyfunction]
fn _required_url() -> PyResult<String> {
    ["SUPABASE_URL", "NEXT_PUBLIC_SUPABASE_URL"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
        .ok_or_else(|| {
            PyRuntimeError::new_err("SUPABASE_URL (or NEXT_PUBLIC_SUPABASE_URL) is not configured")
        })
}

#[pyfunction]
fn get_service_client(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    py.import("hiob_platform.client")?.call_method1(
        "create_client",
        (_required_url()?, _required("SUPABASE_SECRET_KEY")?),
    )
}

#[pymodule]
fn client(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr("__name__", "hiob_platform.client")?;
    let supabase = m.py().import("supabase")?;
    for name in ["Client", "create_client"] {
        m.add(name, supabase.getattr(name)?)?;
    }
    m.add_function(wrap_pyfunction!(_required, m)?)?;
    m.add_function(wrap_pyfunction!(_required_url, m)?)?;
    m.add_function(wrap_pyfunction!(get_service_client, m)?)
}

#[pyfunction]
fn _latest_art_director_output<'p>(
    sb: &Bound<'p, PyAny>,
    run_id: &str,
) -> PyResult<Bound<'p, PyDict>> {
    let py = sb.py();
    let team = sb
        .call_method1("table", ("agent_team",))?
        .call_method1("select", ("id",))?
        .call_method1("eq", ("run_id", run_id))?
        .call_method1("limit", (1,))?
        .call_method0("execute")?
        .getattr("data")?;
    if !team.is_truthy()? {
        return Ok(PyDict::new(py));
    }
    let order = PyDict::new(py);
    order.set_item("desc", true)?;
    let rows = sb
        .call_method1("table", ("agent_call",))?
        .call_method1("select", ("id, output",))?
        .call_method1("eq", ("team_id", team.get_item(0)?.get_item("id")?))?
        .call_method1("eq", ("role_code", "art_director"))?
        .call_method1("eq", ("status", "ok"))?
        .call_method("order", ("step_index",), Some(&order))?
        .call_method1("limit", (1,))?
        .call_method0("execute")?
        .getattr("data")?;
    if !rows.is_truthy()? {
        return Ok(PyDict::new(py));
    }
    let row = rows.get_item(0)?;
    let value = row.call_method1("get", ("output",))?;
    let output = if !value.is_truthy()? {
        PyDict::new(py)
    } else if let Ok(dict) = value.cast::<PyDict>() {
        dict.copy()?
    } else {
        return Ok(PyDict::new(py));
    };
    output.set_item("_call_id", row.call_method1("get", ("id",))?)?;
    Ok(output)
}

#[pymodule]
fn agent_outputs(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr("__name__", "hiob_platform.agent_outputs")?;
    m.add_function(wrap_pyfunction!(_latest_art_director_output, m)?)
}

mod render;

mod notify;
mod schemas;

mod brand;

mod pronunciation;

mod storage;

mod placement;

mod runs;

mod roles;
mod root;
mod team;
