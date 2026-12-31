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
    pub hud: Hud,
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
    /// Parte del título de su ventana. Vacío: cualquiera.
    pub title_pattern: String,
    /// En esta aplicación se envía con Ctrl+Enter.
    pub ctrl_enter_sends: bool,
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
pub struct Hud {
    /// Monitor donde se dejó. Vacío, o si no está conectado: el objetivo.
    pub monitor: String,
    pub in_game: HudInGame,
    /// Vacío: el primer monitor que no sea el objetivo.
    pub secondary_monitor: String,
    pub secondary_corner: Corner,
    /// Porcentaje.
    pub opacity: u8,
    pub collapsed: bool,
    /// Mostrar en qué trabaja cada agente; si no, solo la carpeta del proyecto.
    pub task_titles: bool,
    /// Posición dentro del espacio libre del monitor: 0 es izquierda o arriba, 1 derecha o abajo.
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HudInGame {
    #[default]
    Hidden,
    Secondary,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Default for Hud {
    fn default() -> Self {
        Hud {
            monitor: String::new(),
            in_game: HudInGame::Hidden,
            secondary_monitor: String::new(),
            secondary_corner: Corner::TopRight,
            opacity: 95,
            collapsed: false,
            task_titles: true,
            // Abajo a la derecha: no tapa pestañas, botones de ventana ni la línea de la terminal.
            x: 1.0,
            y: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    /// Identificador estable del monitor. Vacío: el principal.
    pub target_monitor: String,
    pub sound: bool,
    /// Ofrecer un juego al abrir la versión sin consola.
    pub launcher_on_start: bool,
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
    pub return_no_pause: String,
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
    /// El usuario ha leído la advertencia de `suspend` para este juego.
    pub suspend_confirmed: bool,
    /// Aviso antes de volver; sin valor, el general.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prewarn_ms: Option<u64>,
    /// Quitar la pausa al volver al juego, si la puso SwapSkreen.
    pub resume_on_enter: bool,
    /// Enviar la tecla en todos los saltos, aunque SwapSkreen no pausara el juego.
    pub resume_always: bool,
    /// Vacía: la misma que `pause_key`.
    pub resume_key: String,
    pub resume_delay_ms: u64,
    /// Programas intermedios que no son el juego: actualizadores, consolas, lanzadores.
    pub ignore_exes: Vec<String>,
    /// Al buscar el juego, no se tienen en cuenta ventanas más estrechas (píxeles).
    pub min_window_width: u32,
    /// Acceso directo o programa con el que se abre.
    pub launch_path: String,
    /// Segundos desde 1970; ordena los recientes.
    pub last_played: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pause {
    #[default]
    Key,
    Native,
    None,
    /// Congelar el proceso. Un anti-cheat puede sancionarlo.
    Suspend,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: 1,
            general: General::default(),
            automation: Settings::default(),
            hotkeys: Hotkeys::default(),
            hud: Hud::default(),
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
            title_pattern: String::new(),
            ctrl_enter_sends: false,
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
            title_pattern: String::new(),
            ctrl_enter_sends: false,
            enabled: true,
        }
    }
}

impl Default for General {
    fn default() -> Self {
        General {
            target_monitor: String::new(),
            sound: true,
            launcher_on_start: true,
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
            return_no_pause: "Ctrl+Alt+X".into(),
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
            suspend_confirmed: false,
            prewarn_ms: None,
            resume_on_enter: false,
            resume_always: false,
            resume_key: String::new(),
            resume_delay_ms: 120,
            ignore_exes: Vec::new(),
            min_window_width: 640,
            launch_path: String::new(),
            last_played: 0,
        }
    }
}

impl Game {
    pub fn matches(&self, exe: &str, title: &str) -> bool {
        (!self.exe.is_empty() || !self.title_pattern.is_empty())
            && (self.exe.is_empty() || self.exe.eq_ignore_ascii_case(exe))
            && title.to_lowercase().contains(&self.title_pattern.to_lowercase())
    }

    pub fn resume_key(&self) -> &str {
        if self.resume_key.is_empty() { &self.pause_key } else { &self.resume_key }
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
        c.validate().map_err(|(field, e)| format!("{field}: {e}"))?;
        Ok(c)
    }

    /// Campo que falla y motivo.
    pub fn validate(&self) -> Result<(), (String, String)> {
        let fail = |field: &str, why: &str| Err((field.to_owned(), why.to_owned()));
        let a = &self.automation;
        if self.version != 1 {
            return fail("version", "versión de configuración no admitida");
        }
        for (field, value, min, max) in [
            ("automation.grace_ms", a.grace_ms, 500, 10_000),
            ("automation.reevaluate_after_idle_ms", a.reevaluate_after_idle_ms, 1_000, 600_000),
            ("automation.visible_read_ms", a.visible_read_ms, 1_000, 600_000),
            ("automation.user_active_ms", a.user_active_ms, 5_000, 3_600_000),
            ("automation.prewarn_ms", a.prewarn_ms, 0, 30_000),
            ("automation.postpone_ms", a.postpone_ms, 1_000, 3_600_000),
            ("hud.opacity", self.hud.opacity.into(), 30, 100),
        ] {
            if !(min..=max).contains(&value) {
                return fail(field, &format!("debe estar entre {min} y {max}"));
            }
        }
        if !(0.0..=1.0).contains(&self.hud.x) || !(0.0..=1.0).contains(&self.hud.y) {
            return fail("hud.x", "la posición debe estar entre 0 y 1");
        }
        for (i, g) in self.games.iter().enumerate() {
            let field = |name: &str| format!("games.{i}.{name}");
            if g.pause == Pause::Suspend && !g.suspend_confirmed {
                return fail(&field("pause"), "`suspend` exige aceptar antes su advertencia (suspend_confirmed)");
            }
            if g.pause_delay_ms > 5_000 || g.resume_delay_ms > 5_000 || g.prewarn_ms.is_some_and(|p| p > 30_000) {
                return fail(&field("pause_delay_ms"), "hay una espera demasiado larga");
            }
        }
        for (i, d) in self.desktop_agents.iter().enumerate() {
            if d.id.is_empty() || d.exe.is_empty() {
                return fail("desktop_agents", "cada uno necesita id y exe");
            }
            // Sin título, cualquier pestaña parecería el chat.
            let browser = ["chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "arc.exe"]
                .contains(&d.exe.to_lowercase().as_str());
            if d.enabled && browser && d.detection == Detection::EnterVisual && d.title_pattern.trim().is_empty() {
                return fail(&format!("desktop_agents.{i}.title_pattern"), "en un navegador hace falta parte del título de la página");
            }
            if self.desktop_agents[..i].iter().any(|o| o.id == d.id) {
                return fail("desktop_agents", &format!("id repetido: {}", d.id));
            }
        }
        Ok(())
    }

    /// Identifica el contenido del archivo, también si se editó a mano.
    pub fn revision(dir: &Path) -> String {
        // FNV-1a: detecta cambios, no protege de nada.
        let text = std::fs::read(dir.join("config.toml")).unwrap_or_default();
        format!("{:016x}", text.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)))
    }

    /// Guarda y conserva el archivo anterior como `config.toml.bak`.
    pub fn save_with_backup(&self, dir: &Path) -> std::io::Result<()> {
        let path = dir.join("config.toml");
        if path.exists() {
            std::fs::copy(&path, dir.join("config.toml.bak"))?;
        }
        self.save(dir)
    }

    /// Juegos que se pueden abrir, del más reciente al más antiguo.
    pub fn launchable(&self) -> Vec<&Game> {
        let mut v: Vec<&Game> = self.games.iter().filter(|g| !g.launch_path.is_empty()).collect();
        v.sort_by_key(|g| std::cmp::Reverse(g.last_played));
        v
    }

    /// Asocia un acceso directo con el programa que resultó ser el juego. No duplica perfiles.
    pub fn link_game(&mut self, launch_path: &str, exe: &str, name: &str, now: u64) {
        let same_path = |g: &Game| !g.launch_path.is_empty() && g.launch_path.eq_ignore_ascii_case(launch_path);
        let at = self
            .games
            .iter()
            .position(same_path)
            .or_else(|| self.games.iter().position(|g| !exe.is_empty() && g.exe.eq_ignore_ascii_case(exe)));
        let g = match at {
            Some(i) => &mut self.games[i],
            None => {
                self.games.push(Game { name: name.into(), ..Game::default() });
                self.games.last_mut().expect("recién añadido")
            }
        };
        g.launch_path = launch_path.into();
        if !exe.is_empty() {
            g.exe = exe.into();
        }
        g.last_played = now;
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
            "[[games]]\nexe = \"a.exe\"\npause = \"suspend\"",
            "[[desktop_agents]]\nid=\"w\"\nexe=\"msedge.exe\"\ndetection=\"enter_visual\"",
            "[hud]\nx = 1.5",
            "[hud]\nopacity = 5",
            "[hud]\nin_game = \"encima\"",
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

    #[test]
    fn phase_2_file_still_loads() {
        let c = Config::parse("version = 1\n[hotkeys]\nforce_game = \"Ctrl+Alt+F\"\n[[games]]\nexe = \"a.exe\"\npause_key = \"P\"").unwrap();
        assert_eq!(c.hotkeys.return_no_pause, "Ctrl+Alt+X");
        assert_eq!(c.games[0].resume_key(), "P");
        assert!(!c.games[0].resume_on_enter);
    }

    #[test]
    fn revision_follows_the_file() {
        let dir = std::env::temp_dir().join(format!("swaprev-{}", std::process::id()));
        let mut c = Config::load(&dir).unwrap();
        let before = Config::revision(&dir);
        assert_eq!(before, Config::revision(&dir));
        c.general.sound = false;
        c.save_with_backup(&dir).unwrap();
        assert_ne!(before, Config::revision(&dir));
        assert_eq!(Config::parse(&std::fs::read_to_string(dir.join("config.toml.bak")).unwrap()).unwrap(), Config::default());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn linking_a_game_never_duplicates_it() {
        let mut c = Config::default();
        c.games.push(Game { exe: "Sim.exe".into(), pause_key: "P".into(), ..Game::default() });
        c.link_game("C:\\d\\Sim.url", "sim.exe", "Sim", 5);
        assert_eq!((c.games.len(), c.games[0].pause_key.as_str()), (1, "P"));
        // Lo primero que apareció era un lanzador: se corrige el mismo perfil.
        c.link_game("c:\\D\\sim.url", "Sim-Shipping.exe", "Sim", 6);
        assert_eq!((c.games.len(), c.games[0].exe.as_str()), (1, "Sim-Shipping.exe"));
        c.link_game("C:\\d\\otro.lnk", "", "Otro", 9);
        assert_eq!(c.launchable().iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Otro", ""]);
        assert!(!c.games[1].matches("explorer.exe", "algo"), "sin programa conocido no coincide con nada");
        let text = toml::to_string_pretty(&c).unwrap();
        assert_eq!(Config::parse(&text).unwrap(), c);
    }
}
