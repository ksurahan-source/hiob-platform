use super::*;
#[pyfunction]
pub(super) fn _as_list<'p>(value: &Obj<'p>) -> PyResult<Bound<'p, PyList>> {
    if let Ok(l) = value.cast::<PyList>() {
        Ok(l.clone())
    } else if value.is_none() {
        Ok(PyList::empty(value.py()))
    } else {
        PyList::new(value.py(), [value])
    }
}
#[pyfunction]
pub(super) fn _stringify(value: &Obj<'_>) -> PyResult<String> {
    if value.is_none() {
        return Ok(String::new());
    }
    if let Ok(s) = value.cast::<pyo3::types::PyString>() {
        return Ok(s.to_str()?.trim().into());
    }
    if value.is_instance_of::<pyo3::types::PyInt>()
        || value.is_instance_of::<pyo3::types::PyFloat>()
    {
        return value.str()?.extract();
    }
    let py = value.py();
    let kw = fields!(py;"ensure_ascii"=>false,"indent"=>2);
    match py.import("json")?.call_method("dumps", (value,), Some(&kw)) {
        Ok(s) => s.extract(),
        Err(e) if e.is_instance_of::<PyException>(py) => value.str()?.extract(),
        Err(e) => Err(e),
    }
}
#[pyfunction(signature=(text,limit=80))]
pub(super) fn _truncate_title(text: &str, limit: i64) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let size = line.chars().count() as i64;
    if size <= limit {
        return line;
    }
    let end = if limit <= 0 {
        (size + limit - 1).max(0)
    } else {
        limit - 1
    };
    format!("{}…", line.chars().take(end as usize).collect::<String>())
}
fn field<'p>(d: &Obj<'p>, k: &str) -> PyResult<Obj<'p>> {
    d.call_method1("get", (k,))
}
fn list<'p>(d: &Obj<'p>, k: &str) -> PyResult<Bound<'p, PyList>> {
    _as_list(&field(d, k)?)
}
fn push(
    out: &Bound<'_, PyList>,
    text: &str,
    title: &str,
    category: &str,
    kind: &str,
    attrs: Option<&Bound<'_, PyDict>>,
) -> PyResult<()> {
    let cls = out
        .py()
        .import("hiob_platform.role_artifacts")?
        .getattr("RoleArtifact")?;
    out.append(cls.call1((text, title, category, kind, attrs))?)
}
fn labeled(lines: &mut Vec<String>, d: &Obj<'_>, src: &str, label: &str) -> PyResult<()> {
    let v = field(d, src)?;
    if v.is_truthy()? {
        lines.push(format!("{label}: {}", _stringify(&v)?));
    }
    Ok(())
}
fn bullets(lines: &mut Vec<String>, d: &Obj<'_>, k: &str) -> PyResult<()> {
    let list = list(d, k)?;
    if !list.is_empty() {
        lines.push(format!("{k}:"));
        for item in list.iter() {
            lines.push(format!("  - {}", _stringify(&item)?));
        }
    }
    Ok(())
}
fn lines_or_input(lines: Vec<String>, d: &Obj<'_>) -> PyResult<String> {
    if lines.is_empty() {
        _stringify(d)
    } else {
        Ok(lines.join("\n"))
    }
}
fn extract<'p>(output: &Obj<'p>, role: &str) -> PyResult<Bound<'p, PyList>> {
    let py = output.py();
    let out = PyList::empty(py);
    if !output.is_truthy()? {
        return Ok(out);
    }
    let add = |text: &str, title: &str, cat: &str| push(&out, text, title, cat, "text", None);
    let preview = |s: &str| _truncate_title(s, 80);
    let mut lines = vec![];
    match role {
        "pd" => {
            for k in ["goal", "audience", "tone", "format", "north_star_metric"] {
                labeled(&mut lines, output, k, k)?;
            }
            bullets(&mut lines, output, "constraints")?;
            let goal = field(output, "goal")?;
            let title = if goal.is_truthy()? {
                _stringify(&goal)?
            } else {
                "brief".into()
            };
            add(
                &lines_or_input(lines, output)?,
                &format!("Brief: {}", preview(&title)),
                "brief",
            )?;
        }
        "researcher" => {
            for (k, label, cat) in [
                ("key_facts", "Fact", "research"),
                ("references", "Reference", "research"),
                ("hooks", "Hook candidate", "hook"),
                ("risks", "Risk", "notes"),
            ] {
                for item in list(output, k)?.iter() {
                    let text = _stringify(&item)?;
                    if !text.is_empty() {
                        add(&text, &format!("{label}: {}", preview(&text)), cat)?;
                    }
                }
            }
        }
        "marketer" => {
            for (k, label) in [
                ("hook", "Hook"),
                ("value_prop_one_liner", "Value prop"),
                ("cta", "CTA"),
            ] {
                let v = field(output, k)?;
                if v.is_truthy()? {
                    let text = _stringify(&v)?;
                    add(&text, &format!("{label}: {}", preview(&text)), "hook")?;
                }
            }
            let arc = list(output, "arc")?;
            if !arc.is_empty() {
                lines.push("Arc:".into());
                for (i, item) in arc.iter().enumerate() {
                    lines.push(format!("  {}. {}", i + 1, _stringify(&item)?));
                }
                add(&lines.join("\n"), "Emotional arc", "notes")?;
            }
        }
        "scriptwriter" | "art_director" => {
            let script = role == "scriptwriter";
            if script {
                let notes = list(output, "notes")?;
                if !notes.is_empty() {
                    for item in notes.iter() {
                        lines.push(_stringify(&item)?);
                    }
                    add(&lines.join("\n"), "Scriptwriter notes", "notes")?;
                }
            } else {
                let style = field(output, "style_bible")?;
                if style.is_truthy()? {
                    push(
                        &out,
                        &_stringify(&style)?,
                        "Style bible",
                        "style",
                        "template",
                        None,
                    )?;
                }
            }
            let (k, title, flag, cat) = if script {
                ("alternates", "Alt line", "is_alternate", "script")
            } else {
                ("prompts", "Visual prompt", "is_prompt", "visual")
            };
            for (i, item) in list(output, k)?.iter().enumerate() {
                let text = _stringify(&item)?;
                if !text.is_empty() {
                    let attrs = fields!(py;"beat_index"=>i);
                    attrs.set_item(flag, true)?;
                    push(
                        &out,
                        &text,
                        &format!("{title} {i}: {}", preview(&text)),
                        cat,
                        "text",
                        Some(&attrs),
                    )?;
                }
            }
        }
        "sound_designer" => {
            labeled(&mut lines, output, "music_vibe", "vibe")?;
            labeled(&mut lines, output, "music_bpm", "bpm")?;
            if !lines.is_empty() {
                add(&lines.join("\n"), "Music plan", "music")?;
            }
            for cue in list(output, "sfx_cues")?.iter() {
                if !cue.is_instance_of::<PyDict>() {
                    continue;
                }
                let text = _stringify(&field(&cue, "cue")?)?;
                if text.is_empty() {
                    continue;
                }
                let beat = field(&cue, "beat")?;
                let label = if beat.is_none() {
                    "SFX".into()
                } else {
                    format!("SFX @ beat {}", beat.str()?)
                };
                push(
                    &out,
                    &text,
                    &format!("{label}: {}", preview(&text)),
                    "sfx",
                    "text",
                    Some(&fields!(py;"beat_index"=>beat,"is_cue"=>true)),
                )?;
            }
        }
        "editor" => {
            for cut in list(output, "cuts")?.iter() {
                if cut.is_instance_of::<PyDict>() {
                    let dur = field(&cut, "duration_ms")?;
                    let suffix = if dur.is_truthy()? {
                        format!(" ({}ms)", dur.str()?)
                    } else {
                        String::new()
                    };
                    lines.push(format!(
                        "beat {}: {}{suffix}",
                        field(&cut, "beat")?.str()?,
                        field(&cut, "transition")?.str()?
                    ));
                }
            }
            if !lines.is_empty() {
                add(&lines.join("\n"), "Cut sheet", "cuts")?;
            }
            lines.clear();
            for note in list(output, "notes")?.iter() {
                lines.push(_stringify(&note)?);
            }
            if !lines.is_empty() {
                add(&lines.join("\n"), "Editor notes", "notes")?;
            }
        }
        "qa" => {
            for k in ["score", "passed"] {
                if output.contains(k)? {
                    lines.push(format!("{k}: {}", output.get_item(k)?.str()?));
                }
            }
            for k in ["blockers", "warnings"] {
                bullets(&mut lines, output, k)?;
            }
            let score = output.call_method1("get", ("score", "?"))?;
            add(
                &lines_or_input(lines, output)?,
                &format!("QA report (score {})", score.str()?),
                "qa",
            )?;
        }
        "team_leader" => {
            for k in ["reasoning", "selected_roles"] {
                labeled(&mut lines, output, k, k)?;
            }
            for k in ["expected_artifacts", "risks"] {
                if field(output, k)?.is_truthy()? {
                    bullets(&mut lines, output, k)?;
                }
            }
            add(&lines_or_input(lines, output)?, "Team formation", "team")?;
        }
        _ => unreachable!(),
    }
    Ok(out)
}
#[pyfunction]
fn extract_pd<'p>(output: &Obj<'p>) -> PyResult<Bound<'p, PyList>> {
    extract(output, "pd")
}

