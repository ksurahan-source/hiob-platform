use pyo3::{prelude::*, types::PyDict};

#[pyfunction]
fn validate_production_job_update<'p>(payload: &Bound<'p, PyDict>) -> PyResult<Bound<'p, PyAny>> {
    payload
        .py()
        .import("hiob_platform.schemas")?
        .getattr("ProductionJobStatusUpdate")?
        .call((), Some(payload))
}

#[pymodule]
fn schemas(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr("__name__", "hiob_platform.schemas")?;
    let py = m.py();
    let pydantic = py.import("pydantic")?;
    let builtins = py.import("builtins")?;
    let typing = py.import("typing")?;
    let string = builtins.getattr("str")?;
    let optional = typing.getattr("Optional")?;
    let maybe_text = optional.get_item(&string)?;
    let object = builtins
        .getattr("dict")?
        .get_item((&string, typing.getattr("Any")?))?;
    let maybe_object = optional.get_item(object)?;
    let args = PyDict::new(py);
    let config = PyDict::new(py);
    config.set_item("extra", "ignore")?;
    config.set_item("str_strip_whitespace", true)?;
    args.set_item("__config__", config)?;
    args.set_item("__module__", "hiob_platform.schemas")?;
    args.set_item("__doc__", include_str!("job-status.txt").trim_end())?;
    for (name,description) in [
        ("status","Job status: 'running', 'succeeded', 'failed', 'cancelled', or 'skipped'"),
("started_at","ISO timestamp or 'now()' (Supabase special). Set when status='running'."),
("ended_at","ISO timestamp or 'now()' (Supabase special). Set when status in {succeeded, failed, cancelled, skipped}."),
("span_id","Langfuse trace span ID for linking observability."),
("modal_call_id","Modal call ID for tracing function execution."),
("error","Error dict with 'message' and optional 'code' fields."),
("attributes","Arbitrary JSON metadata (e.g., {'candidate_ids': [...]}, {'tokens_in': 12345}).")
    ] {
        let field=PyDict::new(py);field.set_item("description",description)?;
        let required=name=="status";
        let default=if required {builtins.getattr("Ellipsis")?}else{py.None().into_bound(py)};
        let metadata=pydantic.call_method("Field",(default,),Some(&field))?;
        let kind=match name {"status"=>&string,"error"|"attributes"=>&maybe_object,_=>&maybe_text};
        args.set_item(name,(kind,metadata))?;
    }
    let model =
        pydantic.call_method("create_model", ("ProductionJobStatusUpdate",), Some(&args))?;
    m.add("ProductionJobStatusUpdate", model)?;
    m.add(
        "__all__",
        vec![
            "ProductionJobStatusUpdate",
            "validate_production_job_update",
        ],
    )?;
    m.add_function(wrap_pyfunction!(validate_production_job_update, m)?)
}
