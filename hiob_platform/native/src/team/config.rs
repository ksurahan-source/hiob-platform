use super::*;
use pyo3::types::PyTuple;
fn setting(py: Python<'_>, key: &str, default: i64, min: i64) -> PyResult<i64> {
    let raw = py
        .import("os")?
        .getattr("environ")?
        .call_method1("get", (key, default))?;
    Ok(py
        .import("builtins")?
        .call_method1("int", (raw,))?
        .extract::<i64>()?
        .max(min))
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = m.py();
    m.add("Client", py.import("supabase")?.getattr("Client")?)?;
    m.add(
        "DEFAULT_TEAM_ROLES",
        PyTuple::new(
            py,
            [
                "pd",
                "researcher",
                "marketer",
                "scriptwriter",
                "art_director",
                "sound_designer",
                "editor",
                "qa",
            ],
        )?,
    )?;
    for (name, value) in [
        ("_DATABASE_NOW", "now()"),
        ("_NOT_IS", "not.is"),
        ("_SELECT_ID_KIND", "id, kind"),
        ("_SELECT_ID_MARKERS", "id, markers"),
        ("_SELECT_ID_DURATION", "id, duration_ms"),
        ("_SELECT_START_DURATION", "start_ms, duration_ms"),
        ("_NO_TIMELINE", "no timeline"),
        ("_NO_VIDEO_TRACK", "no video track"),
    ] {
        m.add(name, value)?;
    }
    m.add("_SLOT_TRACK_TO_CLIP_KIND",fields!(py;"visual"=>"video","voiceover"=>"audio","caption"=>"caption","music"=>"music","sfx"=>"sfx"))?;
    m.add("_SCENE_BREATH_MS", fields!(py;"hook"=>350,"product"=>250))?;
    let target = setting(py, "SUBSHOT_TARGET_MS", 2800, 1200)?;
    let scene = setting(py, "MIN_SCENE_MS", 1800, 0)?;
    for (name, value) in [
        ("_BEAT_MS", 1000),
        ("_REPACK_MIN_MS", 100),
        ("_BEAT_PAD_MS", 30),
        ("_SCENE_BREATH_DEFAULT_MS", 50),
        ("_SUBBEAT_MAX_MS", 3500),
        ("_SUBBEAT_MAX_COUNT", 2),
        (
            "_VOICE_OVERLAP_MS",
            setting(py, "VOICE_OVERLAP_MS", 250, 0)?,
        ),
        ("_MIN_SCENE_MS", scene),
        ("_SUBSHOT_TARGET_MS", target),
        (
            "_SUBSHOT_MIN_SPLIT_MS",
            setting(py, "SUBSHOT_MIN_SPLIT_MS", 4200, target)?,
        ),
        ("_SUBSHOT_MAX", setting(py, "SUBSHOT_MAX", 4, 2)?),
        (
            "_SUBSHOT_MIN_PIECE_MS",
            setting(py, "SUBSHOT_MIN_PIECE_MS", 1400, scene)?,
        ),
    ] {
        m.add(name, value)?;
    }
    Ok(())
}
