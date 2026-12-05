use super::*;
#[pyfunction(signature=(client,*,run_id,item,beats=None,at_ms=None,duration_ms=None,aspect="9:16",attributes=None))]
fn place_library_video<'p>(
    client: &Obj<'p>,
    run_id: &str,
    item: &Obj<'p>,
    beats: Option<Vec<i64>>,
    at_ms: Option<i64>,
    duration_ms: Option<i64>,
    aspect: &str,
    attributes: Option<&Obj<'p>>,
) -> PyResult<Obj<'p>> {
    let kind = item.call_method1("get", ("kind",))?;
    if !kind.is_none() && !kind.eq("video")? {
        return Err(PyValueError::new_err(format!(
            "library item is kind={}, expected video",
            kind.repr()?
        )));
    }
    invoke(
        client,
        "_place_media",
        &fields!(client.py();"run_id"=>run_id,"item"=>item,"beats"=>beats.unwrap_or_default(),"at_ms"=>at_ms,"duration_ms"=>duration_ms,"aspect"=>aspect,"effects"=>client.py().None(),"attributes"=>attributes,"reuse"=>"library_placement","mode"=>"at_beat"),
    )
}
#[pyfunction]
fn _is_image_item(item: &Obj<'_>) -> PyResult<bool> {
    Ok(item.call_method1("get", ("kind",))?.eq("image")?
        || item
            .call_method1("get", ("mime",))?
            .str()?
            .to_str()?
            .starts_with("image/"))
}
#[pyfunction(signature=(client,*,run_id,item,beat=0,duration_ms=None,aspect="9:16",quote=None,attributes=None,mode="append"))]
fn place_social_proof<'p>(
    client: &Obj<'p>,
    run_id: &str,
    item: &Obj<'p>,
    beat: i64,
    duration_ms: Option<i64>,
    aspect: &str,
    quote: Option<&str>,
    attributes: Option<&Obj<'p>>,
    mode: &str,
) -> PyResult<Obj<'p>> {
    let py = client.py();
    let image = _is_image_item(item)?;
    let effects = if image {
        Some(PyList::new(py, [fields!(py;"kind"=>"proof-frame")])?)
    } else {
        None
    };
    let res = invoke(
        client,
        "_place_media",
        &fields!(py;"run_id"=>run_id,"item"=>item,"beats"=>vec![beat],"duration_ms"=>duration_ms,"aspect"=>aspect,"effects"=>effects,"attributes"=>attributes,"reuse"=>"social_proof_placement","mode"=>mode),
    )?;
    res.set_item(
        "treatment",
        if image {
            "card (proof-frame)"
        } else {
            "full-bleed video"
        },
    )?;
    res.set_item("proof_frame", image)?;
    if let Some(quote) = quote.filter(|s| !s.is_empty()) {
        let track = ensure_track(
            client,
            res.get_item("timeline_id")?,
            "overlay",
            "Proof Text",
            5,
        )?;
        let clip = invoke(
            client,
            "create_clip",
            &fields!(py;"track_id"=>track.get_item("id")?,"artifact_id"=>py.None(),"start_ms"=>res.get_item("start_ms")?,"duration_ms"=>res.get_item("per_clip_ms")?,"beat_index"=>beat,"text_content"=>quote,"attributes"=>attributes),
        )?;
        res.set_item("quote_clip_id", clip.get_item("id")?)?;
    }
    Ok(res)
}
fn timeline_video<'p>(client: &Obj<'p>, run_id: &str) -> PyResult<(Obj<'p>, Obj<'p>)> {
    let rows = data(
        select(client, "timeline", "id")?
            .call_method1("eq", ("run_id", run_id))?
            .call_method1("limit", (1,))?,
    )?;
    if !rows.is_truthy()? {
        return Err(PyValueError::new_err("no timeline for run"));
    }
    let id = rows.get_item(0)?.get_item("id")?;
    let tracks = data(
        select(client, "timeline_track", "id")?
            .call_method1("eq", ("timeline_id", &id))?
            .call_method1("eq", ("kind", "video"))?,
    )?;
    if !tracks.is_truthy()? {
        return Err(PyValueError::new_err("no video track"));
    }
    Ok((id, tracks.get_item(0)?.get_item("id")?))
}
#[pyfunction(signature=(client,*,run_id,item,beat,reuse="demo_broll"))]
fn place_demo_broll<'p>(
    client: &Obj<'p>,
    run_id: &str,
    item: &Obj<'p>,
    beat: i64,
    reuse: &str,
) -> PyResult<Obj<'p>> {
    let py = client.py();
    let (_, track_id) = timeline_video(client, run_id)?;
    let rows = data(
        select(client, "clip", "id, start_ms, duration_ms")?
            .call_method1("eq", ("track_id", track_id))?
            .call_method1("eq", ("beat_index", beat))?
            .call_method1("limit", (1,))?,
    )?;
    if !rows.is_truthy()? {
        return Err(PyValueError::new_err(format!(
            "no video clip at beat {beat}"
        )));
    }
    let clip = rows.get_item(0)?;
    let dest = slot(
        client,
        run_id,
        "visual",
        beat,
        int(&clip.get_item("start_ms")?)?,
        optional_i(&clip, "duration_ms", 0)?,
    )?;
    let art = artifact(client, run_id, &dest, item, reuse)?;
    let id = art.get_item("id")?;
    update(
        client,
        "slot",
        dest.get_item("id")?,
        &fields!(py;"current_artifact_id"=>&id),
    )?;
    update(
        client,
        "clip",
        clip.get_item("id")?,
        &fields!(py;"artifact_id"=>&id,"updated_at"=>"now()"),
    )?;
    Ok(fields!(py;"run_id"=>run_id,"beat"=>beat,"artifact_id"=>id,"clip_id"=>clip.get_item("id")?,"storage_key"=>item.get_item("storage_key")?).into_any())
}
#[pyfunction(signature=(client,*,run_id,item,beats,transforms=None,effects=None,reuse="sticker_placement"))]
fn place_sticker<'p>(
    client: &Obj<'p>,
    run_id: &str,
    item: &Obj<'p>,
    beats: Vec<i64>,
    transforms: Option<&Obj<'p>>,
    effects: Option<&Obj<'p>>,
    reuse: &str,
) -> PyResult<Obj<'p>> {
    let py = client.py();
    if beats.is_empty() {
        return Err(PyValueError::new_err("beats required"));
    }
    let (timeline, video) = timeline_video(client, run_id)?;
    let rows = data(
        select(client, "clip", "beat_index, start_ms, duration_ms")?
            .call_method1("eq", ("track_id", video))?,
    )?;
    let mut windows = BTreeMap::new();
    if rows.is_truthy()? {
        for row in rows.try_iter()? {
            let row = row?;
            let b = row.call_method1("get", ("beat_index",))?;
            if !b.is_none() {
                windows.insert(
                    int(&b)?,
                    (
                        int(&row.get_item("start_ms")?)?,
                        optional_i(&row, "duration_ms", 0)?,
                    ),
                );
            }
        }
    }
    let sticker = ensure_track(client, timeline, "sticker", "Stickers", 15)?;
    let ordered: Vec<_> = beats
        .into_iter()
        .filter(|b| windows.contains_key(b))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let first = ordered.first().ok_or_else(|| {
        PyValueError::new_err("none of the requested beats exist on the video track")
    })?;
    let (s, d) = windows[first];
    let dest = slot(client, run_id, "effect", *first, s, d)?;
    let art = artifact(client, run_id, &dest, item, reuse)?;
    let id = art.get_item("id")?;
    let ids = PyList::empty(py);
    for beat in &ordered {
        let (s, d) = windows[beat];
        let clip = invoke(
            client,
            "create_clip",
            &fields!(py;"track_id"=>sticker.get_item("id")?,"artifact_id"=>&id,"start_ms"=>s,"duration_ms"=>d,"beat_index"=>beat,"transforms"=>transforms,"effects"=>effects),
        )?;
        ids.append(clip.get_item("id")?)?;
    }
    Ok(fields!(py;"run_id"=>run_id,"track_id"=>sticker.get_item("id")?,"artifact_id"=>id,"beats"=>ordered,"clip_ids"=>ids).into_any())
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(place_library_video, m)?)?;
    m.add_function(wrap_pyfunction!(_is_image_item, m)?)?;
    m.add_function(wrap_pyfunction!(place_social_proof, m)?)?;
    m.add_function(wrap_pyfunction!(place_demo_broll, m)?)?;
    m.add_function(wrap_pyfunction!(place_sticker, m)?)
}
