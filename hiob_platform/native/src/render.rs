use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PySet, PyTuple},
};

#[pyfunction]
fn _load_slots<'p>(client: &Bound<'p, PyAny>, run_id: &str) -> PyResult<Bound<'p, PyAny>> {
    let data = client
        .call_method1("table", ("slot",))?
        .call_method1("select", ("id, track, beat_index, current_artifact_id",))?
        .call_method1("eq", ("run_id", run_id))?
        .call_method0("execute")?
        .getattr("data")?;
    Ok(if data.is_truthy()? {
        data
    } else {
        PyList::empty(client.py()).into_any()
    })
}

#[pyfunction(signature=(client,run_id,*,require_voice_per_beat=true,require_caption_per_beat=false))]
fn check_run_render_ready<'p>(
    client: &Bound<'p, PyAny>,
    run_id: &str,
    require_voice_per_beat: bool,
    require_caption_per_beat: bool,
) -> PyResult<Bound<'p, PyAny>> {
    let py = client.py();
    let module = py.import("hiob_platform.render_gate")?;
    let slots = module.call_method1("_load_slots", (client, run_id))?;
    let beats = PySet::empty(py)?;
    let voice = PySet::empty(py)?;
    let visual = PySet::empty(py)?;
    let caption = PySet::empty(py)?;
    let mut music = false;
    let mut violations = Vec::new();
    let mut warnings = Vec::new();
    for row in slots.try_iter()? {
        let row = row?;
        let index = row.call_method1("get", ("beat_index",))?;
        let track = row.call_method1("get", ("track",))?;
        let present = row
            .call_method1("get", ("current_artifact_id",))?
            .is_truthy()?;
        if present && track.eq("music")? {
            music = true;
        }
        if index.is_none() {
            continue;
        }
        beats.add(&index)?;
        if !present {
            continue;
        }
        if module.getattr("VOICE_TRACKS")?.contains(&track)? {
            voice.add(&index)?;
        }
        if module.getattr("VISUAL_TRACKS")?.contains(&track)? {
            visual.add(&index)?;
        }
        if track.eq(module.getattr("CAPTION_TRACK")?)? {
            caption.add(&index)?;
        }
    }
    if !slots.is_truthy()? {
        violations.push(format!("run {run_id} slot 0개"));
    } else if beats.is_empty() {
        violations.push("beat_index 있는 slot 0개".into());
    } else {
        let missing = |set: &Bound<'p, PySet>| -> PyResult<Option<String>> {
            let diff = beats.call_method1("difference", (set,))?;
            if !diff.is_truthy()? {
                return Ok(None);
            }
            Ok(Some(
                py.import("builtins")?
                    .call_method1("sorted", (diff,))?
                    .str()?
                    .to_str()?
                    .into(),
            ))
        };
        if require_voice_per_beat {
            if let Some(ids) = missing(&voice)? {
                violations.push(format!("P1 보이스 미결박 비트 {ids} (음소거 위험)"));
            }
        }
        if let Some(ids) = missing(&visual)? {
            violations.push(format!("비주얼 미결박 비트 {ids}"));
        }
        if require_caption_per_beat {
            if let Some(ids) = missing(&caption)? {
                warnings.push(format!("P13 자막 미결박 비트 {ids} (dead air 위험)"));
            }
        }
        if !music {
            warnings.push("음악 트랙 없음".into());
        }
    }
    module.call_method1(
        "RenderReadiness",
        (
            violations.is_empty(),
            PyTuple::new(py, violations)?,
            PyTuple::new(py, warnings)?,
        ),
    )
}

#[pymodule]
fn render_gate(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr("__name__", "hiob_platform.render_gate")?;
    let py = m.py();
    m.add("VOICE_TRACKS", PySet::new(py, ["voiceover", "voice"])?)?;
    m.add("VISUAL_TRACKS", PySet::new(py, ["visual"])?)?;
    m.add("CAPTION_TRACK", "caption")?;
    m.add("SFX_TRACK", "sfx")?;
    let fields = PyList::empty(py);
    let builtin = py.import("builtins")?;
    let strings = builtin
        .getattr("tuple")?
        .get_item((builtin.getattr("str")?, builtin.getattr("Ellipsis")?))?;
    fields.append(("ok", builtin.getattr("bool")?))?;
    for name in ["violations", "warnings"] {
        fields.append((name, &strings, PyTuple::empty(py)))?;
    }
    let options = PyDict::new(py);
    options.set_item("frozen", true)?;
    let namespace = PyDict::new(py);
    namespace.set_item("__module__", "hiob_platform.render_gate")?;
    options.set_item("namespace", namespace)?;
    m.add(
        "RenderReadiness",
        py.import("dataclasses")?.call_method(
            "make_dataclass",
            ("RenderReadiness", fields),
            Some(&options),
        )?,
    )?;
    m.add_function(wrap_pyfunction!(_load_slots, m)?)?;
    m.add_function(wrap_pyfunction!(check_run_render_ready, m)?)
}
