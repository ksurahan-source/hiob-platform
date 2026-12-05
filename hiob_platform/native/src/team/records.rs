use super::*;
use pyo3::types::PyList;

#[pyfunction(signature=(client,*,run_id,keyword))]
fn create_team<'p>(client: &Obj<'p>, run_id: &str, keyword: &str) -> PyResult<Obj<'p>> {
    insert(
        client,
        "agent_team",
        &fields!(client.py();"run_id"=>run_id,"keyword"=>keyword,"status"=>"assembling"),
    )
}

#[pyfunction(signature=(client,team_id,**fields))]
fn update_team<'p>(
    client: &Obj<'p>,
    team_id: &str,
    fields: Option<&Bound<'p, PyDict>>,
) -> PyResult<Obj<'p>> {
    update(
        client,
        "agent_team",
        team_id,
        &fields.cloned().unwrap_or_else(|| PyDict::new(client.py())),
    )
}

#[pyfunction(signature=(client,*,team_id,role_code,step_index,parent_call_id=None,input=None,model=None))]
fn create_call<'p>(
    client: &Obj<'p>,
    team_id: &str,
    role_code: &str,
    step_index: i64,
    parent_call_id: Option<&str>,
    input: Option<&Bound<'p, PyDict>>,
    model: Option<&str>,
) -> PyResult<Obj<'p>> {
    let input = input.cloned().unwrap_or_else(|| PyDict::new(client.py()));
    insert(
        client,
        "agent_call",
        &fields!(client.py();"team_id"=>team_id,"role_code"=>role_code,"step_index"=>step_index,"parent_call_id"=>parent_call_id,"status"=>"queued","input"=>input,"model"=>model),
    )
}

#[pyfunction]
fn start_call<'p>(client: &Obj<'p>, call_id: &str) -> PyResult<Obj<'p>> {
    update(
        client,
        "agent_call",
        call_id,
        &fields!(client.py();"status"=>"running","started_at"=>"now()"),
    )
}

#[pyfunction(signature=(client,call_id,*,output=None,tokens_in=0,tokens_out=0,cost_usd=0.0,error=None))]
fn finish_call<'p>(
    client: &Obj<'p>,
    call_id: &str,
    output: Option<&Obj<'p>>,
    tokens_in: i64,
    tokens_out: i64,
    cost_usd: f64,
    error: Option<&Obj<'p>>,
) -> PyResult<Obj<'p>> {
    let failed = error.map(|e| e.is_truthy()).transpose()?.unwrap_or(false);
    let payload = fields!(client.py();"status"=>if failed{"error"}else{"ok"},"ended_at"=>"now()","tokens_in"=>tokens_in,"tokens_out"=>tokens_out,"cost_usd"=>cost_usd);
    if let Some(out) = output {
        payload.set_item("output", out)?;
    }
    if let Some(e) = error {
        payload.set_item("error", e)?;
    }
    update(client, "agent_call", call_id, &payload)
}

#[pyfunction(signature=(client,*,team_id,run_id,step_index,meeting_type,speaker_role,audience_roles=None,source_call_id=None,summary,decisions=None,open_questions=None,next_actions=None,refs=None))]
fn create_meeting_note<'p>(
    client: &Obj<'p>,
    team_id: &str,
    run_id: &str,
    step_index: i64,
    meeting_type: &str,
    speaker_role: Option<&str>,
    audience_roles: Option<&Obj<'p>>,
    source_call_id: Option<&str>,
    summary: &str,
    decisions: Option<&Obj<'p>>,
    open_questions: Option<&Obj<'p>>,
    next_actions: Option<&Obj<'p>>,
    refs: Option<&Obj<'p>>,
) -> PyResult<Obj<'p>> {
    let py = client.py();
    let payload = fields!(py;"team_id"=>team_id,"run_id"=>run_id,"step_index"=>step_index,"meeting_type"=>meeting_type,"speaker_role"=>speaker_role,"source_call_id"=>source_call_id,"summary"=>summary);
    for (k, v) in [
        ("audience_roles", audience_roles),
        ("decisions", decisions),
        ("open_questions", open_questions),
        ("next_actions", next_actions),
        ("refs", refs),
    ] {
        let val = match v {
            Some(v) if v.is_truthy()? => v.clone(),
            _ => PyList::empty(py).into_any(),
        };
        payload.set_item(k, val)?;
    }
    let send = || data(table(client, "agent_meeting")?.call_method1("insert", (&payload,))?);
    let rows = match send() {
        Err(e) if e.is_instance_of::<pyo3::exceptions::PyException>(py) => {
            payload.del_item("refs")?;
            send()?
        }
        other => other?,
    };
    first(rows)
}

#[pyfunction]
fn load_role<'p>(client: &Obj<'p>, role_code: &str) -> PyResult<Obj<'p>> {
    data(
        table(client, "agent_role")?
            .call_method1("select", ("*",))?
            .call_method1("eq", ("code", role_code))?
            .call_method0("single")?,
    )
}
pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {($($name:ident),*)=>{$(m.add_function(wrap_pyfunction!($name,m)?)?;)*};}
    add!(
        create_team,
        update_team,
        create_call,
        start_call,
        finish_call,
        create_meeting_note,
        load_role
    );
    Ok(())
}
