use super::*;
#[pyfunction(signature=(client,*,run_id,duration_ms,aspect="9:16"))]
fn ensure_timeline<'p>(
    client: &Obj<'p>,
    run_id: &str,
    duration_ms: i64,
    aspect: &str,
) -> PyResult<Obj<'p>> {
    let rows = data(
        table(client, "timeline")?
            .call_method1("select", ("*",))?
            .call_method1("eq", ("run_id", run_id))?
            .call_method1("limit", (1,))?,
    )?;
    if rows.is_truthy()? {
        return rows.get_item(0);
    }
    let (width, height) = match aspect {
        "9:16" => (1080, 1920),
        "16:9" => (1920, 1080),
        _ => (1080, 1080),
    };
    insert(
        client,
        "timeline",
        &fields!(client.py();"run_id"=>run_id,"fps"=>30,"width"=>width,"height"=>height,"duration_ms"=>duration_ms,"aspect"=>aspect),
    )
}
#[pyfunction(signature=(client,*,timeline_id,kind,label,ord,z_index=0))]
fn ensure_track<'p>(
    client: &Obj<'p>,
    timeline_id: &str,
    kind: &str,
    label: &str,
    ord: i64,
    z_index: i64,
) -> PyResult<Obj<'p>> {
    let rows = data(
        table(client, "timeline_track")?
            .call_method1("select", ("*",))?
            .call_method1("eq", ("timeline_id", timeline_id))?
            .call_method1("eq", ("kind", kind))?
            .call_method1("eq", ("ord", ord))?
            .call_method1("limit", (1,))?,
    )?;
    if rows.is_truthy()? {
        return rows.get_item(0);
    }
    insert(
        client,
        "timeline_track",
        &fields!(client.py();"timeline_id"=>timeline_id,"kind"=>kind,"label"=>label,"ord"=>ord,"z_index"=>z_index),
    )
}

#[pyfunction(signature=(client,*,track_id,artifact_id,start_ms,duration_ms,beat_index=None,in_ms=0,text_content=None,origin_call_id=None,transforms=None,z_index_override=None,effects=None,attributes=None))]
fn create_clip<'p>(
    client: &Obj<'p>,
    track_id: &str,
    artifact_id: Option<&str>,
    start_ms: i64,
    duration_ms: i64,
    beat_index: Option<i64>,
    in_ms: i64,
    text_content: Option<&str>,
    origin_call_id: Option<&str>,
    transforms: Option<&Obj<'p>>,
    z_index_override: Option<i64>,
    effects: Option<&Obj<'p>>,
    attributes: Option<&Obj<'p>>,
) -> PyResult<Obj<'p>> {
    let payload = fields!(client.py();"track_id"=>track_id,"artifact_id"=>artifact_id,"start_ms"=>start_ms,"duration_ms"=>duration_ms,"beat_index"=>beat_index,"in_ms"=>in_ms,"text_content"=>text_content,"origin_call_id"=>origin_call_id);
    // Older callers supply layer order at the track level.
    let _ = z_index_override;
    for (k, v) in [
        ("transforms", transforms),
        ("effects", effects),
        ("attributes", attributes),
    ] {
        if let Some(v) = v {
            payload.set_item(k, v)?;
        }
    }
    let beat = match insert(client, "clip", &payload) {
        Err(e)
            if beat_index.is_some()
                && e.is_instance_of::<pyo3::exceptions::PyException>(client.py()) =>
        {
            beat_index.unwrap()
        }
        result => return result,
    };
    let reconcile = || -> PyResult<Option<Obj<'p>>> {
        let rows = data(
            table(client, "clip")?
                .call_method1("select", ("id",))?
                .call_method1("eq", ("track_id", track_id))?
                .call_method1("eq", ("beat_index", beat))?
                .call_method1("limit", (1,))?,
        )?;
        if !rows.is_truthy()? {
            return Ok(None);
        }
        let patch = payload.copy()?;
        if artifact_id.is_none() {
            patch.del_item("artifact_id")?;
        }
        let id = rows.get_item(0)?.get_item("id")?;
        Ok(Some(
            data(
                table(client, "clip")?
                    .call_method1("update", (patch,))?
                    .call_method1("eq", ("id", id))?,
            )?
            .get_item(0)?,
        ))
    };
    match reconcile() {
        Ok(Some(row)) => return Ok(row),
        Err(e) if !e.is_instance_of::<pyo3::exceptions::PyException>(client.py()) => return Err(e),
        _ => {}
    }
    payload.del_item("beat_index")?;
    insert(client, "clip", &payload)
}
#[pyfunction]
fn update_timeline_markers<'p>(
    client: &Obj<'p>,
    timeline_id: &str,
    markers: &Obj<'p>,
) -> PyResult<Obj<'p>> {
    update(
        client,
        "timeline",
        timeline_id,
        &fields!(client.py();"markers"=>markers,"updated_at"=>"now()"),
    )
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(ensure_timeline, m)?)?;
    m.add_function(wrap_pyfunction!(ensure_track, m)?)?;
    m.add_function(wrap_pyfunction!(create_clip, m)?)?;
    m.add_function(wrap_pyfunction!(update_timeline_markers, m)?)
}
