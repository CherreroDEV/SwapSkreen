use serde_json::Value;
use sha2::{Digest, Sha256};
use swap_ipc::{Background, Kind, Tasks};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Claude,
    Codex,
}

impl Source {
    pub fn parse(s: &str) -> Option<Source> {
        match s {
            "claude" => Some(Source::Claude),
            "codex" => Some(Source::Codex),
            _ => None,
        }
    }
    pub fn wire_name(self) -> &'static str {
        match self {
            Source::Claude => "claude-code",
            Source::Codex => "codex",
        }
    }
}

/// Lo único que se conserva del hook.
#[derive(Debug, PartialEq, Eq)]
pub struct Translated {
    pub kind: Kind,
    pub session_id: String,
    pub turn_id: Option<String>,
    pub fingerprint: Option<String>,
    pub tool_started_at: Option<u64>,
    pub background: Background,
    pub tasks: Option<Tasks>,
    pub automatic: bool,
    pub cwd_name: String,
}

/// `None`: el suceso no afecta al estado.
pub fn translate(source: Source, input: &Value, now: u64) -> Option<Translated> {
    let text = |k: &str| input[k].as_str();
    let event = text("hook_event_name")?;
    // ChatGPT Desktop abre sesiones internas de un par de segundos al terminar cada respuesta.
    // No se guardan en disco, y eso las distingue de las del usuario.
    if source == Source::Codex && input.get("transcript_path").is_some_and(Value::is_null) {
        return None;
    }
    let mut fingerprint = None;
    let mut tool_started_at = None;
    let mut background = Background::default();
    let kind = match event {
        // Tras compactar, la sesión sigue a mitad de turno.
        "SessionStart" if text("source") == Some("compact") => return None,
        "SessionStart" => Kind::SessionStarted,
        "SessionEnd" => Kind::SessionEnded,
        "UserPromptSubmit" => Kind::PromptSubmitted,
        "PermissionRequest" => {
            fingerprint = Some(fingerprint_of(source, input)?);
            Kind::PermissionRequested
        }
        "PreToolUse" if waits_for_user(text("tool_name")?) => {
            fingerprint = Some(fingerprint_of(source, input)?);
            Kind::QuestionAsked
        }
        "Notification" => match text("notification_type")? {
            "permission_prompt" | "elicitation_dialog" | "elicitation_url_dialog" => Kind::PermissionRequested,
            _ => return None,
        },
        "PostToolUse" | "PostToolUseFailure" => {
            fingerprint = Some(fingerprint_of(source, input)?);
            tool_started_at = input["duration_ms"].as_u64().map(|d| now.saturating_sub(d));
            Kind::ToolFinished
        }
        "Stop" => {
            for task in input["background_tasks"].as_array().into_iter().flatten() {
                match task["type"].as_str() {
                    Some("subagent" | "workflow" | "teammate") => background.agents += 1,
                    _ => background.shells += 1,
                }
            }
            Kind::TurnCompleted
        }
        "TaskCreated" | "TaskCompleted" => Kind::TaskChanged,
        "StopFailure" => Kind::TurnFailed,
        "Interrupt" => Kind::TurnInterrupted,
        _ => return None,
    };
    // Un subagente puede pedir permiso, pero su ciclo de vida no es el de la sesión.
    let from_subagent = input["agent_id"].is_string();
    if from_subagent && !matches!(kind, Kind::PermissionRequested | Kind::QuestionAsked | Kind::ToolFinished) {
        return None;
    }
    Some(Translated {
        kind,
        session_id: text("session_id")?.to_owned(),
        turn_id: text("turn_id").map(str::to_owned),
        fingerprint,
        tool_started_at,
        background,
        tasks: tasks_of(event, input),
        automatic: text("prompt").is_some_and(crate::title::is_automatic),
        cwd_name: text("cwd").and_then(|p| p.rsplit(['\\', '/']).find(|s| !s.is_empty())).unwrap_or("").to_owned(),
    })
}

/// Recuento de tareas, sin sus nombres. `update_plan` es de Codex; `TodoWrite`, de Claude Code antiguo.
fn tasks_of(event: &str, input: &Value) -> Option<Tasks> {
    let id = || input["task_id"].as_str().map(str::to_owned);
    match event {
        "TaskCreated" => id().map(Tasks::Created),
        "TaskCompleted" => id().map(Tasks::Completed),
        // El plan de un subagente no es el de la sesión.
        "PostToolUse" if !input["agent_id"].is_string() => {
            let steps = match input["tool_name"].as_str()? {
                "update_plan" => &input["tool_input"]["plan"],
                "TodoWrite" => &input["tool_input"]["todos"],
                _ => return None,
            }
            .as_array()?;
            let done = steps.iter().filter(|s| s["status"] == "completed").count();
            Some(Tasks::Plan { done: done as u32, total: steps.len() as u32 })
        }
        _ => None,
    }
}

fn waits_for_user(tool: &str) -> bool {
    matches!(tool, "AskUserQuestion" | "ExitPlanMode")
}

/// Identifica herramienta y argumentos sin poder reconstruirlos.
fn fingerprint_of(source: Source, input: &Value) -> Option<String> {
    let tool = input["tool_name"].as_str()?;
    let args = &input["tool_input"];
    let mut data = tool.to_owned();
    if waits_for_user(tool) {
        // Al terminar, sus argumentos ya incluyen la respuesta.
    } else if source == Source::Codex && args["command"].is_string() {
        // Codex añade una descripción solo al pedir permiso.
        data += &args["command"].to_string();
    } else {
        canonical(args, &mut data);
    }
    let hash = Sha256::digest(data.as_bytes());
    Some(hash[..16].iter().map(|b| format!("{b:02x}")).collect())
}

