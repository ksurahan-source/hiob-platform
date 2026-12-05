use super::*;
#[pyfunction(signature=(client,job_id,*,status,span_id=None,modal_call_id=None,error=None,attributes=None))]
fn update_production_job<'p>(
    client: &Obj<'p>,
    job_id: Option<&str>,
    status: &str,
    span_id: Option<&str>,
    modal_call_id: Option<&str>,
    error: Option<&Obj<'p>>,
    attributes: Option<&Obj<'p>>,
) -> PyResult<Obj<'p>> {
    let d = PyDict::new(client.py());
    let Some(id) = job_id.filter(|s| !s.is_empty()) else {
        return Ok(d.into_any());
    };
    d.set_item("status", status)?;
    d.set_item("updated_at", "now()")?;
    if status == "running" {
        d.set_item("started_at", "now()")?;
    } else if matches!(status, "succeeded" | "failed" | "cancelled" | "skipped") {
        d.set_item("ended_at", "now()")?;
    }
    for (k, v) in [("span_id", span_id), ("modal_call_id", modal_call_id)] {
        if let Some(v) = v {
            d.set_item(k, v)?;
        }
    }
    for (k, v) in [("error", error), ("attributes", attributes)] {
        if let Some(v) = v {
            d.set_item(k, v)?;
        }
    }
    update(client, "production_jobs", id, &d)
}
#[pyfunction(signature=(client,*,run_id,kind,script_candidate_id=None,target=None))]
fn create_production_job<'p>(
    client: &Obj<'p>,
    run_id: &str,
    kind: &str,
    script_candidate_id: Option<&str>,
    target: Option<&Bound<'p, PyDict>>,
) -> PyResult<Obj<'p>> {
    let py = client.py();
    let d = PyDict::new(py);
    d.set_item("run_id", run_id)?;
    d.set_item("kind", kind)?;
    d.set_item("status", "queued")?;
    d.set_item("target", target.cloned().unwrap_or_else(|| PyDict::new(py)))?;
    if let Some(id) = script_candidate_id.filter(|s| !s.is_empty()) {
        d.set_item("script_candidate_id", id)?;
    }
    insert(client, "production_jobs", &d)
}
#[pyfunction(signature=(client,run_id,status="succeeded",**fields))]
fn end_run<'p>(
    client: &Obj<'p>,
    run_id: &str,
    status: &str,
    fields: Option<&Bound<'p, PyDict>>,
) -> PyResult<Obj<'p>> {
    let d = PyDict::new(client.py());
    d.set_item("status", status)?;
    d.set_item("ended_at", "now()")?;
    if let Some(extra) = fields {
        d.update(extra.as_mapping())?;
    }
    update(client, "run", run_id, &d)
}
#[pyfunction(signature=(client,*,run_id,name,kind,service,target_slot_id=None,parent_span_id=None,input_preview=None,attributes=None))]
fn start_span<'p>(
    client: &Obj<'p>,
    run_id: &str,
    name: &str,
    kind: &str,
    service: &str,
    target_slot_id: Option<&str>,
    parent_span_id: Option<&str>,
    input_preview: Option<&str>,
    attributes: Option<&Bound<'p, PyDict>>,
) -> PyResult<Obj<'p>> {
    let py = client.py();
    let d = PyDict::new(py);
    for (k, v) in [
        ("run_id", run_id),
        ("name", name),
        ("kind", kind),
        ("service", service),
    ] {
        d.set_item(k, v)?;
    }
    for (k, v) in [
        ("target_slot_id", target_slot_id),
        ("parent_span_id", parent_span_id),
        ("input_preview", input_preview),
    ] {
        d.set_item(k, v)?;
    }
    d.set_item(
        "attributes",
        attributes.cloned().unwrap_or_else(|| PyDict::new(py)),
    )?;
    insert(client, "span", &d)
}
#[pyfunction(signature=(client,span_id,*,status="ok",output_preview=None,error=None,attributes_patch=None))]
fn end_span<'p>(
    client: &Obj<'p>,
    span_id: &str,
    status: &str,
    output_preview: Option<&str>,
    error: Option<&Obj<'p>>,
    attributes_patch: Option<&Bound<'p, PyDict>>,
) -> PyResult<Obj<'p>> {
    let py = client.py();
    let d = PyDict::new(py);
    d.set_item("status", status)?;
    d.set_item("ended_at", "now()")?;
    if let Some(text) = output_preview {
        d.set_item("output_preview", text)?;
    }
    if let Some(e) = error {
        d.set_item("error", e)?;
    }
    if let Some(patch) = attributes_patch {
        let row = lookup(client, "span", "attributes", span_id)?;
        let existing = row.call_method1("get", ("attributes",))?;
        let attrs = if existing.is_truthy()? {
            py.import("builtins")?
                .call_method1("dict", (existing,))?
                .cast_into::<PyDict>()?
        } else {
            PyDict::new(py)
        };
        attrs.update(patch.as_mapping())?;
        d.set_item("attributes", attrs)?;
    }
    update(client, "span", span_id, &d)
}
#[pyfunction(signature=(client,*,run_id,track,start_ms,end_ms,beat_index=None))]
fn create_slot<'p>(
    client: &Obj<'p>,
    run_id: &str,
    track: &str,
    start_ms: i64,
    end_ms: i64,
    beat_index: Option<i64>,
) -> PyResult<Obj<'p>> {
    let d = PyDict::new(client.py());
    d.set_item("run_id", run_id)?;
    d.set_item("track", track)?;
    d.set_item("start_ms", start_ms)?;
    d.set_item("end_ms", end_ms)?;
    d.set_item("beat_index", beat_index)?;
    insert(client, "slot", &d)
}
#[pyfunction(signature=(client,*,run_id,slot_id,text,produced_by_span=None,sha256=None,role_code=None,category=None,attributes=None))]
fn create_text_artifact<'p>(
    client: &Obj<'p>,
    run_id: &str,
    slot_id: &str,
    text: &str,
    produced_by_span: Option<&str>,
    sha256: Option<&str>,
    role_code: Option<&str>,
    category: Option<&str>,
    attributes: Option<&Bound<'p, PyDict>>,
) -> PyResult<Obj<'p>> {
    use sha2::{Digest, Sha256};
    let py = client.py();
    let sha = sha256
        .map(str::to_string)
        .unwrap_or_else(|| format!("{:x}", Sha256::digest(text.as_bytes())));
    let attrs = attributes
        .map(|v| v.copy())
        .transpose()?
        .unwrap_or_else(|| PyDict::new(py));
    let d = PyDict::new(py);
    for (k, v) in [
        ("run_id", run_id),
        ("slot_id", slot_id),
        ("source", "ai"),
        ("storage", "inline"),
        ("sha256", &sha),
        ("mime", "text/plain"),
        ("text_content", text),
    ] {
        d.set_item(k, v)?;
    }
    d.set_item("produced_by_span", produced_by_span)?;
    d.set_item("version", 1)?;
    d.set_item("bytes", text.len())?;
    d.set_item("preview_text", text.chars().take(200).collect::<String>())?;
    d.set_item(
        "storage_key",
        format!("inline:{}", sha.chars().take(16).collect::<String>()),
    )?;
    for (k, v) in [("role_code", role_code), ("category", category)] {
        if let Some(v) = v.filter(|s| !s.is_empty()) {
            attrs.call_method1("setdefault", (k, v))?;
            d.set_item(k, v)?;
        }
    }
    d.set_item("attributes", attrs)?;
    let write =
        |d: &Bound<'p, PyDict>| data(table(client, "artifact")?.call_method1("insert", (d,))?);
    let rows = match write(&d) {
        Ok(v) => v,
        Err(e) if e.is_instance_of::<PyException>(py) => {
            let old = d.copy()?;
            for k in ["role_code", "category"] {
                if old.contains(k)? {
                    old.del_item(k)?;
                }
            }
            write(&old)?
        }
        Err(e) => return Err(e),
    };
    let art = rows.get_item(0)?;
    let patch = PyDict::new(py);
    patch.set_item("current_artifact_id", art.get_item("id")?)?;
    table(client, "slot")?
        .call_method1("update", (patch,))?
        .call_method1("eq", ("id", slot_id))?
        .call_method0("execute")?;
    Ok(art)
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(update_production_job, m)?)?;
    m.add_function(wrap_pyfunction!(create_production_job, m)?)?;
    m.add_function(wrap_pyfunction!(end_run, m)?)?;
    m.add_function(wrap_pyfunction!(start_span, m)?)?;
    m.add_function(wrap_pyfunction!(end_span, m)?)?;
    m.add_function(wrap_pyfunction!(create_slot, m)?)?;
    m.add_function(wrap_pyfunction!(create_text_artifact, m)?)?;
    Ok(())
}
