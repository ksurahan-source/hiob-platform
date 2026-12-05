use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList},
};
use std::collections::{BTreeMap, BTreeSet};
macro_rules! fields {
    ($py:expr; $($key:literal => $value:expr),* $(,)?)=>{{
        let d=PyDict::new($py);$(d.set_item($key,$value)?;)*d
    }};
}
mod overlays;
type Obj<'p> = Bound<'p, PyAny>;
fn data<'p>(query: Obj<'p>) -> PyResult<Obj<'p>> {
    query.call_method0("execute")?.getattr("data")
}
fn table<'p>(c: &Obj<'p>, name: &str) -> PyResult<Obj<'p>> {
    c.call_method1("table", (name,))
}
fn select<'p>(c: &Obj<'p>, name: &str, cols: &str) -> PyResult<Obj<'p>> {
    table(c, name)?.call_method1("select", (cols,))
}
fn optional_i(row: &Obj<'_>, k: &str, default: i64) -> PyResult<i64> {
    let val = row.call_method1("get", (k,))?;
    if val.is_truthy()? {
        int(&val)
    } else {
        Ok(default)
    }
}
fn int(v: &Obj<'_>) -> PyResult<i64> {
    v.py()
        .import("builtins")?
        .call_method1("int", (v,))?
        .extract()
}
fn invoke<'p>(client: &Obj<'p>, name: &str, kw: &Bound<'p, PyDict>) -> PyResult<Obj<'p>> {
    client
        .py()
        .import("hiob_platform.placement")?
        .call_method(name, (client,), Some(kw))
}
fn update(c: &Obj<'_>, name: &str, id: Obj<'_>, patch: &Bound<'_, PyDict>) -> PyResult<()> {
    table(c, name)?
        .call_method1("update", (patch,))?
        .call_method1("eq", ("id", id))?
        .call_method0("execute")?;
    Ok(())
}
#[pyfunction]
fn _next_artifact_version(client: &Obj<'_>, slot_id: &str) -> PyResult<i64> {
    let order = fields!(client.py();"desc"=>true);
    let rows = data(
        select(client, "artifact", "version")?
            .call_method1("eq", ("slot_id", slot_id))?
            .call_method("order", ("version",), Some(&order))?
            .call_method1("limit", (1,))?,
    )?;
    if rows.is_truthy()? {
        Ok(int(&rows.get_item(0)?.get_item("version")?)? + 1)
    } else {
        Ok(1)
    }
}
#[pyfunction(signature=(client,*,run_id,track,beat_index,start_ms,end_ms))]
fn _ensure_slot<'p>(
    client: &Obj<'p>,
    run_id: &str,
    track: &str,
    beat_index: i64,
    start_ms: i64,
    end_ms: i64,
) -> PyResult<Obj<'p>> {
    let lookup = select(client, "slot", "*")?
        .call_method1("eq", ("run_id", run_id))?
        .call_method1("eq", ("track", track))?
        .call_method1("eq", ("beat_index", beat_index))?
        .call_method1("limit", (1,))?;
    let rows = data(lookup)?;
    if rows.is_truthy()? {
        return rows.get_item(0);
    }
    let entry = fields!(client.py();"run_id"=>run_id,"track"=>track,"beat_index"=>beat_index,"start_ms"=>start_ms,"end_ms"=>end_ms);
    data(table(client, "slot")?.call_method1("insert", (entry,))?)?.get_item(0)
}
#[pyfunction(signature=(client,*,run_id,slot_id,item,reuse))]
fn _artifact_from_item<'p>(
    client: &Obj<'p>,
    run_id: &str,
    slot_id: &str,
    item: &Obj<'p>,
    reuse: &str,
) -> PyResult<Obj<'p>> {
    let py = client.py();
    let artifact_table = table(client, "artifact")?;
    let attrs = fields!(py;"placed_from_asset_library_item"=>item.call_method1("get",("id",))?,"source"=>"imported","reuse"=>reuse);
    let entry = fields!(py;"run_id"=>run_id,"slot_id"=>slot_id,"version"=>_next_artifact_version(client,slot_id)?,"source"=>"imported","storage"=>item.call_method1("get",("storage","supabase"))?,"attributes"=>attrs);
    for k in ["storage_key", "sha256", "mime"] {
        entry.set_item(k, item.get_item(k)?)?;
    }
    for k in ["bytes", "duration_ms", "width", "height"] {
        entry.set_item(k, item.call_method1("get", (k,))?)?;
    }
    data(artifact_table.call_method1("insert", (entry,))?)?.get_item(0)
}
#[pyfunction(signature=(ordered_beats,existing_by_beat,per,base_end,*,at_ms=None,mode="at_beat"))]
fn _resolve_placements<'p>(
    py: Python<'p>,
    ordered_beats: Vec<i64>,
    existing_by_beat: BTreeMap<i64, (i64, i64)>,
    per: i64,
    base_end: i64,
    at_ms: Option<i64>,
    mode: &str,
) -> PyResult<Bound<'p, PyList>> {
    let out = PyList::empty(py);
    let append = |b, s, d| -> PyResult<()> {
        out.append(fields!(py;"beat"=>b,"start_ms"=>s,"duration_ms"=>d))
    };
    if let Some(ms) = at_ms {
        append(*ordered_beats.first().unwrap_or(&0), ms, per)?;
        return Ok(out);
    }
    let mut cursor = base_end;
    for b in ordered_beats {
        if mode != "append" {
            if let Some(&(s, d)) = existing_by_beat.get(&b) {
                append(b, s, if d == 0 { per } else { d })?;
                continue;
            }
        }
        append(b, cursor, per)?;
        cursor += per;
    }
    Ok(out)
}

