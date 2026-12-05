use super::repack::get_num;
use super::repack_io::{rows, select};
use super::*;
use pyo3::types::PyList;
#[pyfunction]
fn _beat_positions_from_markers<'p>(markers: &Obj<'p>) -> PyResult<Bound<'p, PyDict>> {
    let mut values = Vec::new();
    for m in markers.try_iter()? {
        let m = m?;
        if !m.call_method1("get", ("beatIndex",))?.is_none()
            && !m.call_method1("get", ("durationMs",))?.is_none()
        {
            values.push((
                get_num(&m, "beatIndex")?,
                get_num(&m, "timeMs")?,
                get_num(&m, "durationMs")?,
            ));
        }
    }
    values.sort_by_key(|m| m.0);
    let out = PyDict::new(markers.py());
    for (i, (beat, start, duration)) in values.iter().copied().enumerate() {
        let length = values
            .get(i + 1)
            .map(|m| m.1 - start)
            .unwrap_or(duration)
            .max(50);
        out.set_item(
            beat,
            fields!(markers.py();"start_ms"=>start,"visual_duration_ms"=>length),
        )?;
    }
    Ok(out)
}
#[pyfunction]
fn _artifact_storage_by_id<'p>(client: &Obj<'p>, clips: &Obj<'p>) -> PyResult<Bound<'p, PyDict>> {
    let ids = PyList::empty(client.py());
    for c in clips.try_iter()? {
        let id = c?.call_method1("get", ("artifact_id",))?;
        if id.is_truthy()? {
            ids.append(id)?;
        }
    }
    let out = PyDict::new(client.py());
    if !ids.is_empty() {
        for row in
            rows(select(client, "artifact", "id, storage_key")?.call_method1("in_", ("id", ids))?)?
                .try_iter()?
        {
            let row = row?;
            let val = row.call_method1("get", ("storage_key",))?;
            out.set_item(
                row.get_item("id")?,
                val.extract::<Option<String>>()?.unwrap_or_default(),
            )?;
        }
    }
    Ok(out)
}
#[derive(Clone, Copy, PartialEq)]
enum Lane {
    Video,
    Caption,
    Voice,
    Sfx,
}
fn patch<'p>(
    clip: &Obj<'p>,
    positions: &Obj<'p>,
    lane: Lane,
) -> PyResult<Option<Bound<'p, PyDict>>> {
    if clip.call_method1("get", ("beat_index",))?.is_none() {
        return Ok(None);
    }
    let pos = positions.call_method1("get", (get_num(clip, "beat_index")?,))?;
    if !pos.is_truthy()? {
        return Ok(None);
    }
    let start = get_num(&pos, "start_ms")?;
    let window = get_num(&pos, "visual_duration_ms")?;
    let current = get_num(clip, "duration_ms")?;
    let length = match lane {
        Lane::Voice if current > 0 => current,
        Lane::Sfx if current > 0 => current.min(window),
        _ => window,
    };
    if start == get_num(clip, "start_ms")? && current == length {
        return Ok(None);
    }
    Ok(Some(
        fields!(clip.py();"start_ms"=>start,"duration_ms"=>length,"updated_at"=>"now()"),
    ))
}
#[pyfunction]
fn _audio_position_patch<'p>(
    clip: &Obj<'p>,
    positions: &Obj<'p>,
) -> PyResult<Option<Bound<'p, PyDict>>> {
    patch(clip, positions, Lane::Voice)
}
#[pyfunction]
fn _visual_position_patch<'p>(
    clip: &Obj<'p>,
    positions: &Obj<'p>,
) -> PyResult<Option<Bound<'p, PyDict>>> {
    patch(clip, positions, Lane::Caption)
}
#[pyfunction]
fn _video_position_patch<'p>(
    clip: &Obj<'p>,
    positions: &Obj<'p>,
    storage_by_id: &Obj<'p>,
) -> PyResult<Option<Bound<'p, PyDict>>> {
    let py = clip.py();
    let mut changes = patch(clip, positions, Lane::Video)?;
    if clip.call_method1("get", ("beat_index",))?.is_none() {
        return Ok(changes);
    }
    let pos = positions.call_method1("get", (get_num(clip, "beat_index")?,))?;
    let id = clip.call_method1("get", ("artifact_id",))?;
    if !pos.is_truthy()? || !id.is_truthy()? {
        return Ok(changes);
    }
    let win = get_num(&pos, "visual_duration_ms")?;
    let team = py.import("hiob_platform.team")?;
    let unit = team.getattr("_SUBBEAT_MAX_MS")?.extract::<i64>()?;
    if win <= unit {
        return Ok(changes);
    }
    let needed = team
        .getattr("_SUBBEAT_MAX_COUNT")?
        .extract::<i64>()?
        .min((win + unit - 1) / unit);
    let attrs = clip.call_method1("get", ("attributes",))?;
    let attrs = if attrs.is_truthy()? {
        attrs.cast::<PyDict>()?.copy()?
    } else {
        PyDict::new(py)
    };
    let images = attrs.call_method1("get", ("sub_images",))?;
    let images = if images.is_truthy()? {
        py.import("builtins")?
            .call_method1("list", (images,))?
            .cast_into::<PyList>()?
    } else {
        PyList::empty(py)
    };
    let key = storage_by_id.call_method1("get", (id,))?;
    if (images.len() as i64) < needed && key.is_truthy()? {
        while (images.len() as i64) < needed {
            images.append(&key)?;
        }
        attrs.set_item("sub_images", images)?;
        let item = changes.get_or_insert(fields!(py;"updated_at"=>"now()"));
        item.set_item("attributes", attrs)?;
    }
    Ok(changes)
}
fn sync<'p>(client: &Obj<'p>, run_id: &str, lane: Lane) -> PyResult<Bound<'p, PyDict>> {
    let py = client.py();
    let skip =
        |why: &str| -> PyResult<Bound<'p, PyDict>> { Ok(fields!(py;"synced"=>0,"skipped"=>why)) };
    let tl = rows(
        select(client, "timeline", "id, markers")?
            .call_method1("eq", ("run_id", run_id))?
            .call_method1("limit", (1,))?,
    )?;
    if !tl.is_truthy()? {
        return skip("no_timeline");
    }
    let timeline = tl.get_item(0)?;
    let markers = timeline.call_method1("get", ("markers",))?;
    if !markers.is_truthy()? {
        return skip("no_markers");
    }
    let positions = _beat_positions_from_markers(&markers)?;
    if positions.is_empty() {
        return skip(if lane == Lane::Voice {
            "no_markers"
        } else {
            "no_valid_markers"
        });
    }
    let cols = if lane == Lane::Voice {
        "id, kind"
    } else {
        "id"
    };
    let q = select(client, "timeline_track", cols)?
        .call_method1("eq", ("timeline_id", timeline.get_item("id")?))?;
    let tracks = rows(match lane {
        Lane::Voice => q.call_method1("in_", ("kind", vec!["audio", "sfx"]))?,
        _ => q.call_method1(
            "eq",
            (
                "kind",
                if lane == Lane::Video {
                    "video"
                } else {
                    "caption"
                },
            ),
        )?,
    })?;
    if !tracks.is_truthy()? {
        return skip(match lane {
            Lane::Voice => "no_audio_tracks",
            Lane::Video => "no_video_tracks",
            _ => "no_caption_tracks",
        });
    }
    let mut processed = 0;
    let mut synced = 0;
    let cols = if lane == Lane::Video {
        "id, beat_index, start_ms, duration_ms, artifact_id, attributes"
    } else {
        "id, beat_index, start_ms, duration_ms"
    };
    let mut process = |query: Obj<'p>, kind: Lane| -> PyResult<()> {
        let clips = rows(
            query
                .getattr("not_")?
                .call_method1("is_", ("beat_index", "null"))?,
        )?;
        processed += clips.len()?;
        let storage = if kind == Lane::Video {
            Some(_artifact_storage_by_id(client, &clips)?)
        } else {
            None
        };
        for clip in clips.try_iter()? {
            let clip = clip?;
            let changes = match &storage {
                Some(s) => _video_position_patch(&clip, &positions, s)?,
                None => patch(&clip, &positions, kind)?,
            };
            if let Some(change) = changes {
                table(client, "clip")?
                    .call_method1("update", (change,))?
                    .call_method1("eq", ("id", clip.get_item("id")?))?
                    .call_method0("execute")?;
                synced += 1;
            }
        }
        Ok(())
    };
    if lane == Lane::Voice {
        for t in tracks.try_iter()? {
            let t = t?;
            let kind = if t.get_item("kind")?.extract::<String>()? == "sfx" {
                Lane::Sfx
            } else {
                Lane::Voice
            };
            process(
                select(client, "clip", cols)?
                    .call_method1("eq", ("track_id", t.get_item("id")?))?,
                kind,
            )?;
        }
    } else {
        let ids = PyList::empty(py);
        for t in tracks.try_iter()? {
            ids.append(t?.get_item("id")?)?;
        }
        process(
            select(client, "clip", cols)?.call_method1("in_", ("track_id", ids))?,
            lane,
        )?;
    }
    let out = fields!(py;"synced"=>synced);
    if lane != Lane::Voice {
        out.set_item("total", processed)?;
    }
    Ok(out)
}
#[pyfunction]
fn sync_video_positions_from_markers<'p>(
    client: &Obj<'p>,
    run_id: &str,
) -> PyResult<Bound<'p, PyDict>> {
    sync(client, run_id, Lane::Video)
}
#[pyfunction]
fn sync_audio_positions_from_markers<'p>(
    client: &Obj<'p>,
    run_id: &str,
) -> PyResult<Bound<'p, PyDict>> {
    sync(client, run_id, Lane::Voice)
}
#[pyfunction]
fn sync_caption_positions_from_markers<'p>(
    client: &Obj<'p>,
    run_id: &str,
) -> PyResult<Bound<'p, PyDict>> {
    sync(client, run_id, Lane::Caption)
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {($($n:ident),*)=>{$(m.add_function(wrap_pyfunction!($n,m)?)?;)*};}
    add!(
        _beat_positions_from_markers,
        _artifact_storage_by_id,
        _video_position_patch,
        _visual_position_patch,
        _audio_position_patch,
        sync_video_positions_from_markers,
        sync_audio_positions_from_markers,
        sync_caption_positions_from_markers
    );
    Ok(())
}
