use super::*;
use pyo3::types::PyList;

#[pyfunction]
pub(super) fn _artifact_duration_by_id<'p>(
    client: &Obj<'p>,
    slot_rows: &Obj<'p>,
) -> PyResult<Bound<'p, PyDict>> {
    let ids = PyList::empty(client.py());
    for slot in slot_rows.try_iter()? {
        let id = slot?.call_method1("get", ("current_artifact_id",))?;
        if id.is_truthy()? {
            ids.append(id)?;
        }
    }
    let out = PyDict::new(client.py());
    if !ids.is_empty() {
        let rows = data(
            table(client, "artifact")?
                .call_method1("select", ("id, duration_ms",))?
                .call_method1("in_", ("id", ids))?,
        )?;
        if rows.is_truthy()? {
            for row in rows.try_iter()? {
                let row = row?;
                out.set_item(row.get_item("id")?, row)?;
            }
        }
    }
    Ok(out)
}
fn position(row: &Obj<'_>) -> PyResult<(bool, i64)> {
    let beat = row.call_method1("get", ("beat_index",))?;
    let indexed = !beat.is_none();
    let at = if indexed {
        beat
    } else {
        row.call_method1("get", ("start_ms",))?
    };
    let at = if at.is_truthy()? {
        row.py()
            .import("builtins")?
            .call_method1("int", (at,))?
            .extract()?
    } else {
        0
    };
    Ok((indexed, at))
}
type Index<'p> = Bound<'p, PyDict>;
#[pyfunction]
fn _index_unbound_clips<'p>(clips: &Obj<'p>, tracks: &Obj<'p>) -> PyResult<(Index<'p>, Index<'p>)> {
    let py = clips.py();
    let kinds = PyDict::new(py);
    for track in tracks.try_iter()? {
        let t = track?;
        kinds.set_item(t.get_item("id")?, t.get_item("kind")?)?;
    }
    let beat = PyDict::new(py);
    let start = PyDict::new(py);
    for clip in clips.try_iter()? {
        let c = clip?;
        let Some(kind) = kinds.get_item(c.get_item("track_id")?)? else {
            continue;
        };
        if !kind.is_truthy()? {
            continue;
        }
        let (indexed, at) = position(&c)?;
        let idx = if indexed { &beat } else { &start };
        let entries = idx.call_method1("setdefault", ((at, kind), PyList::empty(py)))?;
        if indexed || !entries.is_truthy()? {
            entries.call_method1("append", (c,))?;
        }
    }
    Ok((beat, start))
}
#[pyfunction]
fn _bind_slot_artifacts<'p>(
    client: &Obj<'p>,
    slot_rows: &Obj<'p>,
    artifact_by_id: &Index<'p>,
    clips_by_beat: &Index<'p>,
    clips_by_start: &Index<'p>,
) -> PyResult<usize> {
    let py = client.py();
    let mut count = 0;
    for slot in slot_rows.try_iter()? {
        let slot = slot?;
        let kind = match slot.get_item("track")?.extract::<String>()?.as_str() {
            "visual" => "video",
            "voiceover" => "audio",
            "caption" => "caption",
            "music" => "music",
            "sfx" => "sfx",
            _ => continue,
        };
        let (indexed, at) = position(&slot)?;
        let idx = if indexed {
            clips_by_beat
        } else {
            clips_by_start
        };
        let targets = idx.call_method1("pop", ((at, kind), PyList::empty(py)))?;
        for target in targets.try_iter()? {
            let id = slot.get_item("current_artifact_id")?;
            let patch = fields!(py;"artifact_id"=>&id,"updated_at"=>"now()");
            if kind == "audio" {
                if let Some(artifact) = artifact_by_id.get_item(&id)? {
                    let duration = artifact.call_method1("get", ("duration_ms",))?;
                    if duration.is_truthy()? {
                        let duration: i64 = py
                            .import("builtins")?
                            .call_method1("int", (duration,))?
                            .extract()?;
                        patch.set_item("duration_ms", duration.max(100))?;
                    }
                }
            }
            table(client, "clip")?
                .call_method1("update", (patch,))?
                .call_method1("eq", ("id", target?.get_item("id")?))?
                .call_method0("execute")?;
            count += 1;
        }
    }
    Ok(count)
}
#[pyfunction]
fn sync_clips_from_slots<'p>(client: &Obj<'p>, run_id: &str) -> PyResult<Index<'p>> {
    let py = client.py();
    let out = fields!(py;"updated"=>0,"run_id"=>run_id);
    let slots = super::coverage::slots(client, run_id)?;
    if !slots.is_truthy()? {
        return Ok(out);
    }
    let timelines = data(
        table(client, "timeline")?
            .call_method1("select", ("id, markers",))?
            .call_method1("eq", ("run_id", run_id))?
            .call_method1("limit", (1,))?,
    )?;
    if !timelines.is_truthy()? {
        return Ok(out);
    }
    let tracks = data(
        table(client, "timeline_track")?
            .call_method1("select", ("id, kind, ord",))?
            .call_method1(
                "eq",
                ("timeline_id", timelines.get_item(0)?.get_item("id")?),
            )?
            .call_method1("order", ("ord",))?,
    )?;
    if !tracks.is_truthy()? {
        return Ok(out);
    }
    let ids = PyList::empty(py);
    for track in tracks.try_iter()? {
        ids.append(track?.get_item("id")?)?;
    }
    let artifacts = _artifact_duration_by_id(client, &slots)?;
    let clips = data(
        table(client, "clip")?
            .call_method1(
                "select",
                ("id, track_id, start_ms, beat_index, duration_ms",),
            )?
            .call_method1("in_", ("track_id", ids))?
            .call_method1("is_", ("artifact_id", "null"))?,
    )?;
    if !clips.is_truthy()? {
        return Ok(out);
    }
    let (beat, start) = _index_unbound_clips(&clips, &tracks)?;
    let n = _bind_slot_artifacts(client, &slots, &artifacts, &beat, &start)?;
    py.import("builtins")?
        .call_method1("print", (format!("[SYNC-CLIPS] run={run_id} updated={n}"),))?;
    out.set_item("updated", n)?;
    Ok(out)
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_artifact_duration_by_id, m)?)?;
    m.add_function(wrap_pyfunction!(_index_unbound_clips, m)?)?;
    m.add_function(wrap_pyfunction!(_bind_slot_artifacts, m)?)?;
    m.add_function(wrap_pyfunction!(sync_clips_from_slots, m)?)
}
