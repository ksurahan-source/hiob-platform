use super::repack::get_num;
use super::repack_io::{rows, select};
use super::*;
use pyo3::types::PyList;
use std::collections::{BTreeMap, BTreeSet};
type Entry = (i64, String, String);
pub(super) fn video_tracks<'p>(
    client: &Obj<'p>,
    run_id: &str,
) -> PyResult<Result<Bound<'p, PyList>, &'static str>> {
    let timeline = rows(
        select(client, "timeline", "id")?
            .call_method1("eq", ("run_id", run_id))?
            .call_method1("limit", (1,))?,
    )?;
    if !timeline.is_truthy()? {
        return Ok(Err("no timeline"));
    }
    let tracks = rows(
        select(client, "timeline_track", "id")?
            .call_method1("eq", ("timeline_id", timeline.get_item(0)?.get_item("id")?))?
            .call_method1("eq", ("kind", "video"))?,
    )?;
    let ids = PyList::empty(client.py());
    for t in tracks.try_iter()? {
        ids.append(t?.get_item("id")?)?;
    }
    if ids.is_empty() {
        Ok(Err("no video track"))
    } else {
        Ok(Ok(ids))
    }
}
#[pyfunction]
fn _video_clips_by_beat<'p>(clips: &Obj<'p>) -> PyResult<Bound<'p, PyDict>> {
    let out = PyDict::new(clips.py());
    for row in clips.try_iter()? {
        let row = row?;
        if !row.call_method1("get", ("beat_index",))?.is_none()
            && row.call_method1("get", ("artifact_id",))?.is_truthy()?
        {
            out.set_item(get_num(&row, "beat_index")?, row)?;
        }
    }
    Ok(out)
}
#[pyfunction]
fn _scene_entries(
    clips_by_beat: &Bound<'_, PyDict>,
    persona_by_artifact: BTreeMap<String, String>,
) -> PyResult<Vec<Entry>> {
    let mut entries = Vec::new();
    for (beat, clip) in clips_by_beat.iter() {
        let beat = beat.extract()?;
        let id = clip.get_item("artifact_id")?.extract::<String>()?;
        let persona = persona_by_artifact
            .get(&id)
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("_solo_{beat}"));
        entries.push((beat, persona, id));
    }
    entries.sort_by_key(|e| e.0);
    Ok(entries)
}
#[pyfunction]
fn _group_consecutive_scenes(entries: Vec<Entry>) -> Vec<Vec<Entry>> {
    let mut out: Vec<Vec<Entry>> = Vec::new();
    for entry in entries {
        if let Some(previous) = out.last_mut() {
            if previous.last().is_some_and(|e| {
                e.0 + 1 == entry.0 && e.1 == entry.1 && !entry.1.starts_with("_solo_")
            }) {
                previous.push(entry);
                continue;
            }
        }
        out.push(vec![entry]);
    }
    out
}
fn set_image(client: &Obj<'_>, clip: &Obj<'_>, id: &str) -> PyResult<bool> {
    if clip.call_method1("get", ("artifact_id",))?.eq(id)? {
        return Ok(false);
    }
    let patch = fields!(client.py();"artifact_id"=>id,"updated_at"=>"now()");
    table(client, "clip")?
        .call_method1("update", (patch,))?
        .call_method1("eq", ("id", clip.get_item("id")?))?
        .call_method0("execute")?;
    Ok(true)
}
#[pyfunction]
fn _hold_scene_followers(
    client: &Obj<'_>,
    scenes: Vec<Vec<Entry>>,
    clips_by_beat: &Obj<'_>,
) -> PyResult<(usize, usize)> {
    let (mut multi, mut held) = (0, 0);
    for scene in scenes.into_iter().filter(|s| s.len() > 1) {
        multi += 1;
        let first = &scene[0].2;
        for (beat, _, _) in &scene[1..] {
            held += usize::from(set_image(client, &clips_by_beat.get_item(*beat)?, first)?);
        }
    }
    Ok((multi, held))
}
#[pyfunction]
fn group_scenes_hold_image<'p>(client: &Obj<'p>, run_id: &str) -> PyResult<Bound<'p, PyDict>> {
    let py = client.py();
    let ids = match video_tracks(client, run_id)? {
        Ok(ids) => ids,
        Err(reason) => return Ok(fields!(py;"scenes"=>0,"skipped"=>reason)),
    };
    let clips = rows(
        select(client, "clip", "id, beat_index, artifact_id")?
            .call_method1("eq", ("track_id", ids.get_item(0)?))?
            .call_method1("order", ("beat_index",))?,
    )?;
    let by_beat = _video_clips_by_beat(&clips)?;
    if by_beat.is_empty() {
        return Ok(fields!(py;"scenes"=>0,"skipped"=>"no video clips with images"));
    }
    let mut image_ids = BTreeSet::new();
    for (_, clip) in by_beat.iter() {
        image_ids.insert(clip.get_item("artifact_id")?.extract::<String>()?);
    }
    let hits = rows(
        select(client, "artifact", "id, attributes")?
            .call_method1("in_", ("id", Vec::from_iter(image_ids)))?,
    )?;
    let mut personas = BTreeMap::new();
    for row in hits.try_iter()? {
        let row = row?;
        let attrs = row.call_method1("get", ("attributes",))?;
        if attrs.is_truthy()? {
            let persona = attrs.call_method1("get", ("persona_id",))?;
            if persona.is_truthy()? {
                personas.insert(
                    row.get_item("id")?.extract()?,
                    persona.str()?.to_str()?.trim().into(),
                );
            }
        }
    }
    let scenes = _group_consecutive_scenes(_scene_entries(&by_beat, personas)?);
    let count = scenes.len();
    let (multi, held) = _hold_scene_followers(client, scenes, &by_beat)?;
    Ok(
        fields!(py;"scenes"=>count,"multi_beat_scenes"=>multi,"held_beats"=>held,"total_beats"=>by_beat.len()),
    )
}
#[pyfunction]
fn point_clips_to_own_beat_image<'p>(
    client: &Obj<'p>,
    run_id: &str,
) -> PyResult<Bound<'p, PyDict>> {
    let py = client.py();
    let ids = match video_tracks(client, run_id)? {
        Ok(ids) => ids,
        Err(reason) => return Ok(fields!(py;"repointed"=>0,"skipped"=>reason)),
    };
    let slots = rows(
        select(client, "slot", "beat_index, current_artifact_id")?
            .call_method1("eq", ("run_id", run_id))?
            .call_method1("eq", ("track", "visual"))?
            .call_method1("filter", ("current_artifact_id", "not.is", "null"))?,
    )?;
    let mut images = BTreeMap::new();
    for s in slots.try_iter()? {
        let s = s?;
        let id = s.call_method1("get", ("current_artifact_id",))?;
        if !s.call_method1("get", ("beat_index",))?.is_none() && id.is_truthy()? {
            images.insert(get_num(&s, "beat_index")?, id.extract::<String>()?);
        }
    }
    if images.is_empty() {
        return Ok(fields!(py;"repointed"=>0,"skipped"=>"no visual slot images"));
    }
    let clips = rows(
        select(client, "clip", "id, beat_index, artifact_id")?
            .call_method1("in_", ("track_id", ids))?,
    )?;
    let mut distinct = BTreeSet::new();
    let mut count = 0;
    for c in clips.try_iter()? {
        let c = c?;
        if c.call_method1("get", ("beat_index",))?.is_none() {
            continue;
        }
        let beat = get_num(&c, "beat_index")?;
        if let Some(image) = images.get(&beat) {
            distinct.insert(beat);
            count += usize::from(set_image(client, &c, image)?);
        }
    }
    Ok(
        fields!(py;"repointed"=>count,"beats_with_image"=>distinct.len(),"total_video_clips"=>clips.len()?),
    )
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {($($n:ident),*)=>{$(m.add_function(wrap_pyfunction!($n,m)?)?;)*};}
    add!(
        _video_clips_by_beat,
        _scene_entries,
        _group_consecutive_scenes,
        _hold_scene_followers,
        group_scenes_hold_image,
        point_clips_to_own_beat_image
    );
    Ok(())
}
