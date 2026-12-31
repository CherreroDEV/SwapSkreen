//! `%USERPROFILE%\.swapskreen\config.toml`
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use swap_core::Settings;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    pub general: General,
    pub automation: Settings,
    pub hotkeys: Hotkeys,
    pub games: Vec<Game>,
    pub desktop_agents: Vec<DesktopAgent>,
}

/// Aplicación de escritorio sin hooks que se trata como un agente más.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DesktopAgent {
    /// Identificador estable: `desktop:<id>`.
    pub id: String,
    pub name: String,
    pub exe: String,
    /// Parte de la aplicación que se vigila, si comparte ventana con otra que ya tiene hooks.
    pub section: String,
    pub detection: Detection,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Detection {
    #[default]
    Uia,
    EnterVisual,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    /// Identificador estable del monitor. Vacío: el principal.
    pub target_monitor: String,
    pub sound: bool,
    /// Programas cuyas ventanas cuentan como desarrollo aunque no tengan un agente.
    pub dev_apps: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hotkeys {
    pub force_game: String,
    pub toggle_automation: String,
    pub next_ready: String,
    pub mark_read: String,
    pub postpone_return: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Game {
    pub name: String,
    pub exe: String,
    /// Parte del título. Vacío: cualquiera.
    pub title_pattern: String,
    pub pause: Pause,
    pub pause_key: String,
    pub pause_delay_ms: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pause {
    #[default]
    Key,
    Native,
    None,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: 1,
            general: General::default(),
            automation: Settings::default(),
            hotkeys: Hotkeys::default(),
            games: Vec::new(),
            desktop_agents: vec![
                DesktopAgent::chat("claude-chat", "Claude Desktop (Chat)", "claude.exe"),
                DesktopAgent::chat("chatgpt-chat", "ChatGPT Desktop (Chat)", "ChatGPT.exe"),
            ],
        }
    }
}

impl DesktopAgent {
    fn chat(id: &str, name: &str, exe: &str) -> Self {
        DesktopAgent {
            id: id.into(),
            name: name.into(),
            exe: exe.into(),
            section: "chat".into(),
            detection: Detection::Uia,
            enabled: false,
        }
    }
}

impl Default for DesktopAgent {
    fn default() -> Self {
        DesktopAgent {
            id: String::new(),
            name: String::new(),
            exe: String::new(),
            section: String::new(),
            detection: Detection::Uia,
            enabled: true,
        }
    }
}

impl Default for General {
    fn default() -> Self {
        General {
            target_monitor: String::new(),
            sound: true,
            dev_apps: ["WindowsTerminal.exe", "Code.exe", "Cursor.exe", "claude.exe", "ChatGPT.exe"].map(String::from).to_vec(),
        }
    }
}

impl Default for Hotkeys {
    fn default() -> Self {
        Hotkeys {
            force_game: "Ctrl+Alt+G".into(),
            toggle_automation: "Ctrl+Alt+P".into(),
            next_ready: "Ctrl+Alt+N".into(),
            mark_read: "Ctrl+Alt+L".into(),
            postpone_return: "Ctrl+Alt+Z".into(),
        }
    }
}

impl Default for Game {
    fn default() -> Self {
        Game {
            name: String::new(),
            exe: String::new(),
            title_pattern: String::new(),
            pause: Pause::Key,
            pause_key: "Esc".into(),
            pause_delay_ms: 120,
        }
    }
}

impl Game {
    pub fn matches(&self, exe: &str, title: &str) -> bool {
        (!self.exe.is_empty() || !self.title_pattern.is_empty())
            && (self.exe.is_empty() || self.exe.eq_ignore_ascii_case(exe))
            && title.to_lowercase().contains(&self.title_pattern.to_lowercase())
    }
}

/// `SWAPSKREEN_HOME` permite aislar las pruebas.
pub fn home() -> PathBuf {
    if let Some(p) = std::env::var_os("SWAPSKREEN_HOME").filter(|p| !p.is_empty()) {
        return p.into();
    }
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".swapskreen")
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let c: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        let a = &c.automation;
        if c.version != 1 {
            return Err(format!("versión de configuración no admitida: {}", c.version));
        }
        if !(500..=10_000).contains(&a.grace_ms) {
            return Err("grace_ms debe estar entre 500 y 10000".into());
        }
        if a.visible_read_ms < 1_000 {
            return Err("visible_read_ms debe ser 1000 o más".into());
        }
        if a.user_active_ms < 5_000 {
            return Err("user_active_ms debe ser 5000 o más".into());
        }
        for (i, d) in c.desktop_agents.iter().enumerate() {
            if d.id.is_empty() || d.exe.is_empty() {
                return Err("cada [[desktop_agents]] necesita id y exe".into());
            }
            if c.desktop_agents[..i].iter().any(|o| o.id == d.id) {
                return Err(format!("id repetido en [[desktop_agents]]: {}", d.id));
            }
        }
        Ok(c)
    }

    /// Lee la configuración; si no existe, la crea con los valores por defecto.
    /// Un archivo dañado no se modifica nunca: se devuelve el error.
    pub fn load(dir: &Path) -> Result<Config, String> {
        let path = dir.join("config.toml");
        match std::fs::read_to_string(&path) {
            Ok(text) => Config::parse(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let c = Config::default();
                c.save(dir).map_err(|e| e.to_string())?;
                Ok(c)
            }
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        write_atomic(&dir.join("config.toml"), &text)
    }
}

/// Nunca deja el archivo a medias.
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_round_trips() {
        let text = toml::to_string_pretty(&Config::default()).unwrap();
        assert!(text.contains("visible_read_ms = 15000"));
        assert_eq!(Config::parse(&text).unwrap(), Config::default());
    }

    #[test]
    fn partial_file_keeps_defaults() {
        let c = Config::parse("[automation]\nvisible_read_ms = 20000\nmode = \"all\"\n[[games]]\nexe = \"x.exe\"").unwrap();
        assert_eq!(c.automation.visible_read_ms, 20_000);
        assert_eq!(c.automation.grace_ms, 3_000);
        assert_eq!(c.games[0].pause_key, "Esc");
    }

    #[test]
    fn typos_and_bad_ranges_are_errors() {
        for bad in [
            "[automation]\nvisible_read = 1",
            "[automation]\ngrace_ms = 100",
            "[automation]\nvisible_read_ms = 0",
            "version = 2",
            "[[desktop_agents]]\nname = \"sin id\"",
            "[[desktop_agents]]\nid=\"a\"\nexe=\"x\"\n[[desktop_agents]]\nid=\"a\"\nexe=\"y\"",
            "esto no es toml",
        ] {
            assert!(Config::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn broken_file_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("swapcfg-{}", std::process::id()));
        assert_eq!(Config::load(&dir).unwrap(), Config::default());
        std::fs::write(dir.join("config.toml"), "roto = [").unwrap();
        assert!(Config::load(&dir).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("config.toml")).unwrap(), "roto = [");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn game_matching() {
        let g = Game { exe: "Sim.exe".into(), title_pattern: "vuelo".into(), ..Game::default() };
        assert!(g.matches("sim.EXE", "Mi Vuelo 3"));
        assert!(!g.matches("sim.exe", "menú"));
        assert!(!Game::default().matches("a.exe", "b"));
    }
}
