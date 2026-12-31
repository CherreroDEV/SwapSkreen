//! En qué trabaja un agente, en pocas palabras. Solo se guarda en memoria y solo lo muestra el HUD.
use serde_json::Value;

const MAX: usize = 36;

/// Del hook `UserPromptSubmit`: el nombre que el usuario puso a la sesión o la primera línea del prompt.
pub fn from_prompt(input: &Value) -> Option<String> {
    if input["hook_event_name"] != "UserPromptSubmit" {
        return None;
    }
    if let Some(named) = input["session_title"].as_str().and_then(|t| shorten(t, MAX)) {
        return Some(named);
    }
    let prompt = input["prompt"].as_str()?;
    if is_automatic(prompt) {
        return None;
    }
    let line = prompt.lines().map(str::trim).find(|l| l.chars().any(char::is_alphanumeric))?;
    // Un prompt puede empezar por una clave pegada: mejor sin título que mostrarla.
    if looks_secret(line) { None } else { shorten(line, MAX) }
}

/// Avisos de tareas programadas, subagentes u otras sesiones: no los ha escrito el usuario.
pub fn is_automatic(prompt: &str) -> bool {
    prompt.trim_start().starts_with('<')
}

fn looks_secret(line: &str) -> bool {
    const WORDS: [&str; 9] =
        ["password", "passwd", "contraseña", "secret", "token", "api key", "api_key", "apikey", "bearer "];
    const PREFIXES: [&str; 9] = ["sk-", "ghp_", "gho_", "github_pat_", "xox", "AKIA", "AIza", "eyJ", "-----BEGIN"];
    let lower = line.to_lowercase();
    WORDS.iter().any(|w| lower.contains(w))
        || line.split(|c: char| c.is_whitespace() || "\"'`=,;()[]{}<>".contains(c)).any(|t| {
            let dense = t.chars().count() >= 20
                && t.chars().any(|c| c.is_ascii_digit())
                && t.chars().any(|c| c.is_ascii_alphabetic())
                && !t.contains(['/', '\\', '.']);
            dense || PREFIXES.iter().any(|p| t.starts_with(p))
        })
}

/// Una línea, sin adornos de Markdown ni caracteres de control, cortada por palabra.
fn shorten(text: &str, max: usize) -> Option<String> {
    let clean: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| !invisible(*c)).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_start_matches(['#', '*', '>', '-', '`', '"', '\'', ' ']).trim_end_matches(['`', '"', '\'', '*', ' ']);
    if !clean.chars().any(char::is_alphanumeric) {
        return None;
    }
    if clean.chars().count() <= max {
        return Some(clean.into());
    }
    let cut: String = clean.chars().take(max - 1).collect();
    let cut = match cut.rfind(' ') {
        Some(i) if cut[..i].chars().count() >= max / 2 => &cut[..i],
        _ => &cut,
    };
    Some(format!("{}…", cut.trim_end_matches([' ', ',', '.', ':', ';'])))
}

/// Marcas de dirección y anchura cero: podrían alterar cómo se lee el resto del HUD.
fn invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// Del título de una ventana o pestaña, si dice algo más que el programa o la carpeta.
pub fn from_window(title: &str, project: &str) -> Option<String> {
    const GENERIC: [&str; 16] = [
        "claude", "claude code", "codex", "codex cli", "chatgpt", "openai codex", "git bash", "powershell",
        "windows powershell", "pwsh", "cmd", "command prompt", "símbolo del sistema", "ubuntu", "terminal", "new chat",
    ];
    // La animación de «trabajando» va delante: ✳, puntos de braille…
    let mut t = title.trim_start_matches(|c: char| !c.is_alphanumeric() && !"¿¡[(/\\".contains(c)).trim();
    loop {
        let before = t;
        for app in ["Claude Code", "Claude", "ChatGPT", "Codex"] {
            for dash in [" — ", " – ", " - ", " | "] {
                t = t.strip_suffix(app).and_then(|r| r.strip_suffix(dash)).unwrap_or(t).trim();
            }
        }
        if t == before {
            break;
        }
    }
    let lower = t.to_lowercase();
    let is_path = t.contains(":\\") || t.contains(":/") || t.starts_with(['/', '~', '\\']) || lower.ends_with(".exe");
    if is_path || GENERIC.contains(&lower.as_str()) || lower == project.to_lowercase() || looks_secret(t) {
        return None;
    }
    shorten(t, 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn prompt(p: &str) -> Option<String> {
        from_prompt(&json!({"hook_event_name": "UserPromptSubmit", "prompt": p}))
    }

    #[test]
    fn first_line_short_and_clean() {
        assert_eq!(prompt("Arregla el login\ny esto no debe salir").as_deref(), Some("Arregla el login"));
        assert_eq!(prompt("\n\n## **Refactor** del módulo\n").as_deref(), Some("Refactor** del módulo"));
        let long = prompt("Añade paginación a la lista de usuarios y revisa los índices").unwrap();
        assert_eq!(long, "Añade paginación a la lista de…");
        assert!(prompt(&"ñ".repeat(500)).unwrap().chars().count() <= MAX);
        assert_eq!(prompt("a\u{202E}b\tc").as_deref(), Some("ab c"));
        assert_eq!(prompt("  \n--- \n"), None);
    }

    #[test]
    fn never_shows_secrets_or_automatic_messages() {
        for bad in [
            "usa sk-abc123 para probar", "mi contraseña es hola", "API_KEY=1234", "ghp_abcdefghijk",
            "a1b2c3d4e5f6a7b8c9d0e1f2", "<task-notification>fin</task-notification>",
        ] {
            assert_eq!(prompt(bad), None, "{bad}");
        }
    }

    #[test]
    fn session_name_wins_and_other_hooks_say_nothing() {
        let v = json!({"hook_event_name": "UserPromptSubmit", "prompt": "hola", "session_title": "Migración"});
        assert_eq!(from_prompt(&v).as_deref(), Some("Migración"));
        assert_eq!(from_prompt(&json!({"hook_event_name": "Stop", "prompt": "hola"})), None);
    }

    #[test]
    fn window_titles() {
        let t = |s| from_window(s, "SwapSkreen");
        assert_eq!(t("✳ Arreglar el login").as_deref(), Some("Arreglar el login"));
        assert_eq!(t("⠂ Arreglar el login").as_deref(), Some("Arreglar el login"));
        assert_eq!(t("SwapSkreen: motor adaptativo — Claude").as_deref(), Some("SwapSkreen: motor adaptativo"));
        for generic in ["Claude", "✳ Claude Code", "SwapSkreen", "swapskreen - Codex", "Git Bash", "C:\\DEV\\x", "~/repo", "pwsh.exe", "", "⠂"] {
            assert_eq!(t(generic), None, "{generic}");
        }
    }
}
