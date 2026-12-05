use pyo3::{
    exceptions::PyAttributeError,
    prelude::*,
    types::{PyDict, PyList},
};
#[pyfunction]
fn __getattr__<'p>(py: Python<'p>, name: &str) -> PyResult<Bound<'p, PyAny>> {
    for (module, names) in MODULES {
        if names.contains(&name) {
            return py.import(*module)?.getattr(name);
        }
    }
    Err(PyAttributeError::new_err(format!(
        "module 'hiob_platform' has no attribute '{name}'"
    )))
}
// importlib publishes imported children as attributes on the package. Preserve
// the original package-level notify function even after direct submodule import.
#[pyfunction]
fn package_attribute<'p>(
    module: &Bound<'p, PyModule>,
    name: &Bound<'p, PyAny>,
) -> PyResult<Bound<'p, PyAny>> {
    let py = module.py();
    if name.eq("notify")? {
        return py.import("hiob_platform.notify")?.getattr("notify");
    }
    py.import("types")?
        .getattr("ModuleType")?
        .call_method1("__getattribute__", (module, name))
}
#[pymodule]
fn hiob_platform(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = m.py();
    m.add("__version__", "0.2.0")?;
    m.add("__all__", PyList::new(py, EXPORTS)?)?;
    m.add_function(wrap_pyfunction!(__getattr__, m)?)?;
    let types = py.import("types")?;
    let namespace = PyDict::new(py);
    let get = wrap_pyfunction!(package_attribute, m)?;
    namespace.set_item(
        "__getattribute__",
        types.call_method1("MethodType", (get, m))?,
    )?;
    let class = py.import("builtins")?.call_method1(
        "type",
        ("PlatformSDK", (types.getattr("ModuleType")?,), namespace),
    )?;
    m.setattr("__class__", class)
}
const MODULES: &[(&str, &[&str])] = &[
    (
        "hiob_platform.agent_outputs",
        &["_latest_art_director_output"],
    ),
    ("hiob_platform.client", &["get_service_client"]),
    (
        "hiob_platform.runs",
        &[
            "APPROVED_SCRIPT_STATUSES",
            "assert_editor_approved",
            "assert_run_script_gate",
            "create_production_job",
            "is_editor_gate_enabled",
            "is_editor_gate_legacy_allow",
            "create_slot",
            "create_text_artifact",
            "end_run",
            "end_span",
            "get_run_script_status",
            "is_visual_worker_success",
            "mark_preview_produced",
            "mark_run_media_failed",
            "media_job_row_is_clean_success",
            "media_worker_result_is_success",
            "maybe_mark_run_produced",
            "render_job_patch_after_compose",
            "set_run_attr",
            "set_run_script_status",
            "start_span",
            "update_production_job",
        ],
    ),
    (
        "hiob_platform.pronunciation",
        &[
            "has_ascii_alpha",
            "normalize_korean_pronunciation",
            "normalize_script_lines",
            "unknown_ascii_terms",
        ],
    ),
    (
        "hiob_platform.notify",
        &[
            "notify",
            "notify_regen",
            "notify_run_done",
            "notify_run_started",
        ],
    ),
    (
        "hiob_platform.role_artifacts",
        &[
            "diff_expected_vs_actual",
            "expected_artifacts_from_team_leader",
            "materialize_role_outputs",
        ],
    ),
    (
        "hiob_platform.placement",
        &["place_library_video", "place_social_proof"],
    ),
    (
        "hiob_platform.schemas",
        &[
            "ProductionJobStatusUpdate",
            "validate_production_job_update",
        ],
    ),
    (
        "hiob_platform.render_gate",
        &["RenderReadiness", "check_run_render_ready"],
    ),
    (
        "hiob_platform.storage",
        &[
            "public_url",
            "register_asset_library_item",
            "resolve_pool_asset_sha256",
            "upload_artifact",
        ],
    ),
    (
        "hiob_platform.team",
        &[
            "DEFAULT_TEAM_ROLES",
            "create_call",
            "create_clip",
            "create_meeting_note",
            "create_team",
            "ensure_timeline",
            "ensure_track",
            "finish_call",
            "group_scenes_hold_image",
            "load_role",
            "point_clips_to_own_beat_image",
            "repack_timeline_to_audio",
            "split_long_beats_into_subshots",
            "sync_caption_positions_from_markers",
            "extend_music_to_cover",
            "sync_audio_positions_from_markers",
            "sync_video_positions_from_markers",
            "start_call",
            "sync_clips_from_slots",
            "update_team",
            "update_timeline_markers",
            "verify_slots_coverage",
        ],
    ),
];
const EXPORTS: &[&str] = &[
    "_latest_art_director_output",
    "get_service_client",
    "APPROVED_SCRIPT_STATUSES",
    "assert_editor_approved",
    "assert_run_script_gate",
    "is_editor_gate_enabled",
    "is_editor_gate_legacy_allow",
    "create_production_job",
    "get_run_script_status",
    "is_visual_worker_success",
    "mark_preview_produced",
    "mark_run_media_failed",
    "media_job_row_is_clean_success",
    "media_worker_result_is_success",
    "maybe_mark_run_produced",
    "render_job_patch_after_compose",
    "set_run_attr",
    "set_run_script_status",
    "update_production_job",
    "has_ascii_alpha",
    "normalize_korean_pronunciation",
    "normalize_script_lines",
    "unknown_ascii_terms",
    "start_span",
    "end_span",
    "end_run",
    "create_slot",
    "create_text_artifact",
    "upload_artifact",
    "register_asset_library_item",
    "resolve_pool_asset_sha256",
    "place_library_video",
    "place_social_proof",
    "public_url",
    "notify",
    "notify_run_started",
    "notify_run_done",
    "notify_regen",
    "ProductionJobStatusUpdate",
    "validate_production_job_update",
    "DEFAULT_TEAM_ROLES",
    "create_team",
    "update_team",
    "create_call",
    "start_call",
    "finish_call",
    "load_role",
    "ensure_timeline",
    "ensure_track",
    "create_clip",
    "create_meeting_note",
    "sync_clips_from_slots",
    "verify_slots_coverage",
    "repack_timeline_to_audio",
    "group_scenes_hold_image",
    "point_clips_to_own_beat_image",
    "split_long_beats_into_subshots",
    "update_timeline_markers",
    "materialize_role_outputs",
    "expected_artifacts_from_team_leader",
    "diff_expected_vs_actual",
];
