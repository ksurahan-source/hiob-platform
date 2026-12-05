use pyo3::{
    prelude::*,
    types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple},
};
type Obj<'p> = Bound<'p, PyAny>;
fn get<'p>(d: &Bound<'p, PyDict>, k: &str) -> PyResult<Obj<'p>> {
    d.call_method1("get", (k,))
}
fn many(d: &Bound<'_, PyDict>, keys: &[&str]) -> PyResult<bool> {
    for k in keys {
        if d.contains(*k)? {
            return Ok(true);
        }
    }
    Ok(false)
}
fn seq(v: &Obj<'_>) -> bool {
    v.is_instance_of::<PyList>() || v.is_instance_of::<PyTuple>()
}
fn nonblank(v: &Obj<'_>) -> bool {
    v.cast::<PyString>()
        .ok()
        .and_then(|s| s.to_str().ok())
        .is_some_and(|s| !s.trim().is_empty())
}
#[pyfunction]
fn _as_nonneg_int(value: &Obj<'_>) -> PyResult<i128> {
    let py = value.py();
    if !value.is_truthy()? {
        return Ok(0);
    }
    match py.import("builtins")?.call_method1("int", (value,)) {
        Ok(n) => Ok(n
            .extract::<i128>()
            .unwrap_or_else(|_| {
                if n.lt(0).unwrap_or(false) {
                    0
                } else {
                    i128::MAX
                }
            })
            .max(0)),
        Err(e)
            if e.is_instance_of::<pyo3::exceptions::PyValueError>(py)
                || e.is_instance_of::<pyo3::exceptions::PyTypeError>(py) =>
        {
            Ok(0)
        }
        Err(e) => Err(e),
    }
}
#[pyfunction]
fn _is_skip_reason_soft_fail(skipped: &Obj<'_>) -> PyResult<bool> {
    Ok(skipped.is_instance_of::<PyBool>() && skipped.is_truthy()? || nonblank(skipped))
}
#[pyfunction]
fn is_visual_worker_success(out: &Obj<'_>) -> PyResult<bool> {
    let Ok(d) = out.cast::<PyDict>() else {
        return Ok(false);
    };
    Ok(!get(d, "error")?.is_truthy()?
        && (!many(d, &["visuals", "reused"])?
            || _as_nonneg_int(&get(d, "visuals")?)? > 0
            || _as_nonneg_int(&get(d, "reused")?)? > 0))
}
#[pyfunction]
fn _first_work_count<'p>(out: &Bound<'p, PyDict>) -> PyResult<Obj<'p>> {
    for k in ["created", "voiceovers", "visuals"] {
        let v = get(out, k)?;
        if !v.is_none() {
            return Ok(v);
        }
    }
    Ok(0_i64.into_pyobject(out.py())?.into_any())
}
#[pyfunction]
fn _failed_batch_without_output(out: &Bound<'_, PyDict>) -> PyResult<bool> {
    let failed = get(out, "failed")?;
    Ok(failed.is_instance_of::<PyList>()
        && failed.is_truthy()?
        && _as_nonneg_int(&_first_work_count(out)?)? == 0)
}
#[pyfunction]
fn _visual_result_is_success(out: &Bound<'_, PyDict>) -> PyResult<bool> {
    Ok(!many(out, &["visuals", "reused"])? || is_visual_worker_success(out.as_any())?)
}
#[pyfunction]
fn _voice_result_is_success(out: &Bound<'_, PyDict>) -> PyResult<bool> {
    let skipped = get(out, "skipped")?;
    let batch = many(out, &["voiceovers", "failed"])?
        || seq(&skipped)
        || skipped.is_instance_of::<PyInt>()
        || skipped.is_instance_of::<PyFloat>();
    Ok(!batch
        || _as_nonneg_int(&get(out, "voiceovers")?)? > 0
        || if seq(&skipped) {
            skipped.len()? > 0
        } else {
            _as_nonneg_int(&skipped)? > 0
        })
}
#[pyfunction]
fn _sfx_result_is_success(out: &Bound<'_, PyDict>) -> PyResult<bool> {
    if !many(out, &["created", "failed", "skipped", "details"])?
        || _as_nonneg_int(&get(out, "created")?)? > 0
    {
        return Ok(true);
    }
    let failed = get(out, "failed")?;
    if failed.is_instance_of::<PyList>() && failed.is_truthy()? {
        return Ok(false);
    }
    let skipped = get(out, "skipped")?;
    Ok(seq(&skipped) && skipped.is_truthy()?)
}
#[pyfunction]
fn _music_result_is_success(out: &Bound<'_, PyDict>) -> PyResult<bool> {
    let ok = get(out, "ok")?;
    Ok(get(out, "music")?.eq("already_present")?
        || get(out, "artifact_id")?.is_truthy()?
        || ok.is_instance_of::<PyBool>() && ok.is_truthy()?
        || !many(
            out,
            &["skipped", "skip_reason", "status", "error", "created"],
        )?)
}
#[pyfunction]
fn _media_worker_has_failure(out: &Obj<'_>) -> PyResult<bool> {
    let Ok(d) = out.cast::<PyDict>() else {
        return Ok(true);
    };
    let status = get(d, "status")?;
    Ok(get(d, "error")?.is_truthy()?
        || nonblank(&get(d, "skip_reason")?)
        || status.eq("empty_pool")?
        || status.eq("no_candidates")?
        || _is_skip_reason_soft_fail(&get(d, "skipped")?)?
        || _failed_batch_without_output(d)?)
}
#[pyfunction]
fn _media_result_kind(out: &Bound<'_, PyDict>, kind: &str) -> PyResult<&'static str> {
    let kind = kind.to_lowercase();
    Ok(if kind == "visual" || many(out, &["visuals", "reused"])? {
        "visual"
    } else if kind == "voiceover" || out.contains("voiceovers")? {
        "voiceover"
    } else if kind == "sfx" || out.contains("created")? && many(out, &["failed", "details"])? {
        "sfx"
    } else if kind == "music" {
        "music"
    } else {
        ""
    })
}
#[pyfunction]
fn _typed_media_result_is_success(out: &Bound<'_, PyDict>, kind: &str) -> PyResult<bool> {
    match kind {
        "visual" => _visual_result_is_success(out),
        "voiceover" => _voice_result_is_success(out),
        "sfx" => _sfx_result_is_success(out),
        "music" => _music_result_is_success(out),
        _ => Ok(true),
    }
}
#[pyfunction(signature=(out,*,kind=""))]
fn media_worker_result_is_success(out: &Obj<'_>, kind: &str) -> PyResult<bool> {
    if _media_worker_has_failure(out)? {
        return Ok(false);
    }
    let d = out.cast::<PyDict>()?;
    _typed_media_result_is_success(d, _media_result_kind(d, kind)?)
}
#[pyfunction]
pub(super) fn media_job_row_is_clean_success(row: &Obj<'_>) -> PyResult<bool> {
    if !row.is_truthy()? || !row.call_method1("get", ("status",))?.eq("succeeded")? {
        return Ok(false);
    }
    let attrs = row.call_method1("get", ("attributes",))?;
    let attrs = attrs
        .cast_into::<PyDict>()
        .unwrap_or_else(|_| PyDict::new(row.py()));
    let kind = row
        .call_method1("get", ("kind",))?
        .extract::<String>()
        .unwrap_or_default();
    media_worker_result_is_success(attrs.as_any(), &kind)
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_as_nonneg_int, m)?)?;
    m.add_function(wrap_pyfunction!(_is_skip_reason_soft_fail, m)?)?;
    m.add_function(wrap_pyfunction!(is_visual_worker_success, m)?)?;
    m.add_function(wrap_pyfunction!(_first_work_count, m)?)?;
    m.add_function(wrap_pyfunction!(_failed_batch_without_output, m)?)?;
    m.add_function(wrap_pyfunction!(_visual_result_is_success, m)?)?;
    m.add_function(wrap_pyfunction!(_voice_result_is_success, m)?)?;
    m.add_function(wrap_pyfunction!(_sfx_result_is_success, m)?)?;
    m.add_function(wrap_pyfunction!(_music_result_is_success, m)?)?;
    m.add_function(wrap_pyfunction!(_media_worker_has_failure, m)?)?;
    m.add_function(wrap_pyfunction!(_media_result_kind, m)?)?;
    m.add_function(wrap_pyfunction!(_typed_media_result_is_success, m)?)?;
    m.add_function(wrap_pyfunction!(media_worker_result_is_success, m)?)?;
    m.add_function(wrap_pyfunction!(media_job_row_is_clean_success, m)?)?;
    Ok(())
}
