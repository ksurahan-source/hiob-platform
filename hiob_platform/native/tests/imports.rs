use pyo3::prelude::*;
use std::sync::{Arc, Barrier};
#[test]
fn cold_concurrent_sdk_imports() {
    let names = [
        "team",
        "runs",
        "storage",
        "placement",
        "notify",
        "role_artifacts",
        "agent_outputs",
        "pronunciation",
        "brand_kit",
        "client",
        "schemas",
        "render_gate",
    ];
    Python::initialize();
    let ready = Arc::new(Barrier::new(names.len()));
    std::thread::scope(|scope| {
        for name in names {
            let ready = Arc::clone(&ready);
            scope.spawn(move || {
                ready.wait();
                Python::attach(|py| -> PyResult<()> {
                    let fullname = format!("hiob_platform.{name}");
                    let m = py.import(&fullname)?;
                    assert_eq!(m.getattr("__name__")?.extract::<String>()?, fullname);
                    assert!(m.getattr("__spec__")?.getattr("loader")?.is_truthy()?);
                    Ok(())
                })
                .unwrap();
            });
        }
    });
    Python::attach(|py| -> PyResult<()> {
        let root = py.import("hiob_platform")?;
        assert!(root.getattr("notify")?.is_callable());
        assert!(root
            .getattr("notify")?
            .is(&py.import("hiob_platform.notify")?.getattr("notify")?));
        for name in root.getattr("__all__")?.try_iter()? {
            root.getattr(name?.extract::<String>()?)?;
        }
        Ok(())
    })
    .unwrap();
}
