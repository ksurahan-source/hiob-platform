use super::*;
fn table<'p>(c: &Obj<'p>, name: &str) -> PyResult<Obj<'p>> {
    c.call_method1("table", (name,))
}
fn rows<'p>(q: Obj<'p>) -> PyResult<Obj<'p>> {
    q.call_method0("execute")?.getattr("data")
}
fn insert<'p>(c: &Obj<'p>, name: &str, d: &Bound<'p, PyDict>) -> PyResult<Obj<'p>> {
    rows(table(c, name)?.call_method1("insert", (d,))?)
}
#[pyfunction]
fn _ensure_meta_slot<'p>(client: &Obj<'p>, run_id: &str, role_code: &str) -> PyResult<Obj<'p>> {
    let py = client.py();
    let attrs = fields!(py;"kind"=>"role_meta","role_code"=>role_code);
    let read = || {
        rows(
            table(client, "slot")?
                .call_method1("select", ("id",))?
                .call_method1("eq", ("run_id", run_id))?
                .call_method1("eq", ("track", "effect"))?
                .call_method1("contains", ("attributes", &attrs))?
                .call_method1("limit", (1,))?,
        )
    };
    if let Some(data) = recover(py, read())? {
        if data.is_truthy()? {
            return data.get_item(0)?.get_item("id");
        }
    }
    let d = fields!(py;"run_id"=>run_id,"track"=>"effect","beat_index"=>py.None(),"start_ms"=>0,"end_ms"=>1,"attributes"=>attrs);
    let provision = || -> PyResult<Obj<'p>> {
        let data = insert(client, "slot", &d)?;
        if data.is_truthy()? {
            data.get_item(0)?.get_item("id")
        } else {
            Ok(py.None().into_bound(py))
        }
    };
    Ok(recover(py, provision())?.unwrap_or_else(|| py.None().into_bound(py)))
}
#[pyfunction(signature=(client,artifact,*,role_code,category,attrs))]
fn _backfill_role_category<'p>(
    client: &Obj<'p>,
    artifact: &Bound<'p, PyDict>,
    role_code: &str,
    category: &str,
    attrs: &Bound<'p, PyDict>,
) -> PyResult<Obj<'p>> {
    let py = client.py();
    let existing = artifact.call_method1("get", ("attributes",))?;
    let merged = if existing.is_truthy()? {
        existing.cast::<PyDict>()?.copy()?
    } else {
        PyDict::new(py)
    };
    merged.update(attrs.as_mapping())?;
    let d = fields!(py;"attributes"=>&merged);
    for (k, v) in [("role_code", role_code), ("category", category)] {
        if !artifact.call_method1("get", (k,))?.is_truthy()? {
            d.set_item(k, v)?;
        }
    }
    if d.len() == 1 && (merged.eq(&existing)? || !existing.is_truthy()? && merged.is_empty()) {
        return Ok(artifact.clone().into_any());
    }
    let update = |d: &Bound<'p, PyDict>| {
        rows(
            table(client, "artifact")?
                .call_method1("update", (d,))?
                .call_method1("eq", ("id", artifact.as_any().get_item("id")?))?,
        )
    };
    match recover(py, update(&d))? {
        Some(rows) if rows.is_truthy()? => return rows.get_item(0),
        None => {
            recover(py, update(&fields!(py;"attributes"=>&merged)))?;
        }
        _ => (),
    }
    let result = artifact.copy()?;
    result.update(d.as_mapping())?;
    Ok(result.into_any())
}

#[pyfunction(signature=(client,*,run_id,role_code,payload,attrs))]
fn _insert_artifact_resilient<'p>(
    client: &Obj<'p>,
    run_id: &str,
    role_code: &str,
    payload: &Bound<'p, PyDict>,
    attrs: &Bound<'p, PyDict>,
) -> PyResult<Obj<'p>> {
    let py = client.py();
    let make_slot = || modref(py)?.call_method1("_ensure_meta_slot", (client, run_id, role_code));
    let attempt = |d: &Bound<'p, PyDict>| insert(client, "artifact", d)?.get_item(0);
    let first = payload.copy()?;
    first.set_item("slot_id", py.None())?;
    let mut message = match attempt(&first) {
        Ok(row) => return Ok(row),
        Err(e) if e.is_instance_of::<PyException>(py) => e.value(py).str()?.to_str()?.to_owned(),
        Err(e) => return Err(e),
    };
    let mut slot = make_slot()?;
    if slot.is_truthy()? {
        first.set_item("slot_id", &slot)?;
        match attempt(&first) {
            Ok(row) => return Ok(row),
            Err(e) if e.is_instance_of::<PyException>(py) => {
                message = e.value(py).str()?.to_str()?.to_owned()
            }
            Err(e) => return Err(e),
        }
    } else {
        slot = make_slot()?;
    }
    let legacy = payload.copy()?;
    for k in ["role_code", "category"] {
        if legacy.contains(k)? {
            legacy.del_item(k)?;
        }
    }
    let attributes = attrs.copy()?;
    attributes.set_item("fallback_columns", true)?;
    legacy.set_item("attributes", attributes)?;
    legacy.set_item("slot_id", slot)?;
    if let Some(row) = recover(py, attempt(&legacy))? {
        return Ok(row);
    }
    let warn = || {
        py.import("builtins")?.call_method(
            "print",
            (format!(
                "[role_artifacts] insert failed for run={run_id} role={role_code}: {message}"
            ),),
            Some(&fields!(py;"file"=>py.import("sys")?.getattr("stderr")?)),
        )
    };
    recover(py, warn())?;
    Ok(py.None().into_bound(py))
}

