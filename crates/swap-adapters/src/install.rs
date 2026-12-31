//! Entradas de hooks en `~/.claude/settings.json` y `~/.codex/hooks.json`.
//! Calcular el cambio y escribirlo son pasos separados: antes se enseña el diff.
use crate::Source;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

const RELAY: &str = "swap-hook.exe";

#[derive(Debug)]
pub struct Change {
    pub path: PathBuf,
    /// `None`: el archivo no existe.
    before: Option<String>,
    after: String,
}

fn env_dir(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(default))
}

pub fn target(source: Source) -> PathBuf {
    match source {
        Source::Claude => env_dir("CLAUDE_CONFIG_DIR", ".claude").join("settings.json"),
        Source::Codex => env_dir("CODEX_HOME", ".codex").join("hooks.json"),
    }
}

/// `relay`: ruta de `swap-hook.exe`, o `None` para desinstalar.
pub fn plan(source: Source, path: &Path, relay: Option<&Path>) -> Result<Change, String> {
    if source == Source::Codex && relay.is_some() {
        let config = std::fs::read_to_string(path.with_file_name("config.toml")).unwrap_or_default();
        if config.lines().any(|l| l.trim_start().trim_start_matches('[').starts_with("hooks")) {
            return Err("tu config.toml de Codex ya declara hooks; mezclar los dos formatos no es recomendable y hay que añadirlos a mano".into());
        }
    }
    let before = match std::fs::read_to_string(path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let after = edit(source, before.as_deref(), relay).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Change { path: path.to_owned(), before, after })
}

impl Change {
    pub fn is_empty(&self) -> bool {
        self.before.as_deref().unwrap_or("") == self.after
    }

    pub fn diff(&self) -> String {
        let name = self.path.display().to_string();
        similar::TextDiff::from_lines(self.before.as_deref().unwrap_or(""), &self.after)
            .unified_diff()
            .context_radius(3)
            .header(if self.before.is_some() { &name } else { "(no existe)" }, &name)
            .to_string()
    }

    /// Copia de seguridad y escritura. Devuelve la ruta de la copia.
    pub fn apply(&self, backups: &Path, stamp: &str) -> Result<Option<PathBuf>, String> {
        let now = std::fs::read_to_string(&self.path).ok();
        if now != self.before {
            return Err("el archivo ha cambiado desde que se calculó el diff; no se ha modificado".into());
        }
        let backup = match &self.before {
            None => None,
            Some(text) => {
                let parent = self.path.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy();
                let name = self.path.file_name().unwrap_or_default().to_string_lossy();
                let file = backups.join(format!("{stamp}-{}-{name}", parent.trim_start_matches('.')));
                swap_config::write_atomic(&file, text).map_err(|e| e.to_string())?;
                Some(file)
            }
        };
        swap_config::write_atomic(&self.path, &self.after).map_err(|e| e.to_string())?;
        Ok(backup)
    }
}

fn edit(source: Source, before: Option<&str>, relay: Option<&Path>) -> Result<String, String> {
    let text = before.unwrap_or("").trim_start_matches('\u{feff}');
    let mut root: Value = if text.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(text).map_err(|e| format!("no es JSON válido, no se toca: {e}"))?
    };
    let obj = root.as_object_mut().ok_or("se esperaba un objeto JSON")?;
    let mut hooks = match obj.get("hooks") {
        None => Map::new(),
        Some(Value::Object(m)) => m.clone(),
        Some(_) => return Err("«hooks» no es un objeto".into()),
    };
    let had = hooks.clone();
    remove_ours(&mut hooks);
    if let Some(relay) = relay {
        for (event, group) in entries(source, relay)? {
            let list = hooks.entry(event).or_insert_with(|| json!([]));
            list.as_array_mut().ok_or("un evento de «hooks» no es una lista")?.push(group);
        }
    }
    if hooks == had {
        return Ok(before.unwrap_or("").to_owned());
    }
    if hooks.is_empty() {
        obj.shift_remove("hooks");
    } else {
        obj.insert("hooks".into(), Value::Object(hooks));
    }
    let mut out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    if before.is_none_or(|t| t.ends_with('\n')) {
        out.push('\n');
    }
    if before.is_some_and(|t| t.contains("\r\n")) {
        out = out.replace('\n', "\r\n");
    }
    Ok(out)
}

/// Quita solo nuestras entradas y los contenedores que queden vacíos por ello.
fn remove_ours(hooks: &mut Map<String, Value>) {
    hooks.retain(|_, groups| {
        let Some(list) = groups.as_array_mut() else { return true };
        let mut touched = false;
        list.retain_mut(|g| {
            let Some(handlers) = g["hooks"].as_array_mut() else { return true };
            let n = handlers.len();
            handlers.retain(|h| !h["command"].as_str().is_some_and(|c| c.contains(RELAY)));
            touched |= handlers.len() != n;
            handlers.len() == n || !handlers.is_empty()
        });
        !(touched && list.is_empty())
    });
}

