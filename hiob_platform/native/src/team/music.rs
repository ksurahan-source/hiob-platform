use super::repack::get_num;
use super::repack_io::{rows, select};
use super::*;
use pyo3::types::PyList;
#[pyfunction]
fn _append_music_loops(client: &Obj<'_>, last: &Obj<'_>, video_end: i64) -> PyResult<(usize, i64)> {
    let py = client.py();
    let duration = get_num(last, "duration_ms")?;
    let mut end = get_num(last, "start_ms")? + duration;
    let unit = duration.max(1000);
    let mut count = 0;
    while video_end - end > 500 && count < 8 {
        let length = (video_end - end).min(unit);
        let transforms = last.call_method1("get", ("transforms",))?;
        let transforms = if transforms.is_truthy()? {
            transforms
        } else {
            fields!(py;"x"=>0,"y"=>0,"scale"=>1,"rotation"=>0,"opacity"=>1).into_any()
        };
        let fx = last.call_method1("get", ("effects",))?;
        let fx = if fx.is_truthy()? {
            fx
        } else {
            PyList::empty(py).into_any()
        };
        let attrs = fields!(py;"looped"=>true,"loop_of"=>last.get_item("id")?);
        let payload = fields!(py;"track_id"=>last.get_item("track_id")?,"artifact_id"=>last.get_item("artifact_id")?,"start_ms"=>end,"duration_ms"=>length,"in_ms"=>0,"beat_index"=>py.None(),"transforms"=>transforms,"effects"=>fx,"attributes"=>attrs);
        table(client, "clip")?
            .call_method1("insert", (payload,))?
            .call_method0("execute")?;
        end += length;
        count += 1;
    }
    Ok((count, end))
}
#[pyfunction]
fn extend_music_to_cover<'p>(client: &Obj<'p>, run_id: &str) -> PyResult<Bound<'p, PyDict>> {
    let py = client.py();
    let skip = |reason: &str| -> PyResult<Bound<'p, PyDict>> {
        Ok(fields!(py;"looped"=>0,"skipped"=>reason))
    };
    let tl = rows(
        select(client, "timeline", "id")?
            .call_method1("eq", ("run_id", run_id))?
            .call_method1("limit", (1,))?,
    )?;
    if !tl.is_truthy()? {
        return skip("no_timeline");
    }
    let tracks = rows(
        select(client, "timeline_track", "id, kind")?
            .call_method1("eq", ("timeline_id", tl.get_item(0)?.get_item("id")?))?,
    )?;
    let video = PyList::empty(py);
    let music = PyList::empty(py);
    for track in tracks.try_iter()? {
        let t = track?;
        match t.get_item("kind")?.extract::<String>()?.as_str() {
            "video" => video.append(t.get_item("id")?)?,
            "music" => music.append(t.get_item("id")?)?,
            _ => {}
        }
    }
    if video.is_empty() || music.is_empty() {
        return skip("no_tracks");
    }
    let mut end = 0;
    for clip in rows(
        select(client, "clip", "start_ms, duration_ms")?
            .call_method1("in_", ("track_id", video))?,
    )?
    .try_iter()?
    {
        let c = clip?;
        end = end.max(get_num(&c, "start_ms")? + get_num(&c, "duration_ms")?);
    }
    let clips = rows(
        select(
            client,
            "clip",
            "id, track_id, artifact_id, start_ms, duration_ms, transforms, effects",
        )?
        .call_method1("in_", ("track_id", music))?
        .call_method1("order", ("start_ms",))?,
    )?;
    if !clips.is_truthy()? || end == 0 {
        return skip("no_music_or_video");
    }
    let (looped, music_end) = _append_music_loops(client, &clips.get_item(clips.len()? - 1)?, end)?;
    Ok(fields!(py;"looped"=>looped,"video_end"=>end,"music_end"=>music_end))
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_append_music_loops, m)?)?;
    m.add_function(wrap_pyfunction!(extend_music_to_cover, m)?)
}
