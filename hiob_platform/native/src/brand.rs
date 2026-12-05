use pyo3::{exceptions::PyException, prelude::*, types::PyDict};

#[pyfunction]
fn get_brand_kit<'p>(py: Python<'p>, brand_slug: &str) -> PyResult<Bound<'p, PyAny>> {
    let Some(secret) = std::env::var("SUPABASE_SECRET_KEY")
        .ok()
        .filter(|s| !s.is_empty())
    else {
        return Ok(py.None().into_bound(py));
    };
    let base = std::env::var("STUDIO_URL").unwrap_or_else(|_| "https://studio.hi-ob.com".into());
    let request = || -> PyResult<Bound<'p, PyAny>> {
        let opts = PyDict::new(py);
        opts.set_item("timeout", 5.)?;
        let manager = py
            .import("hiob_platform.brand_kit")?
            .getattr("httpx")?
            .call_method("Client", (), Some(&opts))?;
        let client = manager.call_method0("__enter__")?;
        let fetch = || -> PyResult<Bound<'p, PyAny>> {
            let headers = PyDict::new(py);
            headers.set_item("Authorization", format!("Bearer {secret}"))?;
            let args = PyDict::new(py);
            args.set_item("headers", headers)?;
            let res = client.call_method(
                "get",
                (format!("{base}/api/brands/{brand_slug}/kit"),),
                Some(&args),
            )?;
            if !res.getattr("status_code")?.eq(200)? {
                return Ok(py.None().into_bound(py));
            }
            let data = res.call_method0("json")?;
            if data.call_method1("get", ("ok",))?.is_truthy()? {
                data.call_method1("get", ("kit",))
            } else {
                Ok(py.None().into_bound(py))
            }
        };
        match fetch() {
            Ok(value) => {
                manager.call_method1("__exit__", (py.None(), py.None(), py.None()))?;
                Ok(value)
            }
            Err(e) => {
                if manager
                    .call_method1("__exit__", (e.get_type(py), e.value(py), e.traceback(py)))?
                    .is_truthy()?
                {
                    Ok(py.None().into_bound(py))
                } else {
                    Err(e)
                }
            }
        }
    };
    match request() {
        Err(e) if e.is_instance_of::<PyException>(py) => {
            py.import("builtins")?.call_method1(
                "print",
                (format!(
                    "[brand_kit] fetch {brand_slug} failed: {}",
                    e.value(py).str()?
                ),),
            )?;
            Ok(py.None().into_bound(py))
        }
        result => result,
    }
}
#[pyfunction(signature=(kit,role,fallback="#000000"))]
fn resolve_color<'p>(
    py: Python<'p>,
    kit: &Bound<'p, PyAny>,
    role: &str,
    fallback: &str,
) -> PyResult<Bound<'p, PyAny>> {
    if !kit.is_truthy()? {
        return Ok(fallback.into_pyobject(py)?.into_any());
    }
    kit.call_method1("get", ("colors", PyDict::new(py)))?
        .call_method1("get", (role, fallback))
}
#[pyfunction(signature=(kit,variant="body",fallback="Noto Sans KR"))]
fn resolve_font_family<'p>(
    py: Python<'p>,
    kit: &Bound<'p, PyAny>,
    variant: &str,
    fallback: &str,
) -> PyResult<Bound<'p, PyAny>> {
    if !kit.is_truthy()? {
        return Ok(fallback.into_pyobject(py)?.into_any());
    }
    let empty = PyDict::new(py);
    kit.call_method1("get", ("fonts", &empty))?
        .call_method1("get", (variant, empty))?
        .call_method1("get", ("family", fallback))
}

#[pymodule]
fn brand_kit(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr("__name__", "hiob_platform.brand_kit")?;
    let py = m.py();
    m.add("httpx", py.import("httpx")?)?;
    let types = PyDict::new(py);
    let builtin = py.import("builtins")?;
    let typing = py.import("typing")?;
    for key in ["id", "brand_slug", "name", "status", "schemaHash"] {
        types.set_item(key, builtin.getattr("str")?)?;
    }
    for key in ["colors", "fonts", "typography", "spacing", "shadows"] {
        types.set_item(key, builtin.getattr("dict")?)?;
    }
    types.set_item("version", builtin.getattr("int")?)?;
    types.set_item(
        "logo_url",
        typing
            .getattr("Optional")?
            .get_item(builtin.getattr("str")?)?,
    )?;
    let kit = typing.call_method1("TypedDict", ("BrandKit", types))?;
    kit.setattr("__module__", "hiob_platform.brand_kit")?;
    m.add("BrandKit", kit)?;
    let cache = py.import("functools")?.call_method1("lru_cache", (32,))?;
    m.add(
        "get_brand_kit",
        cache.call1((wrap_pyfunction!(get_brand_kit, m)?,))?,
    )?;
    m.add_function(wrap_pyfunction!(resolve_color, m)?)?;
    m.add_function(wrap_pyfunction!(resolve_font_family, m)?)
}