#[pyfunction(signature=(client,*,run_id,role_code,category,kind,text,title,source_call_id,attributes))]
#[allow(clippy::too_many_arguments)]
fn _insert_text_artifact<'p>(
    client: &Obj<'p>,
    run_id: &str,
    role_code: &str,
    category: &str,
    kind: &str,
    text: &str,
    title: &str,
    source_call_id: Option<&str>,
    attributes: Option<&Bound<'p, PyDict>>,
) -> PyResult<Obj<'p>> {
    use sha2::{Digest, Sha256};
    let py = client.py();
    let m = modref(py)?;
    let sha = format!("{:x}", Sha256::digest(text.as_bytes()));
    let key = format!("inline:role/{role_code}/{}", &sha[..24]);
    let attrs = fields!(py;"role_code"=>role_code,"category"=>category,"title"=>title,"source_call_id"=>source_call_id);
    if let Some(v) = attributes {
        attrs.update(v.as_mapping())?;
    }
    let base="id, storage, storage_key, sha256, mime, bytes, duration_ms, width, height, preview_text, attributes";
    let read = |cols: &str| {
        rows(
            table(client, "artifact")?
                .call_method1("select", (cols,))?
                .call_method1("eq", ("run_id", run_id))?
                .call_method1("eq", ("sha256", &sha))?
                .call_method1("limit", (1,))?,
        )
    };
    let data = match recover(py, read(&format!("{base}, role_code, category")))? {
        Some(data) => Some(data),
        None => recover(py, read(base))?,
    };
    let preview = text.chars().take(200).collect::<String>();
    let existing = match data {
        Some(data) if data.is_truthy()? => Some(data.get_item(0)?),
        _ => None,
    };
    let artifact = if let Some(row) = existing {
        m.call_method(
            "_backfill_role_category",
            (client, row),
            Some(&fields!(py;"role_code"=>role_code,"category"=>category,"attrs"=>&attrs)),
        )?
    } else {
        let d = fields!(py;"run_id"=>run_id,"version"=>1,"source"=>"ai","storage"=>"inline","storage_key"=>key,"sha256"=>sha,"mime"=>"text/plain","text_content"=>text,"bytes"=>text.len(),"preview_text"=>&preview,"role_code"=>role_code,"category"=>category,"attributes"=>&attrs);
        let row = m.call_method(
            "_insert_artifact_resilient",
            (client,),
            Some(&fields!(py;"run_id"=>run_id,"role_code"=>role_code,"payload"=>d,"attrs"=>&attrs)),
        )?;
        if row.is_none() {
            return Ok(row);
        }
        row
    };
    let lib = attrs.copy()?;
    lib.set_item("kind", kind)?;
    m.call_method("register_asset_library_item",(client,),Some(&fields!(py;"run_id"=>run_id,"artifact"=>&artifact,"kind"=>kind,"source"=>"ai","title"=>title,"preview_text"=>preview,"attributes"=>lib)))?;
    let stamp = || {
        table(client, "asset_library_item")?
            .call_method1(
                "update",
                (fields!(py;"role_code"=>role_code,"category"=>category),),
            )?
            .call_method1("eq", ("artifact_id", artifact.get_item("id")?))?
            .call_method0("execute")
    };
    recover(py, stamp())?;
    Ok(artifact)
}
#[pyfunction(signature=(client,*,run_id,role_code,call_id,output))]
fn materialize_role_outputs<'p>(
    client: &Obj<'p>,
    run_id: &str,
    role_code: &str,
    call_id: Option<&str>,
    output: Option<&Obj<'p>>,
) -> PyResult<Bound<'p, PyList>> {
    let py = client.py();
    let out = PyList::empty(py);
    let Some(input) = output else { return Ok(out) };
    if !input.is_truthy()? {
        return Ok(out);
    }
    let m = modref(py)?;
    let extract = m.getattr("EXTRACTORS")?.call_method1("get", (role_code,))?;
    if extract.is_none() {
        return Ok(out);
    }
    let collect = || {
        py.import("builtins")?
            .call_method1("list", (extract.call1((input,))?,))
    };
    let Some(items) = recover(py, collect())? else {
        return Ok(out);
    };
    for item in items.try_iter()? {
        let item = item?;
        if !item.getattr("text")?.is_truthy()? {
            continue;
        }
        let persist = || {
            let d = fields!(py;"run_id"=>run_id,"role_code"=>role_code,"source_call_id"=>call_id);
            for k in ["text", "title", "category", "kind", "attributes"] {
                d.set_item(k, item.getattr(k)?)?;
            }
            m.call_method("_insert_text_artifact", (client,), Some(&d))
        };
        if let Some(art) = recover(py, persist())? {
            if art.is_truthy()? {
                out.append(art)?;
            }
        }
    }
    Ok(out)
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_ensure_meta_slot, m)?)?;
    m.add_function(wrap_pyfunction!(_backfill_role_category, m)?)?;
    m.add_function(wrap_pyfunction!(_insert_artifact_resilient, m)?)?;
    m.add_function(wrap_pyfunction!(_insert_text_artifact, m)?)?;
    m.add_function(wrap_pyfunction!(materialize_role_outputs, m)?)?;
    Ok(())
}
