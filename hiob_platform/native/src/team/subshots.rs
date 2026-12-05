use super::repack::{config, get_num};
use super::repack_io::{rows, select};
use super::*;
use pyo3::types::{PyList, PyTuple};
type Dict<'p> = Bound<'p, PyDict>;
type List<'p> = Bound<'p, PyList>;
#[pyfunction]
fn _subshot_count(py: Python<'_>, duration_ms: i64) -> PyResult<i64> {
    if duration_ms < config(py, "_SUBSHOT_MIN_SPLIT_MS")? {
        return Ok(1);
    }
    let target = config(py, "_SUBSHOT_TARGET_MS")?;
    let cap = config(py, "_SUBSHOT_MAX")?;
    let floor = config(py, "_SUBSHOT_MIN_PIECE_MS")?;
    let n = ((duration_ms as f64 / target as f64).round_ties_even() as i64)
        .min(cap)
        .max(2);
    Ok(if floor > 0 {
        n.min(duration_ms / floor).max(1)
    } else {
        n
    })
}
#[pyfunction(signature=(start_ms,duration_ms,*,product=false))]
fn _plan_subshots(
    py: Python<'_>,
    start_ms: i64,
    duration_ms: i64,
    product: bool,
) -> PyResult<List<'_>> {
    let out = PyList::empty(py);
    let n = _subshot_count(py, duration_ms)?;
    if n < 2 {
        return Ok(out);
    }
    let ladder = py.import("hiob_platform.team")?.getattr(if product {
        "_SHOT_LADDER_PRODUCT"
    } else {
        "_SHOT_LADDER"
    })?;
    let base = duration_ms / n;
    for i in 0..n {
        let f = ladder.get_item(i as usize % ladder.len()?)?;
        let frame = fields!(py;"x"=>f.get_item("x")?,"y"=>f.get_item("y")?,"scale"=>f.get_item("scale")?,"rotation"=>0,"opacity"=>1);
        out.append(fields!(py;"index"=>i,"start_ms"=>start_ms+i*base,"duration_ms"=>if i+1==n{duration_ms-i*base}else{base},"shot_size"=>f.get_item("shot_size")?,"transforms"=>frame))?;
    }
    Ok(out)
}
#[pyfunction]
fn _planned_clip_subshots<'p>(clip: &Obj<'p>) -> PyResult<Option<(i64, Dict<'p>, List<'p>)>> {
    if clip.call_method1("get", ("beat_index",))?.is_none() {
        return Ok(None);
    }
    let attrs = clip.call_method1("get", ("attributes",))?;
    let attrs = if attrs.is_truthy()? {
        attrs.cast::<PyDict>()?.copy()?
    } else {
        PyDict::new(clip.py())
    };
    if attrs.call_method1("get", ("subshot_count",))?.is_truthy()? {
        return Ok(None);
    }
    let text = |k: &str| -> PyResult<String> {
        let v = attrs.call_method1("get", (k,))?;
        Ok(if v.is_truthy()? {
            v.str()?.to_str()?.to_lowercase()
        } else {
            String::new()
        })
    };
    let product = matches!(text("scene_type")?.as_str(), "product" | "proof")
        || text("render_mode")? == "social_proof";
    let pieces = _plan_subshots(
        clip.py(),
        get_num(clip, "start_ms")?,
        get_num(clip, "duration_ms")?,
        product,
    )?;
    Ok(if pieces.is_empty() {
        None
    } else {
        Some((get_num(clip, "beat_index")?, attrs, pieces))
    })
}
#[pyfunction]
fn _subshot_attributes<'p>(
    attributes: &Dict<'p>,
    piece: &Obj<'p>,
    count: usize,
    beat: i64,
) -> PyResult<Dict<'p>> {
    let out = attributes.copy()?;
    out.set_item("subshot_count", count)?;
    out.set_item("subshot_index", piece.get_item("index")?)?;
    out.set_item("subshot_shot_size", piece.get_item("shot_size")?)?;
    out.set_item("subshot_of_beat", beat)?;
    Ok(out)
}
#[pyfunction]
fn _materialize_subshots<'p>(
    client: &Obj<'p>,
    clip: &Obj<'p>,
    beat: i64,
    attributes: &Dict<'p>,
    pieces: &List<'p>,
) -> PyResult<usize> {
    let py = client.py();
    let first = pieces.get_item(0)?;
    let patch = fields!(py;"duration_ms"=>first.get_item("duration_ms")?,"transforms"=>first.get_item("transforms")?,"attributes"=>_subshot_attributes(attributes,&first,pieces.len(),beat)?,"updated_at"=>"now()");
    table(client, "clip")?
        .call_method1("update", (patch,))?
        .call_method1("eq", ("id", clip.get_item("id")?))?
        .call_method0("execute")?;
    for p in pieces.iter().skip(1) {
        let payload = fields!(py;"track_id"=>clip.get_item("track_id")?,"start_ms"=>p.get_item("start_ms")?,"duration_ms"=>p.get_item("duration_ms")?,"in_ms"=>get_num(clip,"in_ms")?,"transforms"=>p.get_item("transforms")?,"beat_index"=>py.None(),"attributes"=>_subshot_attributes(attributes,&p,pieces.len(),beat)?);
        for k in ["artifact_id", "out_ms", "text_content"] {
            payload.set_item(k, clip.call_method1("get", (k,))?)?;
        }
        for k in ["effects", "keyframes"] {
            let v = clip.call_method1("get", (k,))?;
            payload.set_item(
                k,
                if v.is_truthy()? {
                    v
                } else {
                    PyList::empty(py).into_any()
                },
            )?;
        }
        table(client, "clip")?
            .call_method1("insert", (payload,))?
            .call_method0("execute")?;
    }
    Ok(pieces.len() - 1)
}
#[pyfunction]
fn split_long_beats_into_subshots<'p>(client: &Obj<'p>, run_id: &str) -> PyResult<Dict<'p>> {
    let py = client.py();
    let ids = match super::scenes::video_tracks(client, run_id)? {
        Ok(ids) => ids,
        Err(reason) => return Ok(fields!(py;"split_beats"=>0,"skipped"=>reason)),
    };
    let clips=rows(select(client,"clip","id, track_id, beat_index, start_ms, duration_ms, artifact_id, in_ms, out_ms, transforms, effects, keyframes, text_content, attributes")?.call_method1("in_",("track_id",ids))?.call_method1("order",("start_ms",))?)?;
    let (mut splits, mut inserted) = (0, 0);
    for c in clips.try_iter()? {
        let c = c?;
        if let Some((beat, attrs, pieces)) = _planned_clip_subshots(&c)? {
            inserted += _materialize_subshots(client, &c, beat, &attrs, &pieces)?;
            splits += 1;
        }
    }
    Ok(
        fields!(py;"split_beats"=>splits,"inserted_subshots"=>inserted,"total_video_clips"=>clips.len()?),
    )
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {($($n:ident),*)=>{$(m.add_function(wrap_pyfunction!($n,m)?)?;)*};}
    add!(
        _subshot_count,
        _plan_subshots,
        _planned_clip_subshots,
        _subshot_attributes,
        _materialize_subshots,
        split_long_beats_into_subshots
    );
    let py = m.py();
    for (name, frames) in [
        (
            "_SHOT_LADDER",
            [
                ("wide", 1.06, 0.0, 0.0),
                ("medium", 1.34, -0.10, -0.16),
                ("close", 1.66, 0.08, -0.26),
                ("detail", 1.92, -0.06, 0.14),
            ],
        ),
        (
            "_SHOT_LADDER_PRODUCT",
            [
                ("medium", 1.30, 0.0, -0.06),
                ("macro", 1.95, 0.05, 0.18),
                ("close", 1.62, -0.08, -0.20),
                ("wide", 1.10, 0.0, 0.0),
            ],
        ),
    ] {
        let mut ladder = Vec::new();
        for (shot, scale, x, y) in frames {
            ladder.push(fields!(py;"shot_size"=>shot,"scale"=>scale,"x"=>x,"y"=>y));
        }
        m.add(name, PyTuple::new(py, ladder)?)?;
    }
    Ok(())
}
