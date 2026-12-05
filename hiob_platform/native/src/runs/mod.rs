use pyo3::{
    exceptions::{PyException, PyRuntimeError},
    prelude::*,
    types::{PyDict, PyFrozenSet},
};
use std::collections::{BTreeMap, BTreeSet};
mod media;
mod writes;
type Obj<'p> = Bound<'p, PyAny>;
const REQUIRED: [&str; 4] = ["visual", "voiceover", "music", "sfx"];
const OPTIONAL: [&str; 2] = ["caption", "title_style"];
const APPROVED: [&str; 3] = ["approved", "queued", "produced"];
pub(crate) fn table<'p>(client: &Obj<'p>, t: &str) -> PyResult<Obj<'p>> {
    client.call_method1("table", (t,))
}
pub(crate) fn data<'p>(q: Obj<'p>) -> PyResult<Obj<'p>> {
    q.call_method0("execute")?.getattr("data")
}
pub(crate) fn first<'p>(rows: Obj<'p>) -> PyResult<Obj<'p>> {
    if rows.is_truthy()? {
        rows.get_item(0)
    } else {
        Ok(PyDict::new(rows.py()).into_any())
    }
}
pub(crate) fn update<'p>(
    c: &Obj<'p>,
    t: &str,
    id: &str,
    values: &Bound<'p, PyDict>,
) -> PyResult<Obj<'p>> {
    first(data(
        table(c, t)?
            .call_method1("update", (values,))?
            .call_method1("eq", ("id", id))?,
    )?)
}
pub(crate) fn insert<'p>(c: &Obj<'p>, t: &str, values: &Bound<'p, PyDict>) -> PyResult<Obj<'p>> {
    data(table(c, t)?.call_method1("insert", (values,))?)?.get_item(0)
}
fn lookup<'p>(c: &Obj<'p>, t: &str, cols: &str, id: &str) -> PyResult<Obj<'p>> {
    first(data(
        table(c, t)?
            .call_method1("select", (cols,))?
            .call_method1("eq", ("id", id))?
            .call_method1("limit", (1,))?,
    )?)
}
#[pyfunction]
fn get_run_script_status(client: &Obj<'_>, run_id: &str) -> PyResult<Option<String>> {
    let val = lookup(client, "run", "id, script_status", run_id)?
        .call_method1("get", ("script_status",))?;
    if val.is_none() {
        Ok(None)
    } else {
        Ok(Some(val.str()?.extract()?))
    }
}
#[pyfunction]
fn set_run_script_status<'p>(
    client: &Obj<'p>,
    run_id: &str,
    script_status: &str,
) -> PyResult<Obj<'p>> {
    let values = PyDict::new(client.py());
    values.set_item("script_status", script_status)?;
    update(client, "run", run_id, &values)
}
#[pyfunction(signature=(client,run_id,*,operation,allowed=None))]
fn assert_run_script_gate(
    client: &Obj<'_>,
    run_id: &str,
    operation: &str,
    allowed: Option<BTreeSet<String>>,
) -> PyResult<String> {
    let allowed = allowed.unwrap_or_else(|| APPROVED.into_iter().map(String::from).collect());
    let status = get_run_script_status(client, run_id)?;
    if let Some(s) = status.as_ref().filter(|s| allowed.contains(*s)) {
        return Ok(s.clone());
    }
    Err(PyRuntimeError::new_err(format!(
        "{operation} blocked until script approval (run.script_status={}, allowed={})",
        status
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("null"),
        allowed.into_iter().collect::<Vec<_>>().join(", ")
    )))
}
#[pyfunction(signature=(env,key))]
fn _env_flag(py: Python<'_>, env: Option<&Obj<'_>>, key: &str) -> PyResult<String> {
    let env = match env {
        Some(d) => d.clone(),
        None => py.import("os")?.getattr("environ")?,
    };
    let val = env.call_method1("get", (key,))?;
    if val.is_truthy()? {
        Ok(val.str()?.to_str()?.trim().to_lowercase())
    } else {
        Ok(String::new())
    }
}
#[pyfunction(signature=(env=None))]
fn is_editor_gate_enabled(py: Python<'_>, env: Option<&Obj<'_>>) -> PyResult<bool> {
    Ok(!matches!(
        _env_flag(py, env, "HIOB_EDITOR_GATE")?.as_str(),
        "0" | "false" | "no" | "off"
    ))
}
#[pyfunction(signature=(env=None))]
fn is_editor_gate_legacy_allow(py: Python<'_>, env: Option<&Obj<'_>>) -> PyResult<bool> {
    Ok(matches!(
        _env_flag(py, env, "HIOB_EDITOR_GATE_LEGACY_ALLOW")?.as_str(),
        "1" | "true" | "yes" | "on"
    ))
}
#[pyfunction(signature=(client,run_id,*,operation="compose",env=None))]
fn assert_editor_approved(
    client: &Obj<'_>,
    run_id: &str,
    operation: &str,
    env: Option<&Obj<'_>>,
) -> PyResult<String> {
    let py = client.py();
    if !is_editor_gate_enabled(py, env)? {
        return Ok("bypassed".into());
    }
    let row = lookup(client, "run", "id, attributes", run_id)?;
    if let Ok(attrs) = row
        .call_method1("get", ("attributes",))?
        .cast_into::<PyDict>()
    {
        let stamp = attrs.call_method1("get", ("editor_approved_at",))?;
        if stamp.is_truthy()? {
            return stamp.str()?.extract();
        }
    }
    if is_editor_gate_legacy_allow(py, env)? {
        return Ok("legacy".into());
    }
    Err(PyRuntimeError::new_err(format!(
        "{operation} blocked: editor approval required (EDITOR_APPROVAL_REQUIRED)"
    )))
}
#[pyfunction]
fn render_job_patch_after_compose<'p>(result: &Obj<'p>) -> PyResult<Bound<'p, PyDict>> {
    let py = result.py();
    let empty = PyDict::new(py);
    let d = if result.is_truthy()? {
        result
    } else {
        empty.as_any()
    };
    let mut url = d.call_method1("get", ("output_url",))?;
    if !url.is_truthy()? {
        url = d.call_method1("get", ("mp4_url",))?;
    }
    let url = if url.is_truthy()? {
        url.str()?.to_str()?.trim().to_string()
    } else {
        String::new()
    };
    let patch = PyDict::new(py);
    if url.is_empty() {
        patch.set_item("status", "processing")?;
        patch.set_item("output_url", py.None())?;
        let meta = PyDict::new(py);
        meta.set_item("awaiting_output_url", true)?;
        for k in ["snapshot_id", "render_dispatched"] {
            meta.set_item(k, d.call_method1("get", (k,))?)?;
        }
        patch.set_item("metadata", meta)?;
    } else {
        patch.set_item("status", "done")?;
        patch.set_item("output_url", url)?;
        patch.set_item("completed_at", "now()")?;
    }
    let duration = d.call_method1("get", ("duration_s",))?;
    if !duration.is_none() {
        patch.set_item("duration_s", duration)?;
    }
    Ok(patch)
}
#[pyfunction]
fn mark_preview_produced<'p>(client: &Obj<'p>, run_id: &str) -> PyResult<Obj<'p>> {
    set_run_script_status(client, run_id, "produced")
}
#[pyfunction]
fn set_run_attr(client: &Obj<'_>, run_id: &str, key: &str, value: &Obj<'_>) -> PyResult<()> {
    let args = PyDict::new(client.py());
    args.set_item("p_run_id", run_id)?;
    args.set_item("p_key", key)?;
    args.set_item("p_value", value)?;
    client
        .call_method1("rpc", ("set_run_attr", args))?
        .call_method0("execute")?;
    Ok(())
}
#[pyfunction(signature=(client,run_id,*,reason))]
fn mark_run_media_failed<'p>(client: &Obj<'p>, run_id: &str, reason: &str) -> PyResult<Obj<'p>> {
    let py = client.py();
    let fields = PyDict::new(py);
    fields.set_item("status", "failed")?;
    fields.set_item("script_status", "failed")?;
    fields.set_item("ended_at", "now()")?;
    let row = update(client, "run", run_id, &fields)?;
    let patch = PyDict::new(py);
    patch.set_item(
        "produce_error",
        reason.chars().take(500).collect::<String>(),
    )?;
    patch.set_item("fail_loud", true)?;
    patch.set_item("fail_stage", "media_jobs")?;
    for (k, v) in patch.iter() {
        set_run_attr(client, run_id, &k.extract::<String>()?, &v)?;
    }
    let result = if row.is_truthy()? {
        row.cast::<PyDict>()?.copy()?
    } else {
        fields.del_item("ended_at")?;
        fields
    };
    let attrs = result
        .call_method1("get", ("attributes",))?
        .cast_into::<PyDict>()
        .map(|d| d.copy())
        .unwrap_or_else(|_| Ok(PyDict::new(py)))?;
    attrs.update(patch.as_mapping())?;
    result.set_item("attributes", attrs)?;
    Ok(result.into_any())
}
#[pyfunction]
fn maybe_mark_run_produced<'p>(client: &Obj<'p>, run_id: &str) -> PyResult<Obj<'p>> {
    let py = client.py();
    let kinds: Vec<_> = REQUIRED.into_iter().chain(OPTIONAL).collect();
    let order = PyDict::new(py);
    order.set_item("desc", true)?;
    let rows = data(
        table(client, "production_jobs")?
            .call_method1(
                "select",
                ("id, kind, status, attributes, queued_at, created_at",),
            )?
            .call_method1("eq", ("run_id", run_id))?
            .call_method1("in_", ("kind", &kinds))?
            .call_method("order", ("queued_at",), Some(&order))?
            .call_method("order", ("created_at",), Some(&order))?,
    )?;
    let empty = PyDict::new(py).into_any();
    if !rows.is_truthy()? {
        return Ok(empty);
    }
    let mut latest = BTreeMap::new();
    for row in rows.try_iter()? {
        let row = row?;
        if let Ok(kind) = row.call_method1("get", ("kind",))?.extract::<String>() {
            if kinds.contains(&kind.as_str()) {
                latest.entry(kind).or_insert(row);
            }
        }
    }
    if !REQUIRED.iter().all(|k| latest.contains_key(*k)) {
        return Ok(empty);
    }
    let mut failed = Vec::new();
    let mut clean = true;
    for (k, row) in latest {
        let status = row.call_method1("get", ("status",))?;
        if status.eq("queued")? || status.eq("running")? {
            return Ok(empty);
        }
        if REQUIRED.contains(&k.as_str()) {
            if status.eq("failed")? {
                failed.push(k);
            }
            clean &= media::media_job_row_is_clean_success(&row)?;
        }
    }
    let m = py.import("hiob_platform.runs")?;
    if !failed.is_empty() {
        let kw = PyDict::new(py);
        kw.set_item(
            "reason",
            format!("required media jobs failed: {}", failed.join(",")),
        )?;
        m.call_method("mark_run_media_failed", (client, run_id), Some(&kw))
    } else if clean {
        m.call_method1("mark_preview_produced", (client, run_id))
    } else {
        Ok(empty)
    }
}
#[pymodule]
fn runs(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr("__name__", "hiob_platform.runs")?;
    let py = m.py();
    m.add("Client", py.import("supabase")?.getattr("Client")?)?;
    for (name, values) in [
        ("APPROVED_SCRIPT_STATUSES", APPROVED.to_vec()),
        ("REQUIRED_PRODUCTION_WORK_KINDS", REQUIRED.to_vec()),
        ("OPTIONAL_PRODUCTION_WORK_KINDS", OPTIONAL.to_vec()),
        (
            "PRODUCTION_WORK_KINDS",
            REQUIRED.into_iter().chain(OPTIONAL).collect(),
        ),
        ("_GATE_OFF", vec!["0", "false", "no", "off"]),
        ("_LEGACY_ON", vec!["1", "true", "yes", "on"]),
    ] {
        m.add(name, PyFrozenSet::new(py, values)?)?;
    }
    m.add("_DATABASE_NOW", "now()")?;
    m.add_function(wrap_pyfunction!(get_run_script_status, m)?)?;
    m.add_function(wrap_pyfunction!(set_run_script_status, m)?)?;
    m.add_function(wrap_pyfunction!(assert_run_script_gate, m)?)?;
    m.add_function(wrap_pyfunction!(_env_flag, m)?)?;
    m.add_function(wrap_pyfunction!(is_editor_gate_enabled, m)?)?;
    m.add_function(wrap_pyfunction!(is_editor_gate_legacy_allow, m)?)?;
    m.add_function(wrap_pyfunction!(assert_editor_approved, m)?)?;
    m.add_function(wrap_pyfunction!(render_job_patch_after_compose, m)?)?;
    m.add_function(wrap_pyfunction!(mark_preview_produced, m)?)?;
    m.add_function(wrap_pyfunction!(set_run_attr, m)?)?;
    m.add_function(wrap_pyfunction!(mark_run_media_failed, m)?)?;
    m.add_function(wrap_pyfunction!(maybe_mark_run_produced, m)?)?;
    media::register(m)?;
    writes::register(m)
}
