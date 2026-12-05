use super::*;

#[pyfunction]
fn _tag_value(tags: Vec<String>, prefix: &str) -> Option<String> {
    tags.iter()
        .find(|t| t.starts_with(prefix))
        .and_then(|t| t.split_once(':'))
        .map(|(_, v)| v.into())
}

#[pyfunction(signature=(*,kind,source,tags,attributes,reuse_scope))]
fn _generated_reuse_policy<'p>(
    kind: &str,
    source: &str,
    mut tags: Vec<String>,
    attributes: &Bound<'p, PyDict>,
    reuse_scope: &str,
) -> PyResult<(Vec<String>, Bound<'p, PyDict>, String)> {
    let source = if source.is_empty() {
        attributes
            .get_item("source")?
            .and_then(|v| v.extract().ok())
            .unwrap_or_default()
    } else {
        source.to_string()
    };
    let generated = matches!(kind, "image" | "video")
        && (matches!(
            source.trim().to_lowercase().as_str(),
            "ai" | "generated" | "synthetic"
        ) || attributes
            .call_method1("get", ("generated",))?
            .is_truthy()?
            || tags
                .iter()
                .any(|t| t == "source:ai" || t == "generated:true"));
    if !generated {
        return Ok((tags, attributes.clone(), reuse_scope.into()));
    }
    tags.retain(|t| t != "scope:global");
    if !attributes
        .call_method1("get", ("image_reuse_policy",))?
        .is_truthy()?
    {
        attributes.set_item("image_reuse_policy", "no_global_reuse")?;
    }
    if attributes.call_method1("get", ("scope",))?.eq("global")? {
        attributes.set_item("scope", "project")?;
    }
    Ok((
        tags,
        attributes.clone(),
        if reuse_scope == "public" {
            "project"
        } else {
            reuse_scope
        }
        .into(),
    ))
}

#[pyfunction(signature=(*,role,kind,bytes_size,duration_ms=None,sha256=None,sibling_asset_sha256s=None))]
fn validate_brand_asset<'p>(
    py: Python<'p>,
    role: Option<&str>,
    kind: Option<&str>,
    bytes_size: Option<i64>,
    duration_ms: Option<i64>,
    sha256: Option<&str>,
    sibling_asset_sha256s: Option<&Bound<'p, PyAny>>,
) -> PyResult<Bound<'p, PyDict>> {
    let mut issue = None;
    if kind == Some("video") {
        if let Some(bytes) = bytes_size.filter(|n| *n < 50_000) {
            issue=Some(("placeholder_video",format!("video is only {bytes} bytes — a near-black/empty placeholder, not real footage")));
        } else if let Some(ms) = duration_ms.filter(|n| *n < 500) {
            issue = Some((
                "placeholder_video",
                format!("video is only {ms}ms — too short to be real footage"),
            ));
        }
    }
    if issue.is_none() && role.unwrap_or("").to_lowercase().replace('_', "-") == "social-proof" {
        if let (Some(sha), Some(siblings)) =
            (sha256.filter(|s| !s.is_empty()), sibling_asset_sha256s)
        {
            if siblings.contains(sha)? {
                issue=Some(("proof_is_brand_asset","social proof is byte-identical to an existing brand logo/product asset — not a real review/testimonial".into()));
            }
        }
    }
    let verdict = PyDict::new(py);
    verdict.set_item("ok", issue.is_none())?;
    let (code, reason) = issue.unzip();
    verdict.set_item("code", code)?;
    verdict.set_item("reason", reason)?;
    Ok(verdict)
}

