use pyo3::{
    exceptions::PyException,
    prelude::*,
    types::{PyDict, PyList},
};
type Obj<'p> = Bound<'p, PyAny>;
macro_rules! fields { ($py:expr; $($key:literal=>$value:expr),* $(,)?) => {{let d=PyDict::new($py);$(d.set_item($key,$value)?;)*d}}; }
mod extract;
mod writers;
fn recover<T>(py: Python<'_>, value: PyResult<T>) -> PyResult<Option<T>> {
    match value {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.is_instance_of::<PyException>(py) => Ok(None),
        Err(e) => Err(e),
    }
}
fn modref(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.import("hiob_platform.role_artifacts")
}
fn textval(d: &Obj<'_>, key: &str) -> PyResult<String> {
    let val = d.call_method1("get", (key,))?;
    if val.is_truthy()? {
        Ok(val.str()?.to_str()?.trim().into())
    } else {
        Ok(String::new())
    }
}
#[pyfunction]
fn _expected_artifact<'p>(item: &Obj<'p>) -> PyResult<Obj<'p>> {
    let py = item.py();
    if !item.is_instance_of::<PyDict>() {
        return Ok(py.None().into_bound(py));
    }
    let role = textval(item, "role")?;
    let cat = textval(item, "category")?;
    if role.is_empty() && cat.is_empty() {
        return Ok(py.None().into_bound(py));
    }
    let val = item.call_method1("get", ("count",))?;
    let count = if val.is_none() {
        1
    } else {
        recover(py, py.import("builtins")?.call_method1("int", (val,)))?
            .map(|v| v.extract::<i64>())
            .transpose()?
            .unwrap_or(1)
            .max(1)
    };
    Ok(fields!(py;"role"=>(!role.is_empty()).then_some(role),"category"=>(!cat.is_empty()).then_some(cat),"count"=>count).into_any())
}
#[pyfunction]
fn expected_artifacts_from_team_leader<'p>(
    team_leader_output: &Obj<'p>,
) -> PyResult<Bound<'p, PyList>> {
    let list = PyList::empty(team_leader_output.py());
    if team_leader_output.is_truthy()? {
        if let Ok(items) = team_leader_output
            .call_method1("get", ("expected_artifacts",))?
            .cast_into::<PyList>()
        {
            for item in items.iter() {
                let rule = _expected_artifact(&item)?;
                if !rule.is_none() {
                    list.append(rule)?;
                }
            }
        }
    }
    Ok(list)
}
fn bump(map: &Bound<'_, PyDict>, k: &Obj<'_>) -> PyResult<()> {
    let n = map.call_method1("get", (k, 0))?.extract::<usize>()?;
    map.set_item(k, n + 1)
}
fn counts<'p>(
    actual: &Obj<'p>,
) -> PyResult<(Bound<'p, PyDict>, Bound<'p, PyDict>, Bound<'p, PyDict>)> {
    let py = actual.py();
    let roles = PyDict::new(py);
    let cats = PyDict::new(py);
    let pairs = PyDict::new(py);
    for a in actual.try_iter()? {
        let a = a?;
        let attrs = a.call_method1("get", ("attributes",))?;
        let attr = |k: &str| -> PyResult<Obj<'p>> {
            let v = a.call_method1("get", (k,))?;
            if !v.is_truthy()? && attrs.is_truthy()? {
                attrs.call_method1("get", (k,))
            } else {
                Ok(v)
            }
        };
        let r = attr("role_code")?;
        let c = attr("category")?;
        if r.is_truthy()? {
            bump(&roles, &r)?;
        }
        if c.is_truthy()? {
            bump(&cats, &c)?;
        }
        if r.is_truthy()? && c.is_truthy()? {
            bump(&pairs, (r, c).into_pyobject(py)?.as_any())?;
        }
    }
    Ok((roles, cats, pairs))
}
#[pyfunction]
fn _actual_artifact_counts<'p>(
    actual_artifacts: &Obj<'p>,
) -> PyResult<(Bound<'p, PyDict>, Bound<'p, PyDict>)> {
    let (r, c, _) = counts(actual_artifacts)?;
    Ok((r, c))
}
fn gap<'p>(rule: &Bound<'p, PyDict>, have: i64) -> PyResult<Obj<'p>> {
    let want = rule.as_any().get_item("count")?.extract::<i64>()?;
    if have >= want {
        return Ok(rule.py().None().into_bound(rule.py()));
    }
    let out = rule.copy()?;
    out.set_item("have", have)?;
    out.set_item("missing", want - have)?;
    Ok(out.into_any())
}
#[pyfunction]
fn _artifact_gap<'p>(
    expected: &Bound<'p, PyDict>,
    actuals_by_role: &Bound<'p, PyDict>,
    actuals_by_category: &Bound<'p, PyDict>,
) -> PyResult<Obj<'p>> {
    let mut have = 0;
    for (k, counts) in [("role", actuals_by_role), ("category", actuals_by_category)] {
        let v = expected.call_method1("get", (k,))?;
        if v.is_truthy()? {
            have = have.max(counts.call_method1("get", (v, 0))?.extract()?);
        }
    }
    gap(expected, have)
}
#[pyfunction]
fn diff_expected_vs_actual<'p>(
    expected: &Obj<'p>,
    actual_artifacts: &Obj<'p>,
) -> PyResult<Bound<'p, PyList>> {
    let (roles, cats, pairs) = counts(actual_artifacts)?;
    let out = PyList::empty(expected.py());
    for rule in expected.try_iter()? {
        let rule = rule?.cast_into::<PyDict>()?;
        let r = rule.call_method1("get", ("role",))?;
        let c = rule.call_method1("get", ("category",))?;
        let short = if r.is_truthy()? && c.is_truthy()? {
            gap(&rule, pairs.call_method1("get", ((r, c), 0))?.extract()?)?
        } else {
            _artifact_gap(&rule, &roles, &cats)?
        };
        if !short.is_none() {
            out.append(short)?;
        }
    }
    Ok(out)
}
#[pymodule]
fn role_artifacts(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr("__name__", "hiob_platform.role_artifacts")?;
    let py = m.py();
    m.add("json", py.import("json")?)?;
    m.add("Client", py.import("supabase")?.getattr("Client")?)?;
    m.add(
        "register_asset_library_item",
        py.import("hiob_platform.storage")?
            .getattr("register_asset_library_item")?,
    )?;
    let builtin = py.import("builtins")?;
    let fields = PyList::empty(py);
    let s = builtin.getattr("str")?;
    for k in ["text", "title", "category"] {
        fields.append((k, &s))?;
    }
    fields.append(("kind", &s, "text"))?;
    fields.append((
        "attributes",
        py.import("typing")?
            .getattr("Optional")?
            .get_item(builtin.getattr("dict")?)?,
        py.None(),
    ))?;
    let ns = fields!(py;"__module__"=>"hiob_platform.role_artifacts","__doc__"=>"A single artifact extracted from a role output.");
    let cls = py.import("dataclasses")?.call_method(
        "make_dataclass",
        ("RoleArtifact", fields),
        Some(&fields!(py;"namespace"=>ns,"frozen"=>true)),
    )?;
    m.add("RoleArtifact", cls)?;
    m.add_function(wrap_pyfunction!(_expected_artifact, m)?)?;
    m.add_function(wrap_pyfunction!(expected_artifacts_from_team_leader, m)?)?;
    m.add_function(wrap_pyfunction!(_actual_artifact_counts, m)?)?;
    m.add_function(wrap_pyfunction!(_artifact_gap, m)?)?;
    m.add_function(wrap_pyfunction!(diff_expected_vs_actual, m)?)?;
    extract::register(m)?;
    writers::register(m)
}
