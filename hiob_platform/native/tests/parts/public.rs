use pyo3::{prelude::*, types::PyDict};
fn dict<'p>(py: Python<'p>, json: &str) -> PyResult<Bound<'p, PyDict>> {
    Ok(py
        .import("json")?
        .call_method1("loads", (json,))?
        .cast_into::<PyDict>()?)
}

#[test]
fn service_url_and_key_precedence() -> PyResult<()> {
    Python::attach(|py| {
        let client = py.import("hiob_platform.client")?;
        let env = py.import("os")?.getattr("environ")?;
        let patch = py.import("unittest.mock")?.getattr("patch")?;
        let isolated = patch.call_method1("dict", (&env, PyDict::new(py), true))?;
        isolated.call_method0("start")?;
        let result = (|| -> PyResult<()> {
            assert!(client
                .call_method1("_required", ("SUPABASE_SECRET_KEY",))
                .is_err());
            assert!(client.call_method0("_required_url").is_err());
            env.set_item("NEXT_PUBLIC_SUPABASE_URL", "https://fallback.invalid")?;
            assert!(client
                .call_method0("_required_url")?
                .eq("https://fallback.invalid")?);
            env.set_item("SUPABASE_URL", "https://primary.invalid")?;
            env.set_item("SUPABASE_SECRET_KEY", "test-key")?;
            let hook = patch.call_method1("object", (&client, "create_client"))?;
            let create = hook.call_method0("start")?;
            let result = client.call_method0("get_service_client")?;
            hook.call_method0("stop")?;
            assert!(result.is(&create.getattr("return_value")?));
            create.call_method1(
                "assert_called_once_with",
                ("https://primary.invalid", "test-key"),
            )?;
            Ok(())
        })();
        isolated.call_method0("stop")?;
        result
    })
}
#[test]
fn brand_http_status_cache_and_fallback() -> PyResult<()> {
    Python::attach(|py| {
        let brand = py.import("hiob_platform.brand_kit")?;
        let kit = brand.getattr("get_brand_kit")?;
        let env = py.import("os")?.getattr("environ")?;
        let patch = py.import("unittest.mock")?.getattr("patch")?;
        let isolated = patch.call_method1("dict", (&env, PyDict::new(py), true))?;
        let http = patch.call_method1("object", (brand.getattr("httpx")?, "Client"))?;
        isolated.call_method0("start")?;
        let factory = http.call_method0("start")?;
        let result = (|| -> PyResult<()> {
            kit.call_method0("cache_clear")?;
            assert!(kit.call1(("brand",))?.is_none());
            env.set_item("SUPABASE_SECRET_KEY", "fixture")?;
            env.set_item("STUDIO_URL", "https://test.invalid")?;
            let get = factory
                .getattr("return_value")?
                .getattr("__enter__")?
                .getattr("return_value")?
                .getattr("get")?;
            let res = get.getattr("return_value")?;
            for (slug, code, body, wanted) in [
                (
                    "found",
                    200,
                    r##"{"ok":true,"kit":{"colors":{"primary":"#fff"}}}"##,
                    true,
                ),
                ("absent", 404, "{}", false),
                ("inactive", 200, r#"{"ok":false}"#, false),
            ] {
                res.setattr("status_code", code)?;
                res.getattr("json")?
                    .setattr("return_value", dict(py, body)?)?;
                let value = kit.call1((slug,))?;
                assert_eq!(!value.is_none(), wanted);
                if wanted {
                    assert!(brand
                        .call_method1("resolve_color", (&value, "primary"))?
                        .eq("#fff")?);
                    assert!(kit.call1((slug,))?.is(&value));
                }
            }
            assert_eq!(get.getattr("call_count")?.extract::<usize>()?, 3);
            get.setattr(
                "side_effect",
                py.import("builtins")?
                    .call_method1("RuntimeError", ("offline",))?,
            )?;
            assert!(kit.call1(("unavailable",))?.is_none());
            assert!(brand
                .call_method1("resolve_color", (py.None(), "primary", "fallback"))?
                .eq("fallback")?);
            assert!(brand
                .call_method1("resolve_font_family", (py.None(),))?
                .eq("Noto Sans KR")?);
            assert!(brand
                .call_method1(
                    "resolve_font_family",
                    (dict(py, r#"{"fonts":{"body":{"family":"Inter"}}}"#)?,)
                )?
                .eq("Inter")?);
            Ok(())
        })();
        kit.call_method0("cache_clear")?;
        http.call_method0("stop")?;
        isolated.call_method0("stop")?;
        result
    })
}
#[test]
fn notification_payloads_and_status() -> PyResult<()> {
    Python::attach(|py| {
        let m = py.import("hiob_platform.notify")?;
        let patch = py.import("unittest.mock")?.getattr("patch")?;
        let env = py.import("os")?.getattr("environ")?;
        let isolated = patch.call_method1("dict", (&env, PyDict::new(py), true))?;
        isolated.call_method0("start")?;
        let http = patch.call_method1("object", (m.getattr("httpx")?, "post"))?;
        let post = http.call_method0("start")?;
        let result = (|| -> PyResult<()> {
            let opts = dict(
                py,
                r#"{"title":"title","url":"https://run.invalid","fields":{"short":"x"}}"#,
            )?;
            opts.as_any()
                .get_item("fields")?
                .set_item("long", "y".repeat(1001))?;
            let send = || m.call_method("notify", ("unknown",), Some(&opts));
            assert!(!send()?.is_truthy()?);
            env.set_item("DISCORD_WEBHOOK_URL", "https://hook.invalid")?;
            post.getattr("return_value")?.setattr("status_code", 204)?;
            assert!(send()?.is_truthy()?);
            let embed = post
                .getattr("call_args")?
                .getattr("kwargs")?
                .get_item("json")?
                .get_item("embeds")?
                .get_item(0)?;
            assert!(embed
                .get_item("color")?
                .eq(m.getattr("COLOR")?.get_item("info")?)?);
            assert!(embed.get_item("url")?.eq("https://run.invalid")?);
            let fields = embed.get_item("fields")?;
            assert!(fields.get_item(0)?.get_item("inline")?.is_truthy()?);
            assert_eq!(fields.get_item(1)?.get_item("value")?.len()?, 1000);
            post.getattr("return_value")?.setattr("status_code", 500)?;
            assert!(!send()?.is_truthy()?);
            post.setattr(
                "side_effect",
                py.import("builtins")?
                    .call_method1("RuntimeError", ("offline",))?,
            )?;
            assert!(!send()?.is_truthy()?);
            assert!(m.call_method1("_studio_run_url", ("r",))?.is_none());
            env.set_item("STUDIO_BASE_URL", "https://studio.invalid/")?;
            assert!(m
                .call_method1("_studio_run_url", ("r",))?
                .eq("https://studio.invalid/studio/runs/r")?);
            let stub = patch.call_method1("object", (&m, "notify"))?;
            let hook = stub.call_method0("start")?;
            m.call_method1("notify_run_started", ("123456789", py.None()))?;
            assert!(hook
                .getattr("call_args")?
                .getattr("kwargs")?
                .get_item("title")?
                .str()?
                .to_str()?
                .contains("Untitled"));
            m.call_method1(
                "notify_run_done",
                ("123456789", dict(py, r#"{"run_id":"other","clips":4}"#)?),
            )?;
            assert!(hook
                .getattr("call_args")?
                .getattr("kwargs")?
                .get_item("fields")?
                .eq(dict(py, r#"{"run_id":"12345678","clips":4}"#)?)?);
            m.call_method1(
                "notify_regen",
                ("r", "slot", "a".repeat(300), "b".repeat(300)),
            )?;
            assert_eq!(
                hook.getattr("call_args")?
                    .getattr("kwargs")?
                    .get_item("fields")?
                    .get_item("before")?
                    .len()?,
                200
            );
            stub.call_method0("stop")?;
            Ok(())
        })();
        http.call_method0("stop")?;
        isolated.call_method0("stop")?;
        result
    })
}
#[test]
fn schema_and_joint_artifact_contract() -> PyResult<()> {
    Python::attach(|py| {
        let root = py.import("hiob_platform")?;
        assert!(root.getattr("__version__")?.eq("0.2.0")?);
        let validate = root.getattr("validate_production_job_update")?;
        let v = validate.call1((dict(
            py,
            r#"{"status":" succeeded ","attributes":{"clips":4},"future":true}"#,
        )?,))?;
        assert!(v.getattr("status")?.eq("succeeded")?);
        assert!(!v.hasattr("future")?);
        let err = py.import("pydantic")?.getattr("ValidationError")?;
        for invalid in ["{}", r#"{"status":"ok","attributes":[]}"#] {
            assert!(validate
                .call1((dict(py, invalid)?,))
                .unwrap_err()
                .is_instance(py, &err));
        }
        let rule = vec![dict(py, r#"{"role":"pd","category":"qa","count":1}"#)?];
        let actual = vec![
            dict(py, r#"{"role_code":"pd","category":"brief"}"#)?,
            dict(py, r#"{"role_code":"editor","category":"qa"}"#)?,
        ];
        let diff = root.getattr("diff_expected_vs_actual")?;
        assert!(diff
            .call1((rule.clone(), actual))?
            .get_item(0)?
            .get_item("missing")?
            .eq(1)?);
        assert_eq!(
            diff.call1((
                rule,
                vec![dict(py, r#"{"role_code":"pd","category":"qa"}"#)?]
            ))?
            .len()?,
            0
        );
        Ok(())
    })
}

#[test]
fn each_role_extractor_accepts_empty_output() -> PyResult<()> {
    Python::attach(|py| {
        let extractors = py
            .import("hiob_platform.role_artifacts")?
            .getattr("EXTRACTORS")?;
        assert!(!extractors.is_empty()?);
        for extractor in extractors.call_method0("values")?.try_iter()? {
            assert!(extractor?.call1((PyDict::new(py),))?.is_empty()?);
        }
        Ok(())
    })
}

#[test]
fn slot_voice_coverage_and_parallel_clip_binding() -> PyResult<()> {
    Python::attach(|py| {
        let team = py.import("hiob_platform.team")?;
        let parse = |s: &str| py.import("json")?.call_method1("loads", (s,));
        for (lanes, ok, message) in [
            (
                r#"[{"track":"voiceover","beat_index":0},{"track":"voiceover","beat_index":1},{"track":"voiceover","beat_index":2}]"#,
                true,
                "",
            ),
            (
                r#"[{"track":"voiceover","beat_index":0},{"track":"voiceover","beat_index":2}]"#,
                false,
                "beat_1",
            ),
            (
                r#"[{"track":"voiceover","beat_index":0},{"track":"sfx","beat_index":1}]"#,
                false,
                "SFX-only",
            ),
            ("[]", false, "no beat-indexed"),
        ] {
            let result = team.call_method1("_evaluate_slot_coverage", (parse(lanes)?,))?;
            assert_eq!(result.get_item("ok")?.extract::<bool>()?, ok);
            let violations = result.get_item("violations")?;
            if ok {
                assert!(violations.is_empty()?);
            } else {
                assert!(violations.get_item(0)?.str()?.to_str()?.contains(message));
            }
        }
        let clips = parse(
            r#"[{"id":"a","track_id":"left","beat_index":1},{"id":"b","track_id":"right","beat_index":1}]"#,
        )?;
        let tracks = parse(r#"[{"id":"left","kind":"audio"},{"id":"right","kind":"audio"}]"#)?;
        let indexed = team.call_method1("_index_unbound_clips", (clips, tracks))?;
        assert_eq!(indexed.get_item(0)?.get_item((1, "audio"))?.len()?, 2);
        Ok(())
    })
}
