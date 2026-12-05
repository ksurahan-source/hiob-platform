use pyo3::{
    exceptions::PyException,
    prelude::*,
    types::{PyDict, PyList},
};

fn prefix(s: &str, limit: usize) -> String {
    s.chars().take(limit).collect()
}

#[pyfunction]
fn _studio_run_url(run_id: &str) -> Option<String> {
    std::env::var("STUDIO_BASE_URL")
        .ok()
        .filter(|s| !s.is_empty())
        .map(|s| format!("{}/studio/runs/{run_id}", s.trim_end_matches('/')))
}

#[pyfunction(signature=(event,*,title,fields=None,url=None))]
fn notify(
    py: Python<'_>,
    event: &str,
    title: &str,
    fields: Option<&Bound<'_, PyDict>>,
    url: Option<&str>,
) -> PyResult<bool> {
    let Ok(hook) = std::env::var("DISCORD_WEBHOOK_URL") else {
        return Ok(false);
    };
    if hook.is_empty() {
        return Ok(false);
    }
    let module = py.import("hiob_platform.notify")?;
    let colors = module.getattr("COLOR")?;
    let embed = PyDict::new(py);
    embed.set_item("title", title)?;
    embed.set_item(
        "color",
        colors.call_method1("get", (event, colors.get_item("info")?))?,
    )?;
    embed.set_item("timestamp", py.None())?;
    if let Some(fields) = fields.filter(|d| !d.is_empty()) {
        let list = PyList::empty(py);
        for (k, v) in fields.iter() {
            let value = v.str()?.to_str()?.to_owned();
            let field = PyDict::new(py);
            field.set_item("name", k)?;
            field.set_item("value", prefix(&value, 1000))?;
            field.set_item("inline", value.chars().count() < 32)?;
            list.append(field)?;
        }
        embed.set_item("fields", list)?;
    }
    if let Some(url) = url.filter(|s| !s.is_empty()) {
        embed.set_item("url", url)?;
    }
    let payload = PyDict::new(py);
    payload.set_item("username", module.getattr("DEFAULT_USERNAME")?)?;
    payload.set_item("embeds", PyList::new(py, [embed])?)?;
    let args = PyDict::new(py);
    args.set_item("json", payload)?;
    args.set_item("timeout", 8)?;
    let post = || -> PyResult<i64> {
        module
            .getattr("httpx")?
            .call_method("post", (hook,), Some(&args))?
            .getattr("status_code")?
            .extract()
    };
    match post() {
        Ok(status) => Ok((200..300).contains(&status)),
        Err(e) if e.is_instance_of::<PyException>(py) => Ok(false),
        Err(e) => Err(e),
    }
}

fn send<'p>(
    py: Python<'p>,
    event: &str,
    title: &str,
    fields: Bound<'p, PyDict>,
    run_id: &str,
) -> PyResult<Bound<'p, PyAny>> {
    let module = py.import("hiob_platform.notify")?;
    let args = PyDict::new(py);
    args.set_item("title", title)?;
    args.set_item("fields", fields)?;
    args.set_item("url", module.call_method1("_studio_run_url", (run_id,))?)?;
    module.call_method("notify", (event,), Some(&args))
}
#[pyfunction(signature=(run_id,brief))]
fn notify_run_started<'p>(
    py: Python<'p>,
    run_id: &str,
    brief: Option<&Bound<'p, PyDict>>,
) -> PyResult<Bound<'p, PyAny>> {
    let brief = brief.cloned().unwrap_or_else(|| PyDict::new(py));
    let name = brief
        .get_item("title")?
        .filter(|x| x.is_truthy().unwrap_or(false))
        .map(|v| v.str().and_then(|s| s.extract::<String>()))
        .transpose()?
        .unwrap_or_else(|| "Untitled brief".into());
    let options = PyDict::new(py);
    options.set_item("ensure_ascii", false)?;
    let text: String = py
        .import("json")?
        .call_method("dumps", (brief,), Some(&options))?
        .extract()?;
    let fields = PyDict::new(py);
    fields.set_item("run_id", prefix(run_id, 8))?;
    fields.set_item("brief", prefix(&text, 200))?;
    send(
        py,
        "started",
        &format!("🎬 New run · {name}"),
        fields,
        run_id,
    )
}
#[pyfunction]
fn notify_run_done<'p>(
    py: Python<'p>,
    run_id: &str,
    summary: &Bound<'p, PyDict>,
) -> PyResult<Bound<'p, PyAny>> {
    let fields = PyDict::new(py);
    fields.set_item("run_id", prefix(run_id, 8))?;
    for (k, v) in summary.iter() {
        if !k.eq("run_id")? {
            fields.set_item(k, v)?;
        }
    }
    send(py, "succeeded", "✅ Pipeline complete", fields, run_id)
}
#[pyfunction]
fn notify_regen<'p>(
    py: Python<'p>,
    run_id: &str,
    slot_label: &str,
    before: &str,
    after: &str,
) -> PyResult<Bound<'p, PyAny>> {
    let fields = PyDict::new(py);
    fields.set_item("before", prefix(before, 200))?;
    fields.set_item("after", prefix(after, 200))?;
    send(
        py,
        "regen",
        &format!("✏️ Regenerated · {slot_label}"),
        fields,
        run_id,
    )
}
#[pymodule(name = "notify")]
fn init(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr("__name__", "hiob_platform.notify")?;
    let py = m.py();
    m.add("httpx", py.import("httpx")?)?;
    let colors = PyDict::new(py);
    for (k, v) in [
        ("started", 0x4f8cff),
        ("succeeded", 0x4ade80),
        ("failed", 0xef4444),
        ("regen", 0xfacc15),
        ("info", 0x9ca3af),
    ] {
        colors.set_item(k, v)?;
    }
    m.add("COLOR", colors)?;
    m.add("DEFAULT_USERNAME", "Hiob")?;
    m.add_function(wrap_pyfunction!(notify, m)?)?;
    m.add_function(wrap_pyfunction!(notify_run_started, m)?)?;
    m.add_function(wrap_pyfunction!(notify_run_done, m)?)?;
    m.add_function(wrap_pyfunction!(notify_regen, m)?)?;
    m.add_function(wrap_pyfunction!(_studio_run_url, m)?)
}