fn entries(source: Source, relay: &Path) -> Result<Vec<(&'static str, Value)>, String> {
    let exe = relay.to_str().ok_or("la ruta del relé no es texto válido")?;
    // (evento, filtro, en segundo plano)
    let list: &[(&str, Option<&str>, bool)] = match source {
        Source::Claude => &[
            ("SessionStart", None, false),
            ("SessionEnd", None, false),
            ("UserPromptSubmit", None, false),
            ("PermissionRequest", None, false),
            ("PreToolUse", Some("AskUserQuestion|ExitPlanMode"), false),
            ("Notification", Some("permission_prompt|elicitation_dialog|elicitation_url_dialog"), false),
            ("PostToolUse", None, true),
            ("PostToolUseFailure", None, true),
            ("Stop", None, false),
            ("StopFailure", None, false),
            ("Interrupt", None, false),
            ("TaskCreated", None, false),
            ("TaskCompleted", None, false),
        ],
        Source::Codex => &[
            ("SessionStart", None, false),
            ("SessionEnd", None, false),
            ("UserPromptSubmit", None, false),
            ("PermissionRequest", None, false),
            ("PostToolUse", None, true),
            ("Stop", None, false),
            ("Interrupt", None, false),
        ],
    };
    Ok(list
        .iter()
        .map(|&(event, matcher, background)| {
            let mut h = match source {
                // Forma directa, sin intérprete de por medio.
                Source::Claude => json!({"type": "command", "command": exe, "args": ["claude"], "timeout": 2}),
                Source::Codex if exe.contains(' ') => {
                    json!({"type": "command", "command": format!("\"{exe}\" codex"), "timeout": 2})
                }
                Source::Codex => json!({"type": "command", "command": format!("{exe} codex"), "timeout": 2}),
            };
            if background {
                h["async"] = json!(true);
            }
            let mut group = json!({});
            if let Some(m) = matcher {
                group["matcher"] = json!(m);
            }
            group["hooks"] = json!([h]);
            (event, group)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Users\u\.swapskreen\bin\swap-hook.exe";

    fn install(source: Source, text: Option<&str>) -> String {
        edit(source, text, Some(Path::new(EXE))).unwrap()
    }

    #[test]
    fn keeps_everything_else_and_order() {
        let before = "{\n  \"theme\": \"dark\",\n  \"hooks\": {\n    \"Stop\": [\n      {\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"mio.exe\"\n          }\n        ]\n      }\n    ]\n  },\n  \"model\": \"x\"\n}\n";
        let after = install(Source::Claude, Some(before));
        let v: Value = serde_json::from_str(&after).unwrap();
        assert_eq!(v.as_object().unwrap().keys().collect::<Vec<_>>(), ["theme", "hooks", "model"]);
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "mio.exe");
        assert_eq!(v["hooks"]["Stop"][1]["hooks"][0]["command"], EXE);
        assert_eq!(v["hooks"].as_object().unwrap().len(), 13);
        // Desinstalar devuelve exactamente el original.
        assert_eq!(edit(Source::Claude, Some(&after), None).unwrap(), before);
    }

    #[test]
    fn installing_twice_changes_nothing() {
        for s in [Source::Claude, Source::Codex] {
            let once = install(s, None);
            assert_eq!(install(s, Some(&once)), once);
        }
    }

    #[test]
    fn uninstall_leaves_foreign_empties_and_untouched_files() {
        let text = "{ \"hooks\": {\"Stop\": []} }";
        assert_eq!(edit(Source::Claude, Some(text), None).unwrap(), text);
    }

    #[test]
    fn preserves_line_endings_and_missing_final_newline() {
        let after = install(Source::Claude, Some("{\r\n  \"a\": 1\r\n}"));
        assert!(after.ends_with('}') && !after.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn refuses_what_it_does_not_understand() {
        for bad in ["{ // nota\n}", "[]", "{\"hooks\": 3}"] {
            assert!(edit(Source::Claude, Some(bad), Some(Path::new(EXE))).is_err(), "{bad}");
        }
    }

    #[test]
    fn codex_timeouts_respect_the_limit() {
        let v: Value = serde_json::from_str(&install(Source::Codex, None)).unwrap();
        for groups in v["hooks"].as_object().unwrap().values() {
            assert!(groups[0]["hooks"][0]["timeout"].as_u64().unwrap() <= 3);
        }
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], format!("{EXE} codex"));
    }

    #[test]
    fn backs_up_and_detects_races() {
        let dir = std::env::temp_dir().join(format!("swapinst-{}", std::process::id()));
        let file = dir.join(".claude").join("settings.json");
        swap_config::write_atomic(&file, "{\n  \"a\": 1\n}\n").unwrap();
        let c = plan(Source::Claude, &file, Some(Path::new(EXE))).unwrap();
        assert!(c.diff().contains("+  \"hooks\""));
        std::fs::write(&file, "{}").unwrap();
        assert!(c.apply(&dir, "1").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
        let c = plan(Source::Claude, &file, Some(Path::new(EXE))).unwrap();
        let backup = c.apply(&dir, "2").unwrap().unwrap();
        assert_eq!(std::fs::read_to_string(backup).unwrap(), "{}");
        assert!(plan(Source::Claude, &file, Some(Path::new(EXE))).unwrap().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