fn slot<'p>(
    client: &Obj<'p>,
    run_id: &str,
    track: &str,
    beat: i64,
    start: i64,
    duration: i64,
) -> PyResult<Obj<'p>> {
    invoke(
        client,
        "_ensure_slot",
        &fields!(client.py();"run_id"=>run_id,"track"=>track,"beat_index"=>beat,"start_ms"=>start,"end_ms"=>start+duration),
    )
}
fn artifact<'p>(
    client: &Obj<'p>,
    run_id: &str,
    slot: &Obj<'p>,
    item: &Obj<'p>,
    reuse: &str,
) -> PyResult<Obj<'p>> {
    invoke(
        client,
        "_artifact_from_item",
        &fields!(client.py();"run_id"=>run_id,"slot_id"=>slot.get_item("id")?,"item"=>item,"reuse"=>reuse),
    )
}
fn ensure_track<'p>(
    client: &Obj<'p>,
    timeline_id: Obj<'p>,
    kind: &str,
    label: &str,
    level: i64,
) -> PyResult<Obj<'p>> {
    invoke(
        client,
        "ensure_track",
        &fields!(client.py();"timeline_id"=>timeline_id,"kind"=>kind,"label"=>label,"ord"=>level,"z_index"=>level),
    )
}
#[pyfunction(signature=(client,*,run_id,item,beats,duration_ms,aspect,effects,reuse,attributes=None,mode="append",at_ms=None))]
#[allow(clippy::too_many_arguments)]
fn _place_media<'p>(
    client: &Obj<'p>,
    run_id: &str,
    item: &Obj<'p>,
    beats: Vec<i64>,
    duration_ms: Option<i64>,
    aspect: &str,
    effects: Option<&Obj<'p>>,
    reuse: &str,
    attributes: Option<&Obj<'p>>,
    mode: &str,
    at_ms: Option<i64>,
) -> PyResult<Obj<'p>> {
    let py = client.py();
    if beats.is_empty() && at_ms.is_none() {
        return Err(PyValueError::new_err(
            "beats must be a non-empty list (or at_ms given)",
        ));
    }
    if !item.call_method1("get", ("storage_key",))?.is_truthy()? {
        return Err(PyValueError::new_err("library item has no storage_key"));
    }
    let per = match duration_ms.filter(|v| *v != 0) {
        Some(n) => n,
        None => optional_i(item, "duration_ms", 4000)?,
    };
    let ordered: Vec<_> = beats
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let timeline = invoke(
        client,
        "ensure_timeline",
        &fields!(py;"run_id"=>run_id,"duration_ms"=>per*(ordered.len().max(1) as i64),"aspect"=>aspect),
    )?;
    let track = ensure_track(client, timeline.get_item("id")?, "video", "Video", 0)?;
    let rows = data(
        select(client, "clip", "start_ms, duration_ms, beat_index")?
            .call_method1("eq", ("track_id", track.get_item("id")?))?,
    )?;
    let mut base: Option<i64> = None;
    let mut wins = BTreeMap::new();
    if rows.is_truthy()? {
        for c in rows.try_iter()? {
            let c = c?;
            let s = int(&c.get_item("start_ms")?)?;
            let d = optional_i(&c, "duration_ms", 0)?;
            base = Some(base.unwrap_or(i64::MIN).max(s + d));
            let b = c.call_method1("get", ("beat_index",))?;
            if !b.is_none() {
                wins.insert(int(&b)?, (s, if d == 0 { per } else { d }));
            }
        }
    }
    let base = base.unwrap_or(0);
    let placements = py.import("hiob_platform.placement")?.call_method(
        "_resolve_placements",
        (&ordered, wins, per, base),
        Some(&fields!(py;"at_ms"=>at_ms,"mode"=>mode)),
    )?;
    if !placements.is_truthy()? {
        return Err(PyValueError::new_err("no placements resolved"));
    }
    let first = placements.get_item(0)?;
    let first_start = int(&first.get_item("start_ms")?)?;
    let first_slot = slot(
        client,
        run_id,
        "visual",
        int(&first.get_item("beat")?)?,
        first_start,
        int(&first.get_item("duration_ms")?)?,
    )?;
    let art = artifact(client, run_id, &first_slot, item, reuse)?;
    let id = art.get_item("id")?;
    let clips = PyList::empty(py);
    let mut end = i64::MIN;
    for p in placements.try_iter()? {
        let p = p?;
        let b = int(&p.get_item("beat")?)?;
        let s = int(&p.get_item("start_ms")?)?;
        let d = int(&p.get_item("duration_ms")?)?;
        let dest = slot(client, run_id, "visual", b, s, d)?;
        update(
            client,
            "slot",
            dest.get_item("id")?,
            &fields!(py;"current_artifact_id"=>&id),
        )?;
        let clip = invoke(
            client,
            "create_clip",
            &fields!(py;"track_id"=>track.get_item("id")?,"artifact_id"=>&id,"start_ms"=>s,"duration_ms"=>d,"beat_index"=>b,"effects"=>effects,"attributes"=>attributes),
        )?;
        clips.append(clip.get_item("id")?)?;
        end = end.max(s + d);
    }
    if end > optional_i(&timeline, "duration_ms", 0)? {
        update(
            client,
            "timeline",
            timeline.get_item("id")?,
            &fields!(py;"duration_ms"=>end),
        )?;
    }
    Ok(fields!(py;"run_id"=>run_id,"timeline_id"=>timeline.get_item("id")?,"track_id"=>track.get_item("id")?,"artifact_id"=>id,"storage_key"=>item.get_item("storage_key")?,"beats"=>ordered,"clip_ids"=>clips,"per_clip_ms"=>per,"start_ms"=>first_start,"end_ms"=>end).into_any())
}
#[pymodule]
fn placement(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr("__name__", "hiob_platform.placement")?;
    let py = m.py();
    m.add("Client", py.import("supabase")?.getattr("Client")?)?;
    m.add("_DEFAULT_CLIP_MS", 4000)?;
    let team = py.import("hiob_platform.team")?;
    for name in ["create_clip", "ensure_track", "ensure_timeline"] {
        m.add(name, team.getattr(name)?)?;
    }
    m.add_function(wrap_pyfunction!(_next_artifact_version, m)?)?;
    m.add_function(wrap_pyfunction!(_ensure_slot, m)?)?;
    m.add_function(wrap_pyfunction!(_artifact_from_item, m)?)?;
    m.add_function(wrap_pyfunction!(_resolve_placements, m)?)?;
    m.add_function(wrap_pyfunction!(_place_media, m)?)?;
    overlays::register(m)
}