#[pyfunction]
fn extract_researcher<'p>(output: &Obj<'p>) -> PyResult<Bound<'p, PyList>> {
    extract(output, "researcher")
}

#[pyfunction]
fn extract_marketer<'p>(output: &Obj<'p>) -> PyResult<Bound<'p, PyList>> {
    extract(output, "marketer")
}

#[pyfunction]
fn extract_scriptwriter<'p>(output: &Obj<'p>) -> PyResult<Bound<'p, PyList>> {
    extract(output, "scriptwriter")
}

#[pyfunction]
fn extract_art_director<'p>(output: &Obj<'p>) -> PyResult<Bound<'p, PyList>> {
    extract(output, "art_director")
}

#[pyfunction]
fn extract_sound_designer<'p>(output: &Obj<'p>) -> PyResult<Bound<'p, PyList>> {
    extract(output, "sound_designer")
}

#[pyfunction]
fn extract_editor<'p>(output: &Obj<'p>) -> PyResult<Bound<'p, PyList>> {
    extract(output, "editor")
}

#[pyfunction]
fn extract_qa<'p>(output: &Obj<'p>) -> PyResult<Bound<'p, PyList>> {
    extract(output, "qa")
}

#[pyfunction]
fn extract_team_leader<'p>(output: &Obj<'p>) -> PyResult<Bound<'p, PyList>> {
    extract(output, "team_leader")
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let extractors = PyDict::new(m.py());
    m.add_function(wrap_pyfunction!(extract_pd, m)?)?;
    extractors.set_item("pd", m.getattr("extract_pd")?)?;
    m.add_function(wrap_pyfunction!(extract_researcher, m)?)?;
    extractors.set_item("researcher", m.getattr("extract_researcher")?)?;
    m.add_function(wrap_pyfunction!(extract_marketer, m)?)?;
    extractors.set_item("marketer", m.getattr("extract_marketer")?)?;
    m.add_function(wrap_pyfunction!(extract_scriptwriter, m)?)?;
    extractors.set_item("scriptwriter", m.getattr("extract_scriptwriter")?)?;
    m.add_function(wrap_pyfunction!(extract_art_director, m)?)?;
    extractors.set_item("art_director", m.getattr("extract_art_director")?)?;
    m.add_function(wrap_pyfunction!(extract_sound_designer, m)?)?;
    extractors.set_item("sound_designer", m.getattr("extract_sound_designer")?)?;
    m.add_function(wrap_pyfunction!(extract_editor, m)?)?;
    extractors.set_item("editor", m.getattr("extract_editor")?)?;
    m.add_function(wrap_pyfunction!(extract_qa, m)?)?;
    extractors.set_item("qa", m.getattr("extract_qa")?)?;
    m.add_function(wrap_pyfunction!(extract_team_leader, m)?)?;
    extractors.set_item("team_leader", m.getattr("extract_team_leader")?)?;
    m.add("EXTRACTORS", extractors)?;
    for (name, value) in [
        ("BRIEF", "brief"),
        ("RESEARCH", "research"),
        ("HOOK", "hook"),
        ("SCRIPT", "script"),
        ("STYLE", "style"),
        ("VISUAL", "visual"),
        ("VOICE", "voice"),
        ("MUSIC", "music"),
        ("SFX", "sfx"),
        ("CUTS", "cuts"),
        ("NOTES", "notes"),
        ("QA", "qa"),
        ("TEAM", "team"),
    ] {
        m.add(format!("CATEGORY_{name}"), value)?;
    }
    m.add_function(wrap_pyfunction!(_as_list, m)?)?;
    m.add_function(wrap_pyfunction!(_stringify, m)?)?;
    m.add_function(wrap_pyfunction!(_truncate_title, m)?)
}