#[pyfunction]
fn _brand_sibling_sha256s<'p>(
    client: &Bound<'p, PyAny>,
    brand: Option<&str>,
) -> PyResult<Bound<'p, PySet>> {
    let py = client.py();
    let out = PySet::empty(py)?;
    let Some(brand) = brand.filter(|s| !s.is_empty()) else {
        return Ok(out);
    };
    let read = || {
        client
            .call_method1("table", ("asset_library_item",))?
            .call_method1("select", ("sha256, tags",))?
            .call_method1("contains", ("tags", vec![format!("brand:{brand}")]))?
            .call_method0("execute")?
            .getattr("data")
    };
    let rows = match read() {
        Ok(rows) => rows,
        Err(e) if e.is_instance_of::<PyException>(py) => return Ok(out),
        Err(e) => return Err(e),
    };
    if rows.is_truthy()? {
        for row in rows.try_iter()? {
            let row = row?;
            let sha = row.call_method1("get", ("sha256",))?;
            let tags = row.call_method1("get", ("tags",))?;
            if sha.is_truthy()?
                && tags.is_truthy()?
                && (tags.contains("role:logo")? || tags.contains("role:product")?)
            {
                out.add(sha)?;
            }
        }
    }
    Ok(out)
}
#[pyfunction]
fn _apply_asset_validation(
    client: &Bound<'_, PyAny>,
    artifact: &Bound<'_, PyDict>,
    kind: &str,
    role_code: Option<&str>,
    tags: Vec<String>,
    attributes: &Bound<'_, PyDict>,
) -> PyResult<()> {
    let module = client.py().import("hiob_platform.storage")?;
    let role = role_code
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| _tag_value(tags.clone(), "role:"));
    let py = client.py();
    let options = PyDict::new(py);
    options.set_item("role", role.as_deref())?;
    options.set_item("kind", kind)?;
    for (dst, src) in [
        ("bytes_size", "bytes"),
        ("duration_ms", "duration_ms"),
        ("sha256", "sha256"),
    ] {
        options.set_item(dst, artifact.call_method1("get", (src,))?)?;
    }
    if role
        .as_deref()
        .unwrap_or("")
        .to_lowercase()
        .replace('_', "-")
        == "social-proof"
    {
        options.set_item(
            "sibling_asset_sha256s",
            module.call_method1(
                "_brand_sibling_sha256s",
                (client, _tag_value(tags, "brand:")),
            )?,
        )?;
    }
    let check = module.call_method("validate_brand_asset", (), Some(&options))?;
    if !check.get_item("ok")?.is_truthy()? {
        attributes.set_item("needs_human", true)?;
        attributes.set_item("needs_human_code", check.get_item("code")?)?;
        attributes.set_item("needs_human_reason", check.get_item("reason")?)?;
    }
    Ok(())
}
#[pyfunction(signature=(*,run_id,artifact,kind,source,provider,provider_model,title,preview_text,license,reuse_scope,tags,attributes,category,role_code))]
#[allow(clippy::too_many_arguments)]
fn _asset_library_payload<'p>(
    run_id: Option<&str>,
    artifact: &Bound<'p, PyDict>,
    kind: &str,
    source: &str,
    provider: Option<&str>,
    provider_model: Option<&str>,
    title: Option<&str>,
    preview_text: Option<&str>,
    license: Option<&str>,
    reuse_scope: &str,
    tags: Vec<String>,
    attributes: &Bound<'p, PyDict>,
    category: Option<&str>,
    role_code: Option<&str>,
) -> PyResult<Bound<'p, PyDict>> {
    let payload = PyDict::new(artifact.py());
    for (k, v) in [
        ("run_id", run_id),
        ("provider", provider),
        ("provider_model", provider_model),
        ("title", title),
        ("license", license),
    ] {
        payload.set_item(k, v)?;
    }
    for (k, v) in [
        ("kind", kind),
        ("source", source),
        ("reuse_scope", reuse_scope),
    ] {
        payload.set_item(k, v)?;
    }
    for k in ["storage_key", "sha256", "mime"] {
        payload.set_item(k, artifact.as_any().get_item(k)?)?;
    }
    for k in ["bytes", "duration_ms", "width", "height", "thumbnail_key"] {
        payload.set_item(k, artifact.call_method1("get", (k,))?)?;
    }
    payload.set_item("artifact_id", artifact.call_method1("get", ("id",))?)?;
    payload.set_item(
        "storage",
        artifact.call_method1("get", ("storage", "supabase"))?,
    )?;
    payload.set_item("attributes", attributes)?;
    payload.set_item("tags", tags)?;
    if let Some(text) = preview_text.filter(|s| !s.is_empty()) {
        payload.set_item("preview_text", text)?;
    } else {
        payload.set_item(
            "preview_text",
            artifact.call_method1("get", ("preview_text",))?,
        )?;
    }
    for (k, v) in [("category", category), ("role_code", role_code)] {
        if let Some(v) = v {
            payload.set_item(k, v)?;
        }
    }
    Ok(payload)
}

#[pyfunction(signature=(client,*,run_id,artifact,kind,source="ai",provider=None,provider_model=None,title=None,preview_text=None,license=None,reuse_scope="workspace",tags=None,attributes=None,category=None,role_code=None))]
#[allow(clippy::too_many_arguments)]
fn register_asset_library_item<'p>(
    client: &Bound<'p, PyAny>,
    run_id: Option<&str>,
    artifact: &Bound<'p, PyDict>,
    kind: &str,
    source: &str,
    provider: Option<&str>,
    provider_model: Option<&str>,
    title: Option<&str>,
    preview_text: Option<&str>,
    license: Option<&str>,
    reuse_scope: &str,
    tags: Option<Vec<String>>,
    attributes: Option<&Bound<'p, PyDict>>,
    category: Option<&str>,
    role_code: Option<&str>,
) -> PyResult<Bound<'p, PyAny>> {
    let py = client.py();
    let tags = canonicalize_brand_tags(py, tags)?;
    let attrs = attributes
        .map(|a| a.copy())
        .transpose()?
        .unwrap_or_else(|| PyDict::new(py));
    let (tags, attrs, scope) = _generated_reuse_policy(kind, source, tags, &attrs, reuse_scope)?;
    _apply_asset_validation(client, artifact, kind, role_code, tags.clone(), &attrs)?;
    let payload = _asset_library_payload(
        run_id,
        artifact,
        kind,
        source,
        provider,
        provider_model,
        title,
        preview_text,
        license,
        &scope,
        tags,
        &attrs,
        category,
        role_code,
    )?;
    let opts = PyDict::new(py);
    opts.set_item("on_conflict", "storage,storage_key")?;
    let upsert = || -> PyResult<Bound<'p, PyAny>> {
        let rows = client
            .call_method1("table", ("asset_library_item",))?
            .call_method("upsert", (payload,), Some(&opts))?
            .call_method0("execute")?
            .getattr("data")?;
        if rows.is_truthy()? {
            rows.get_item(0)
        } else {
            Ok(py.None().into_bound(py))
        }
    };
    match upsert() {
        Err(e) if e.is_instance_of::<PyException>(py) => Ok(py.None().into_bound(py)),
        other => other,
    }
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("_PLACEHOLDER_VIDEO_MIN_MS", 500)?;
    m.add("_PLACEHOLDER_VIDEO_MIN_BYTES", 50_000)?;
    m.add_function(wrap_pyfunction!(_generated_reuse_policy, m)?)?;
    m.add_function(wrap_pyfunction!(_tag_value, m)?)?;
    m.add_function(wrap_pyfunction!(_apply_asset_validation, m)?)?;
    m.add_function(wrap_pyfunction!(_asset_library_payload, m)?)?;
    m.add_function(wrap_pyfunction!(register_asset_library_item, m)?)?;
    m.add_function(wrap_pyfunction!(validate_brand_asset, m)?)?;
    m.add_function(wrap_pyfunction!(_brand_sibling_sha256s, m)?)
}
