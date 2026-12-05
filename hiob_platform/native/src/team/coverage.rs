use super::*;
use std::collections::BTreeMap;

fn inventory(
    rows: &Obj<'_>,
) -> PyResult<(BTreeMap<i64, usize>, BTreeMap<i64, usize>, Vec<String>)> {
    let (mut voices, mut effects, mut warnings) = (BTreeMap::new(), BTreeMap::new(), Vec::new());
    for row in rows.try_iter()? {
        let row = row?;
        let track = row.get_item("track")?;
        let (counts, label) = match track.extract::<String>()?.as_str() {
            "voiceover" => (&mut voices, "voice"),
            "sfx" => (&mut effects, "SFX"),
            _ => continue,
        };
        let beat = row.call_method1("get", ("beat_index",))?;
        if beat.is_none() {
            let start = row.call_method1("get", ("start_ms",))?.str()?;
            warnings.push(format!(
                "{label} sub-shot at {start}ms (beat_index=NULL, will use start_ms fallback)"
            ));
        } else {
            let beat = row
                .py()
                .import("builtins")?
                .call_method1("int", (beat,))?
                .extract()?;
            *counts.entry(beat).or_default() += 1;
        }
    }
    Ok((voices, effects, warnings))
}

#[pyfunction]
fn _slot_coverage_inventory(
    slot_rows: &Obj<'_>,
) -> PyResult<(BTreeMap<i64, usize>, BTreeMap<i64, usize>, Vec<String>)> {
    inventory(slot_rows)
}

#[pyfunction]
fn _evaluate_slot_coverage<'p>(slot_rows: &Obj<'p>) -> PyResult<Bound<'p, PyDict>> {
    let (voices, effects, warnings) = inventory(slot_rows)?;
    let mut violations = Vec::new();
    if let Some(end) = voices.keys().chain(effects.keys()).max() {
        for i in 0..=*end {
            if !voices.contains_key(&i) {
                violations.push(if effects.contains_key(&i) {
                    format!("beat_{i}: SFX-only (voice_slots=0, silent risk if SFX incomplete)")
                } else {
                    format!("beat_{i}: no voice or SFX slots (voice=0, sfx=0)")
                });
            }
        }
    } else {
        violations.push("no beat-indexed voice or SFX slots found".into());
    }
    Ok(
        fields!(slot_rows.py();"ok"=>violations.is_empty(),"violations"=>violations,"warnings"=>warnings),
    )
}
pub(super) fn slots<'p>(client: &Obj<'p>, run_id: &str) -> PyResult<Obj<'p>> {
    data(
        table(client, "slot")?
            .call_method1(
                "select",
                ("id, track, beat_index, start_ms, current_artifact_id",),
            )?
            .call_method1("eq", ("run_id", run_id))?
            .call_method1("filter", ("current_artifact_id", "not.is", "null"))?,
    )
}
#[pyfunction]
fn verify_slots_coverage<'p>(client: &Obj<'p>, run_id: &str) -> PyResult<Bound<'p, PyDict>> {
    let rows = slots(client, run_id)?;
    if !rows.is_truthy()? {
        return Ok(
            fields!(client.py();"ok"=>false,"violations"=>vec!["no slots with artifacts found for this run"],"warnings"=>Vec::<String>::new()),
        );
    }
    _evaluate_slot_coverage(&rows)
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_slot_coverage_inventory, m)?)?;
    m.add_function(wrap_pyfunction!(_evaluate_slot_coverage, m)?)?;
    m.add_function(wrap_pyfunction!(verify_slots_coverage, m)?)
}
