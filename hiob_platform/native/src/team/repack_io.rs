use super::*;
use pyo3::{exceptions::PyException, types::PyList};
pub(super) fn rows<'p>(query: Obj<'p>) -> PyResult<Obj<'p>> {
    let result = data(query)?;
    if result.is_truthy()? {
        Ok(result)
    } else {
        Ok(PyList::empty(result.py()).into_any())
    }
}
pub(super) fn select<'p>(client: &Obj<'p>, name: &str, columns: &str) -> PyResult<Obj<'p>> {
    table(client, name)?.call_method1("select", (columns,))
}
#[pyfunction]
fn _repack_sample<'p>(client: &Obj<'p>, timeline_id: &str) -> PyResult<Obj<'p>> {
    let tracks = rows(
        select(client, "timeline_track", "id, kind")?
            .call_method1("eq", ("timeline_id", timeline_id))?
            .call_method1("in_", ("kind", vec!["video", "audio", "caption"]))?,
    )?;
    let ids = PyList::empty(client.py());
    for t in tracks.try_iter()? {
        ids.append(t?.get_item("id")?)?;
    }
    rows(
        select(client, "clip", "start_ms, beat_index, track_id")?
            .call_method1("in_", ("track_id", ids))?
            .call_method1("limit", (500,))?,
    )
}
#[pyfunction]
fn _load_repack_durations<'p>(client: &Obj<'p>, slots: &Obj<'p>) -> PyResult<Bound<'p, PyDict>> {
    let out = PyDict::new(client.py());
    let by_id = super::binding::_artifact_duration_by_id(client, slots)?;
    for (id, row) in by_id.iter() {
        out.set_item(id, super::repack::get_num(&row, "duration_ms")?)?;
    }
    Ok(out)
}
#[pyfunction]
fn _load_scene_types<'p>(
    client: &Obj<'p>,
    audio_track_ids: &Obj<'p>,
) -> PyResult<Bound<'p, PyDict>> {
    let out = PyDict::new(client.py());
    if !audio_track_ids.is_truthy()? {
        return Ok(out);
    }
    let hits = rows(
        select(client, "clip", "beat_index, attributes")?
            .call_method1("in_", ("track_id", audio_track_ids))?
            .getattr("not_")?
            .call_method1("is_", ("beat_index", "null"))?,
    )?;
    for row in hits.try_iter()? {
        let row = row?;
        if row.call_method1("get", ("beat_index",))?.is_none() {
            continue;
        }
        let attrs = row.call_method1("get", ("attributes",))?;
        let mut scene = String::new();
        if attrs.is_truthy()? {
            let value = attrs.call_method1("get", ("scene_type",))?;
            if value.is_truthy()? {
                scene = value.str()?.to_str()?.to_lowercase();
            }
        }
        out.set_item(super::repack::get_num(&row, "beat_index")?, scene)?;
    }
    Ok(out)
}
fn last_end(client: &Obj<'_>, tracks: &Obj<'_>, subshots: bool) -> PyResult<i64> {
    let mut end = 0;
    for track in tracks.try_iter()? {
        let q = select(client, "clip", "start_ms, duration_ms")?
            .call_method1("eq", ("track_id", track?))?;
        let q = if subshots {
            q.call_method1("is_", ("beat_index", "null"))?
        } else {
            q
        };
        for row in rows(q)?.try_iter()? {
            let r = row?;
            end = end.max(
                super::repack::get_num(&r, "start_ms")?
                    + super::repack::get_num(&r, "duration_ms")?,
            );
        }
    }
    Ok(end)
}
#[pyfunction]
fn _latest_content_end(client: &Obj<'_>, track_ids: &Obj<'_>, fallback: i64) -> PyResult<i64> {
    let end = last_end(client, track_ids, false)?;
    Ok(if end > 0 { end } else { fallback })
}
#[pyfunction]
fn _cursor_with_subshots(
    client: &Obj<'_>,
    video_track_ids: &Obj<'_>,
    cursor_ms: i64,
) -> PyResult<i64> {
    Ok(cursor_ms.max(last_end(client, video_track_ids, true)?))
}
#[pyfunction(signature=(client,music_track_id,duration_ms))]
fn _stretch_music(
    client: &Obj<'_>,
    music_track_id: Option<&str>,
    duration_ms: i64,
) -> PyResult<()> {
    if let Some(id) = music_track_id.filter(|s| !s.is_empty()) {
        table(client, "clip")?
            .call_method1(
                "update",
                (fields!(client.py();"start_ms"=>0,"duration_ms"=>duration_ms),),
            )?
            .call_method1("eq", ("track_id", id))?
            .call_method0("execute")?;
    }
    Ok(())
}
#[pyfunction(signature=(client,timeline_id,plan,cursor_ms,aligned_tracks,music_track_id))]
fn _resync_packed_timeline<'p>(
    client: &Obj<'p>,
    timeline_id: &str,
    plan: &Obj<'p>,
    cursor_ms: i64,
    aligned_tracks: &Obj<'p>,
    music_track_id: Option<&str>,
) -> PyResult<Bound<'p, PyDict>> {
    let tracks = PyList::empty(client.py());
    for kind in ["audio", "video", "caption"] {
        tracks.call_method1("extend", (aligned_tracks.get_item(kind)?,))?;
    }
    let end = _latest_content_end(client, &tracks, cursor_ms)?;
    _stretch_music(client, music_track_id, end)?;
    table(client, "timeline")?
        .call_method1("update", (fields!(client.py();"duration_ms"=>end),))?
        .call_method1("eq", ("id", timeline_id))?
        .call_method0("execute")?;
    Ok(
        fields!(client.py();"updated_clips"=>0,"new_duration_ms"=>end,"beats"=>plan.len()?,"skipped"=>"clips already packed; timeline duration re-synced"),
    )
}
#[pyfunction]
fn _update_one_repack_clip(
    client: &Obj<'_>,
    track_id: &str,
    entry: &Obj<'_>,
    duration_ms: i64,
) -> PyResult<usize> {
    let patch =
        fields!(client.py();"start_ms"=>entry.get_item("new_start_ms")?,"duration_ms"=>duration_ms);
    let apply = |column: &str, key: &str| {
        rows(
            table(client, "clip")?
                .call_method1("update", (&patch,))?
                .call_method1("eq", ("track_id", track_id))?
                .call_method1("eq", (column, entry.get_item(key)?))?,
        )
    };
    let mut result = match apply("beat_index", "beat") {
        Err(e) if e.is_instance_of::<PyException>(client.py()) => {
            apply("start_ms", "old_start_ms")?
        }
        v => v?,
    };
    if !result.is_truthy()? {
        result = apply("start_ms", "old_start_ms")?;
    }
    result.len()
}
#[pyfunction]
fn _update_repack_clips(
    client: &Obj<'_>,
    aligned_tracks: &Obj<'_>,
    plan: &Obj<'_>,
) -> PyResult<usize> {
    let mut count = 0;
    for kind in ["video", "audio", "caption"] {
        let key = if kind == "audio" {
            "new_duration_ms"
        } else {
            "visual_duration_ms"
        };
        for track in aligned_tracks.get_item(kind)?.try_iter()? {
            let track = track?.extract::<String>()?;
            for e in plan.try_iter()? {
                let e = e?;
                count += _update_one_repack_clip(client, &track, &e, e.get_item(key)?.extract()?)?;
            }
        }
    }
    Ok(count)
}
#[pyfunction]
fn _update_repack_slots(client: &Obj<'_>, run_id: &str, plan: &Obj<'_>) -> PyResult<()> {
    for kind in ["visual", "voiceover", "caption"] {
        let key = if kind == "voiceover" {
            "new_duration_ms"
        } else {
            "visual_duration_ms"
        };
        for e in plan.try_iter()? {
            let e = e?;
            let start = e.get_item("new_start_ms")?.extract::<i64>()?;
            let patch = fields!(client.py();"start_ms"=>start,"end_ms"=>start+e.get_item(key)?.extract::<i64>()?);
            table(client, "slot")?
                .call_method1("update", (patch,))?
                .call_method1("eq", ("run_id", run_id))?
                .call_method1("eq", ("track", kind))?
                .call_method1("eq", ("beat_index", e.get_item("beat")?))?
                .call_method0("execute")?;
        }
    }
    Ok(())
}
#[pyfunction]
fn _persist_repack_timeline(
    client: &Obj<'_>,
    timeline_id: &str,
    cursor_ms: i64,
    plan: &Obj<'_>,
) -> PyResult<()> {
    let py = client.py();
    let markers = PyList::empty(py);
    for e in plan.try_iter()? {
        let e = e?;
        let beat = e.get_item("beat")?.extract::<i64>()?;
        markers.append(fields!(py;"id"=>format!("beat-{beat}"),"timeMs"=>e.get_item("new_start_ms")?,"beatIndex"=>beat,"durationMs"=>e.get_item("visual_duration_ms")?,"label"=>format!("beat {beat}")))?;
    }
    let apply = |patch: Bound<'_, PyDict>| -> PyResult<()> {
        table(client, "timeline")?
            .call_method1("update", (patch,))?
            .call_method1("eq", ("id", timeline_id))?
            .call_method0("execute")?;
        Ok(())
    };
    apply(fields!(py;"duration_ms"=>cursor_ms))?;
    match apply(fields!(py;"markers"=>markers)) {
        Err(e) if e.is_instance_of::<PyException>(py) => Ok(()),
        v => v,
    }
}
#[pyfunction]
fn repack_timeline_to_audio<'p>(client: &Obj<'p>, run_id: &str) -> PyResult<Bound<'p, PyDict>> {
    use super::repack::*;
    let py = client.py();
    let skipped = |reason: &str| -> PyResult<Bound<'p, PyDict>> {
        Ok(fields!(py;"updated_clips"=>0,"skipped"=>reason))
    };
    let timelines = rows(
        select(client, "timeline", "id, duration_ms")?
            .call_method1("eq", ("run_id", run_id))?
            .call_method1("limit", (1,))?,
    )?;
    if !timelines.is_truthy()? {
        return skipped("no timeline");
    }
    let id = timelines.get_item(0)?.get_item("id")?.extract::<String>()?;
    let packed = _clips_are_packed(&_repack_sample(client, &id)?)?;
    let tracks = rows(
        select(client, "timeline_track", "id, kind")?.call_method1("eq", ("timeline_id", &id))?,
    )?;
    let (aligned, single) = _partition_repack_tracks(&tracks)?;
    let slots = rows(
        select(client, "slot", "beat_index, current_artifact_id, start_ms")?
            .call_method1("eq", ("run_id", run_id))?
            .call_method1("eq", ("track", "voiceover"))?
            .call_method1("order", ("beat_index",))?,
    )?;
    if !slots.is_truthy()? {
        return skipped("no voiceover slots");
    }
    let slots_packed = _slots_are_packed(&slots)?;
    let durations = _load_repack_durations(client, &slots)?;
    let scenes = _load_scene_types(client, &aligned.as_any().get_item("audio")?)?;
    let (plan, mut cursor) = _build_repack_plan(&slots, &durations, &scenes)?;
    if plan.is_empty() {
        return skipped("no beats");
    }
    _add_visual_windows(&plan)?;
    let music = single
        .call_method1("get", ("music",))?
        .extract::<Option<String>>()?;
    if packed && slots_packed {
        return _resync_packed_timeline(client, &id, &plan, cursor, &aligned, music.as_deref());
    }
    let updated = _update_repack_clips(client, &aligned, &plan)?;
    cursor = _cursor_with_subshots(client, &aligned.as_any().get_item("video")?, cursor)?;
    _update_repack_slots(client, run_id, &plan)?;
    _stretch_music(client, music.as_deref(), cursor)?;
    _persist_repack_timeline(client, &id, cursor, &plan)?;
    Ok(fields!(py;"updated_clips"=>updated,"new_duration_ms"=>cursor,"beats"=>plan.len()))
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {($($n:ident),*)=>{$(m.add_function(wrap_pyfunction!($n,m)?)?;)*};}
    add!(
        _repack_sample,
        _load_repack_durations,
        _load_scene_types,
        _latest_content_end,
        _cursor_with_subshots,
        _stretch_music,
        _resync_packed_timeline,
        _update_one_repack_clip,
        _update_repack_clips,
        _update_repack_slots,
        _persist_repack_timeline,
        repack_timeline_to_audio
    );
    Ok(())
}
