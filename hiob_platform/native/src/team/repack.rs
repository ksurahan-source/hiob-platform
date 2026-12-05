use super::*;
use pyo3::types::PyList;

pub(super) fn config(py: Python<'_>, name: &str) -> PyResult<i64> {
    py.import("hiob_platform.team")?.getattr(name)?.extract()
}
pub(super) fn get_num(row: &Obj<'_>, key: &str) -> PyResult<i64> {
    let value = row.call_method1("get", (key,))?;
    if value.is_truthy()? {
        row.py()
            .import("builtins")?
            .call_method1("int", (value,))?
            .extract()
    } else {
        Ok(0)
    }
}
#[pyfunction(signature=(scene_type,voiced=true))]
fn _scene_breath_ms(py: Python<'_>, scene_type: Option<&str>, voiced: bool) -> PyResult<i64> {
    if !voiced {
        return Ok(0);
    }
    let team = py.import("hiob_platform.team")?;
    team.getattr("_SCENE_BREATH_MS")?
        .call_method1(
            "get",
            (
                scene_type.unwrap_or("").to_lowercase(),
                team.getattr("_SCENE_BREATH_DEFAULT_MS")?,
            ),
        )?
        .extract()
}
#[pyfunction]
fn _beat_duration_ms(py: Python<'_>, audio_ms: i64) -> PyResult<i64> {
    let min = config(py, "_REPACK_MIN_MS")?;
    if audio_ms <= 0 {
        return Ok(min);
    }
    Ok(min.max(audio_ms + config(py, "_BEAT_PAD_MS")?))
}
fn are_packed(rows: &Obj<'_>, skip_first: bool) -> PyResult<bool> {
    let grid = config(rows.py(), "_BEAT_MS")?;
    for row in rows.try_iter()? {
        let row = row?;
        if row.call_method1("get", ("beat_index",))?.is_none() {
            continue;
        }
        let beat = get_num(&row, "beat_index")?;
        if (!skip_first || beat >= 1) && get_num(&row, "start_ms")? != beat * grid {
            return Ok(true);
        }
    }
    Ok(false)
}
#[pyfunction]
pub(super) fn _clips_are_packed(sample: &Obj<'_>) -> PyResult<bool> {
    are_packed(sample, true)
}
#[pyfunction]
pub(super) fn _slots_are_packed(slots: &Obj<'_>) -> PyResult<bool> {
    are_packed(slots, false)
}

#[pyfunction]
pub(super) fn _partition_repack_tracks<'p>(
    tracks: &Obj<'p>,
) -> PyResult<(Bound<'p, PyDict>, Bound<'p, PyDict>)> {
    let py = tracks.py();
    let aligned = PyDict::new(py);
    for k in ["audio", "video", "caption"] {
        aligned.set_item(k, PyList::empty(py))?;
    }
    let singleton = PyDict::new(py);
    for track in tracks.try_iter()? {
        let track = track?;
        let kind = track.get_item("kind")?;
        let id = track.get_item("id")?;
        if let Some(list) = aligned.get_item(&kind)? {
            list.call_method1("append", (id,))?;
        } else {
            singleton.set_item(kind, id)?;
        }
    }
    Ok((aligned, singleton))
}

#[pyfunction]
pub(super) fn _build_repack_plan<'p>(
    slots: &Obj<'p>,
    durations: &Obj<'p>,
    scene_types: &Obj<'p>,
) -> PyResult<(Bound<'p, PyList>, i64)> {
    let py = slots.py();
    let (mut cursor, mut previous_voiced) = (0i64, false);
    let plan = PyList::empty(py);
    let overlap = config(py, "_VOICE_OVERLAP_MS")?;
    let floor = config(py, "_MIN_SCENE_MS")?;
    let grid = config(py, "_BEAT_MS")?;
    for slot in slots.try_iter()? {
        let slot = slot?;
        if slot.call_method1("get", ("beat_index",))?.is_none() {
            continue;
        }
        let beat = get_num(&slot, "beat_index")?;
        let artifact = slot.call_method1("get", ("current_artifact_id",))?;
        let audio = if artifact.is_truthy()? {
            durations
                .call_method1("get", (artifact, 0))?
                .extract::<i64>()?
        } else {
            0
        };
        let voiced = audio > 0;
        let scene = scene_types
            .call_method1("get", (beat, ""))?
            .extract::<Option<String>>()?;
        let length =
            _beat_duration_ms(py, audio)? + _scene_breath_ms(py, scene.as_deref(), voiced)?;
        let start = (cursor
            - if previous_voiced && voiced {
                overlap
            } else {
                0
            })
        .max(0);
        let original = get_num(&slot, "start_ms")?;
        plan.append(fields!(py;"beat"=>beat,"old_start_ms"=>if original==0{beat*grid}else{original},"new_start_ms"=>start,"new_duration_ms"=>length))?;
        cursor = start + (floor + overlap).max(length);
        previous_voiced = voiced;
    }
    Ok((plan, cursor))
}
#[pyfunction]
pub(super) fn _add_visual_windows(plan: &Bound<'_, PyList>) -> PyResult<()> {
    let floor = config(plan.py(), "_MIN_SCENE_MS")?;
    for (i, entry) in plan.iter().enumerate() {
        let start = entry.get_item("new_start_ms")?.extract::<i64>()?;
        let length = if i + 1 < plan.len() {
            plan.get_item(i + 1)?
                .get_item("new_start_ms")?
                .extract::<i64>()?
                - start
        } else {
            entry.get_item("new_duration_ms")?.extract()?
        };
        entry.set_item("visual_duration_ms", floor.max(length))?;
    }
    Ok(())
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {($($n:ident),*)=>{$(m.add_function(wrap_pyfunction!($n,m)?)?;)*};}
    add!(
        _scene_breath_ms,
        _beat_duration_ms,
        _clips_are_packed,
        _slots_are_packed,
        _partition_repack_tracks,
        _build_repack_plan,
        _add_visual_windows
    );
    Ok(())
}
