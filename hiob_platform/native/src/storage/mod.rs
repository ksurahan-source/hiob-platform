use pyo3::{
    exceptions::{PyException, PyValueError},
    prelude::*,
    types::{PyBytes, PyDict, PySet},
};
use std::collections::HashSet;

mod library;
const BUCKET: &str = "hiob-artifacts";
fn bucket<'p>(client: &Bound<'p, PyAny>) -> PyResult<Bound<'p, PyAny>> {
    client.getattr("storage")?.call_method1(
        "from_",
        (client
            .py()
            .import("hiob_platform.storage")?
            .getattr("BUCKET")?,),
    )
}
fn hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}
#[pyfunction]
fn canonical_brand_slug(py: Python<'_>, name: Option<&str>) -> PyResult<String> {
    let raw = name.unwrap_or("").trim();
    let aliases = py
        .import("hiob_platform.storage")?
        .getattr("BRAND_ALIASES")?;
    if aliases.contains(raw)? {
        return aliases.get_item(raw)?.extract();
    }
    let mut slug = String::new();
    let mut separate = false;
    for ch in raw.to_lowercase().chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() || "._-".contains(ch) {
            if separate {
                slug.push('-');
                separate = false;
            }
            slug.push(ch);
        } else {
            separate = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    Ok(if trimmed.is_empty() { raw } else { trimmed }.into())
}
#[pyfunction]
fn canonicalize_brand_tags(py: Python<'_>, tags: Option<Vec<String>>) -> PyResult<Vec<String>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for tag in tags.unwrap_or_default() {
        let mut next = tag;
        for prefix in ["brand:", "product:"] {
            if let Some(v) = next.strip_prefix(prefix) {
                next = format!("{prefix}{}", canonical_brand_slug(py, Some(v))?);
                break;
            }
        }
        if seen.insert(next.clone()) {
            out.push(next);
        }
    }
    Ok(out)
}
#[pyfunction]
fn _asset_kind(mime: &str) -> &'static str {
    match mime.split_once('/').map(|(k, _)| k) {
        Some("image") => "image",
        Some("video") => "video",
        Some("audio") => "audio",
        Some("text") => "text",
        _ => "template",
    }
}
#[pyfunction]
fn public_url<'p>(client: &Bound<'p, PyAny>, storage_key: &str) -> PyResult<Bound<'p, PyAny>> {
    bucket(client)?.call_method1("get_public_url", (storage_key,))
}
#[pyfunction]
fn resolve_pool_asset_sha256(
    client: &Bound<'_, PyAny>,
    asset: &Bound<'_, PyDict>,
) -> PyResult<String> {
    let py = client.py();
    let attrs = asset
        .get_item("attributes")?
        .filter(|v| !v.is_none())
        .map(|d| d.cast_into::<PyDict>())
        .transpose()?
        .unwrap_or_else(|| PyDict::new(py));
    if let Some(s) = attrs
        .get_item("sha256")?
        .and_then(|a| a.extract::<String>().ok())
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Ok(s);
    }
    let key = asset.call_method1("get", ("storage_key",))?;
    let id = asset.call_method1("get", ("id",))?;
    if !key.is_truthy()? {
        return Err(PyValueError::new_err(format!(
            "asset_pool row {} has no storage_key; cannot compute sha256",
            id.str()?
        )));
    }
    let bytes = bucket(client)?.call_method1("download", (key,))?;
    let sha = hash(bytes.cast::<PyBytes>()?.as_bytes());
    if id.is_truthy()? {
        let merged = attrs.copy()?;
        merged.set_item("sha256", &sha)?;
        let patch = PyDict::new(py);
        patch.set_item("attributes", &merged)?;
        let update = || -> PyResult<()> {
            client
                .call_method1("table", ("asset_pool",))?
                .call_method1("update", (patch,))?
                .call_method1("eq", ("id", id))?
                .call_method0("execute")?;
            Ok(())
        };
        if let Err(e) = update() {
            if !e.is_instance_of::<PyException>(py) {
                return Err(e);
            }
        }
        asset.set_item("attributes", merged)?;
    }
    Ok(sha)
}
#[pyfunction(signature=(client,*,run_id,slot_id,bytes_data,mime,extension,produced_by_span=None,duration_ms=None,width=None,height=None,preview_text=None,attributes=None,set_current=true))]
#[allow(clippy::too_many_arguments)]
fn upload_artifact<'p>(
    client: &Bound<'p, PyAny>,
    run_id: &str,
    slot_id: &str,
    bytes_data: &Bound<'p, PyBytes>,
    mime: &str,
    extension: &str,
    produced_by_span: Option<&str>,
    duration_ms: Option<i64>,
    width: Option<i64>,
    height: Option<i64>,
    preview_text: Option<&str>,
    attributes: Option<&Bound<'p, PyDict>>,
    set_current: bool,
) -> PyResult<Bound<'p, PyAny>> {
    let py = client.py();
    let sha = hash(bytes_data.as_bytes());
    let key = format!("{run_id}/{slot_id}/{}.{extension}", &sha[..16]);
    let opts = PyDict::new(py);
    opts.set_item("content-type", mime)?;
    opts.set_item("upsert", "true")?;
    let upload = PyDict::new(py);
    upload.set_item("file_options", opts)?;
    bucket(client)?.call_method("upload", (&key, bytes_data), Some(&upload))?;
    let order = PyDict::new(py);
    order.set_item("desc", true)?;
    let existing = client
        .call_method1("table", ("artifact",))?
        .call_method1("select", ("version",))?
        .call_method1("eq", ("slot_id", slot_id))?
        .call_method("order", ("version",), Some(&order))?
        .call_method1("limit", (1,))?
        .call_method0("execute")?
        .getattr("data")?;
    let version = if existing.is_truthy()? {
        existing
            .get_item(0)?
            .get_item("version")?
            .extract::<i64>()?
            + 1
    } else {
        1
    };
    let attrs = attributes.cloned().unwrap_or_else(|| PyDict::new(py));
    let data = PyDict::new(py);
    for (name, v) in [
        ("run_id", run_id),
        ("slot_id", slot_id),
        ("source", "ai"),
        ("storage", "supabase"),
        ("storage_key", &key),
        ("sha256", &sha),
        ("mime", mime),
    ] {
        data.set_item(name, v)?;
    }
    for (name, v) in [
        ("duration_ms", duration_ms),
        ("width", width),
        ("height", height),
    ] {
        data.set_item(name, v)?;
    }
    data.set_item("produced_by_span", produced_by_span)?;
    data.set_item("preview_text", preview_text)?;
    data.set_item("version", version)?;
    data.set_item("bytes", bytes_data.as_bytes().len())?;
    data.set_item("attributes", &attrs)?;
    let art = client
        .call_method1("table", ("artifact",))?
        .call_method1("insert", (data,))?
        .call_method0("execute")?
        .getattr("data")?
        .get_item(0)?;
    if set_current {
        let update = PyDict::new(py);
        update.set_item("current_artifact_id", art.get_item("id")?)?;
        client
            .call_method1("table", ("slot",))?
            .call_method1("update", (update,))?
            .call_method1("eq", ("id", slot_id))?
            .call_method0("execute")?;
    }
    let register = PyDict::new(py);
    register.set_item("run_id", run_id)?;
    register.set_item("artifact", &art)?;
    register.set_item("kind", _asset_kind(mime))?;
    register.set_item("preview_text", preview_text)?;
    for (k, default) in [("source", "ai"), ("reuse_scope", "workspace")] {
        register.set_item(k, attrs.call_method1("get", (k, default))?)?;
    }
    for k in ["provider", "provider_model", "title", "license", "tags"] {
        register.set_item(k, attrs.call_method1("get", (k,))?)?;
    }
    register.set_item("attributes", attrs)?;
    py.import("hiob_platform.storage")?.call_method(
        "register_asset_library_item",
        (client,),
        Some(&register),
    )?;
    Ok(art)
}

#[pymodule]
fn storage(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr("__name__", "hiob_platform.storage")?;
    let py = m.py();
    m.add("BUCKET", BUCKET)?;
    m.add("Client", py.import("supabase")?.getattr("Client")?)?;
    let aliases = PyDict::new(py);
    for (k, v) in [
        ("뷰오케이", "viewok"),
        ("히옵 마케팅", "hiob-marketing"),
        ("차트의 품격", "chart-leaders"),
    ] {
        aliases.set_item(k, v)?;
    }
    m.add("BRAND_ALIASES", aliases)?;
    m.add_function(wrap_pyfunction!(canonical_brand_slug, m)?)?;
    m.add_function(wrap_pyfunction!(canonicalize_brand_tags, m)?)?;
    m.add_function(wrap_pyfunction!(_asset_kind, m)?)?;
    m.add_function(wrap_pyfunction!(upload_artifact, m)?)?;
    m.add_function(wrap_pyfunction!(public_url, m)?)?;
    m.add_function(wrap_pyfunction!(resolve_pool_asset_sha256, m)?)?;
    library::register(m)
}