/// JSON con las claves ordenadas: el orden puede variar entre hooks.
fn canonical(v: &Value, out: &mut String) {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<_> = m.keys().collect();
            keys.sort();
            out.push('{');
            for k in keys {
                *out += &Value::from(k.as_str()).to_string();
                out.push(':');
                canonical(&m[k], out);
                out.push(',');
            }
            out.push('}');
        }
        Value::Array(a) => {
            out.push('[');
            for x in a {
                canonical(x, out);
                out.push(',');
            }
            out.push(']');
        }
        other => *out += &other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cc(mut v: Value) -> Option<Translated> {
        v["session_id"] = json!("s1");
        v["cwd"] = json!("C:\\DEV2\\Proyecto\\");
        translate(Source::Claude, &v, 10_000)
    }

    #[test]
    fn maps_the_lifecycle() {
        for (event, kind) in [
            ("SessionStart", Kind::SessionStarted),
            ("SessionEnd", Kind::SessionEnded),
            ("UserPromptSubmit", Kind::PromptSubmitted),
            ("Stop", Kind::TurnCompleted),
            ("StopFailure", Kind::TurnFailed),
            ("Interrupt", Kind::TurnInterrupted),
        ] {
            let v = json!({"hook_event_name": event, "session_id": "s1", "cwd": "/home/u/repo"});
            for source in [Source::Claude, Source::Codex] {
                let t = translate(source, &v, 0).unwrap();
                assert_eq!((t.kind, t.cwd_name.as_str()), (kind, "repo"));
            }
        }
    }

    #[test]
    fn permission_and_result_share_fingerprint() {
        let ask = cc(json!({"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"npm t","timeout":5}})).unwrap();
        let end = cc(json!({"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"timeout":5,"command":"npm t"},"duration_ms":4000})).unwrap();
        let other = cc(json!({"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"ls"}})).unwrap();
        assert_eq!(ask.fingerprint, end.fingerprint);
        assert_ne!(ask.fingerprint, other.fingerprint);
        assert_eq!((end.tool_started_at, other.tool_started_at), (Some(6_000), None));
        assert_eq!(ask.cwd_name, "Proyecto");
    }

    #[test]
    fn codex_description_does_not_change_fingerprint() {
        let v = |e: &str, input: Value| json!({"hook_event_name":e,"session_id":"s","tool_name":"Bash","tool_input":input});
        let a = translate(Source::Codex, &v("PermissionRequest", json!({"command":"ls","description":"por qué"})), 0).unwrap();
        let b = translate(Source::Codex, &v("PostToolUse", json!({"command":"ls"})), 0).unwrap();
        assert_eq!(a.fingerprint, b.fingerprint);
    }

    #[test]
    fn question_matches_its_answer() {
        let q = cc(json!({"hook_event_name":"PreToolUse","tool_name":"AskUserQuestion","tool_input":{"questions":[1]}})).unwrap();
        let a = cc(json!({"hook_event_name":"PostToolUse","tool_name":"AskUserQuestion","tool_input":{"questions":[1],"answers":{"x":"y"}}})).unwrap();
        assert_eq!(q.kind, Kind::QuestionAsked);
        assert_eq!(q.fingerprint, a.fingerprint);
    }

    #[test]
    fn counts_background_work() {
        let t = cc(json!({"hook_event_name":"Stop","background_tasks":[{"type":"subagent"},{"type":"shell"},{"type":"workflow"}]})).unwrap();
        assert_eq!(t.background, Background { agents: 2, shells: 1 });
    }

    #[test]
    fn ignores_codex_sessions_without_transcript() {
        let mut v = json!({"hook_event_name":"UserPromptSubmit","session_id":"s","transcript_path":null});
        assert_eq!(translate(Source::Codex, &v, 0), None);
        v["transcript_path"] = json!("rollout.jsonl");
        assert!(translate(Source::Codex, &v, 0).is_some());
        v.as_object_mut().unwrap().remove("transcript_path");
        assert!(translate(Source::Codex, &v, 0).is_some(), "versiones que no lo informan");
    }

    #[test]
    fn counts_tasks_without_their_names() {
        let t = cc(json!({"hook_event_name":"TaskCreated","task_id":"1","task_subject":"secreto"})).unwrap();
        assert_eq!((t.kind, t.tasks.clone()), (Kind::TaskChanged, Some(Tasks::Created("1".into()))));
        assert!(!format!("{t:?}").contains("secreto"));
        let plan = json!({"plan":[{"step":"a","status":"completed"},{"step":"b","status":"in_progress"},{"step":"c","status":"pending"}]});
        let t = cc(json!({"hook_event_name":"PostToolUse","tool_name":"update_plan","tool_input":plan})).unwrap();
        assert_eq!((t.kind, t.tasks), (Kind::ToolFinished, Some(Tasks::Plan { done: 1, total: 3 })));
        let sub = cc(json!({"hook_event_name":"PostToolUse","agent_id":"x","tool_name":"update_plan","tool_input":plan})).unwrap();
        assert_eq!(sub.tasks, None);
    }

    #[test]
    fn ignores_noise() {
        for v in [
            json!({"hook_event_name":"SessionStart","source":"compact"}),
            json!({"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{}}),
            json!({"hook_event_name":"Notification","notification_type":"idle_prompt"}),
            json!({"hook_event_name":"Stop","agent_id":"sub"}),
            json!({"hook_event_name":"Nuevo"}),
            json!({}),
        ] {
            assert_eq!(cc(v.clone()), None, "{v}");
        }
        let sub = json!({"hook_event_name":"PermissionRequest","agent_id":"sub","tool_name":"Bash","tool_input":{}});
        assert_eq!(cc(sub).unwrap().kind, Kind::PermissionRequested);
    }
}
