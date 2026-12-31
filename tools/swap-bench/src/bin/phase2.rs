//! Prueba completa de la Fase 2 con Windows Terminal, el relé real y agentes falsos.
//! Toma el control del teclado y del foco alrededor de un minuto. Tiempos de espera acortados.
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};
use swap_ipc::Client;
use swap_win32::input::{KeyCombo, send_combo};
use swap_win32::surface::Uia;
use swap_win32::{focus, monitor, window};

const CONFIG: &str = r#"
[general]
sound = false
[automation]
grace_ms = 1000
reevaluate_after_idle_ms = 2000
composing_ms = 1000
visible_read_ms = 2000
prewarn_ms = 300
[[games]]
name = "falso"
exe = "fake-game.exe"
"#;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

struct Rig {
    dir: PathBuf,
    uia: Uia,
    term: isize,
    game: isize,
    client: Client,
    failures: u32,
}

impl Rig {
    fn check(&mut self, what: &str, ok: bool) {
        println!("{} {what}", if ok { "  ok   " } else { "  FALLO" });
        if !ok {
            self.failures += 1;
            println!("         estado: {}", self.client.get("/v1/state").unwrap_or_default());
            println!("         delante: {}", window::title(window::foreground()));
        }
    }
    fn until(&self, max: u64, f: impl Fn(&Rig) -> bool) -> Option<u64> {
        let t = Instant::now();
        while t.elapsed() < ms(max) {
            if f(self) {
                return Some(t.elapsed().as_millis() as u64);
            }
            sleep(ms(10));
        }
        None
    }
    fn state(&self, session: &str) -> String {
        let text = self.client.get("/v1/state").unwrap_or_default();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        let agents = v["state"]["agents"].as_array().cloned().unwrap_or_default();
        let a = agents.iter().find(|a| a["id"].as_str().is_some_and(|i| i.ends_with(&format!(":{session}"))));
        a.map_or("-".into(), |a| {
            let located = if a["located"] == true { "" } else { "?" };
            format!("{}{located}", a["state"].as_str().unwrap_or(""))
        })
    }
    fn in_game(&self) -> bool {
        window::foreground() == self.game
    }
    fn at(&self, pane: &str) -> bool {
        window::foreground() == self.term && self.uia.view(self.term).focused().as_deref() == Some(pane)
    }
    fn key(&self, k: &str) {
        assert_eq!(window::foreground(), self.term, "la terminal no está delante; no se escribe en otra ventana");
        send_combo(&KeyCombo::parse(k).unwrap(), ms(20));
    }
    /// Como si el usuario hiciera clic en ese panel.
    fn go(&self, pane: &str) {
        self.uia.select(pane).focus();
        sleep(ms(80));
    }
    fn hook(&self, session: &str, fields: &str) {
        std::fs::write(self.dir.join("tmp"), fields).unwrap();
        std::fs::rename(self.dir.join("tmp"), self.dir.join(format!("{session}.cmd"))).unwrap();
    }
    fn keys(&self, file: &str, vk: u32) -> usize {
        let text = std::fs::read_to_string(self.dir.join(file)).unwrap_or_default();
        text.lines().filter(|l| l.ends_with(&format!(" down {vk}"))).count()
    }
}

const STOP: &str = r#""hook_event_name":"Stop","background_tasks":[]"#;
const ASK: &str = r#""hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"npm t"}"#;
const RAN: &str = r#""hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"npm t"},"duration_ms":5"#;
const ESC: &str = r#""hook_event_name":"Interrupt","source":"user","reason":"stop""#;

fn main() {
    swap_win32::init_dpi();
    let bin = std::env::current_exe().unwrap().parent().unwrap().to_owned();
    let dir = std::env::temp_dir().join(format!("swapfase2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.toml"), CONFIG).unwrap();
    let r = monitor::enumerate().unwrap().into_iter().find(|m| m.primary).unwrap().rect;

    let mut game = Command::new(bin.join("fake-game.exe"))
        .args([r.left, r.top, r.width(), r.height()].map(|n| n.to_string()))
        .arg("103060")
        .arg(dir.join("game.log"))
        .spawn()
        .unwrap();
    let out = std::fs::File::create(dir.join("swapskreen.txt")).unwrap();
    let mut app = Command::new(bin.join("swapskreen.exe"))
        .arg("run")
        .env("SWAPSKREEN_HOME", &dir)
        .stdout(out.try_clone().unwrap())
        .stderr(out)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let failures = std::panic::catch_unwind(|| scenario(&dir, &bin)).unwrap_or(99);
    std::fs::write(dir.join("fin"), "").unwrap();
    stop(&mut app);
    stop(&mut game);
    println!("{}  registros: {}", if failures == 0 { "TODO CORRECTO" } else { "HAY FALLOS" }, dir.display());
    std::process::exit(failures as i32);
}

fn stop(c: &mut Child) {
    let _ = c.kill();
    let _ = c.wait();
}

fn open(bin: &std::path::Path, dir: &std::path::Path, layout: &[&str], first: &str, source: &str, session: &str) {
    let mut c = Command::new("wt.exe");
    c.args(["-w", "swapfase2"]);
    if !first.is_empty() {
        c.args(["-M", "--pos", first]);
    }
    c.args(layout).args(["-p", "Git Bash"]);
    c.arg(bin.join("fake-agent.exe")).args([source, session]).arg(bin.join("swap-hook.exe")).arg(dir);
    c.spawn().unwrap().wait().unwrap();
}

fn scenario(dir: &std::path::Path, bin: &std::path::Path) -> u32 {
    let before: Vec<isize> = terminals();
    sleep(ms(700));
    open(bin, dir, &["nt"], "50,50", "claude", "C");
    let start = Instant::now();
    let term = loop {
        if let Some(h) = terminals().into_iter().find(|h| !before.contains(h)) {
            break h;
        }
        assert!(start.elapsed() < ms(10_000), "no se abrió la terminal");
        sleep(ms(50));
    };
    sleep(ms(1500));
    let uia = Uia::new().unwrap();
    let c = uia.view(term).focused().expect("panel C");
    open(bin, dir, &["nt"], "", "claude", "A");
    sleep(ms(1200));
    open(bin, dir, &["sp", "-V"], "", "codex", "B");
    sleep(ms(1500));
    let mut panes = uia.view(term).panes;
    panes.sort_by_key(|p| p.rect.left);
    let (a, b) = (panes[0].surface.clone(), panes[1].surface.clone());
    let game = window::list().into_iter().find(|w| w.title == "swapbench-game").expect("juego").window.hwnd;
    let client = Client::discover(dir, ms(1000)).expect("SwapSkreen en marcha");
    let mut t = Rig { dir: dir.into(), uia, term, game, client, failures: 0 };
    focus::bring_to_front(term, true).unwrap();
    sleep(ms(300));

    println!("1. Un agente");
    t.go(&a);
    t.key("X");
    t.key("Enter");
    let d = t.until(1500, |t| t.state("A") == "busy");
    t.check("el prompt pone a A ocupado y localizado", d.is_some());
    let d = t.until(2500, Rig::in_game);
    t.check(&format!("salta al juego tras la gracia ({d:?} ms)"), d.is_some_and(|d| d >= 800));

    println!("2. Vuelta al terminar");
    t.hook("A", STOP);
    let d = t.until(4000, |t| t.at(&a));
    t.check(&format!("vuelve al panel exacto de A ({d:?} ms)"), d.is_some());
    t.check("el juego recibió Esc una vez", t.keys("game.log", 27) == 1);
    t.check("A queda sin leer", t.state("A") == "done_unread");
    let d = t.until(4000, |t| t.state("A") == "idle");
    t.check(&format!("se da por leído al estar visible ({d:?} ms)"), d.is_some_and(|d| d >= 1000));

    println!("3. Escribir en el segundo agente cancela el salto");
    t.key("Enter");
    t.until(1500, |t| t.state("A") == "busy");
    sleep(ms(400));
    t.go(&b);
    for _ in 0..4 {
        t.key("X");
        sleep(ms(500));
    }
    t.check("sigue en la terminal 2 s después", t.at(&b));
    t.key("Enter");
    let d = t.until(3500, Rig::in_game);
    t.check(&format!("salta cuando B también está ocupado ({d:?} ms)"), d.is_some());
    t.check("B localizado", t.state("B") == "busy");

    println!("4. Permiso, BUSY provisional y confirmación");
    t.hook("B", ASK);
    let d = t.until(4000, |t| t.at(&b));
    t.check(&format!("el permiso trae al panel de B ({d:?} ms)"), d.is_some());
    sleep(ms(400));
    t.key("1");
    let d = t.until(1000, |t| t.state("B") == "busy_provisional");
    t.check("responder lo deja en provisional", d.is_some());
    let d = t.until(6000, Rig::in_game);
    t.check("6 s después no ha saltado", d.is_none());
    t.hook("B", RAN);
    let d = t.until(3500, Rig::in_game);
    t.check(&format!("salta al confirmarlo el hook ({d:?} ms)"), d.is_some());

    println!("5. Agente en otra pestaña");
    t.hook("A", STOP);
    let d = t.until(4000, |t| t.at(&a));
    t.check("vuelve a A", d.is_some());
    sleep(ms(200));
    t.go(&c);
    t.key("Enter");
    let d = t.until(1500, |t| t.state("C") == "busy");
    t.check("C ocupado y localizado", d.is_some());
    sleep(ms(3000));
    t.check("A, en una pestaña oculta y sin leer, impide el salto", !t.in_game() && t.state("A") == "done_unread");
    t.client.post("/v1/commands", r#"{"command":"mark_read"}"#).unwrap();
    let d = t.until(3500, Rig::in_game);
    t.check(&format!("«marcar como leídos» lo libera ({d:?} ms)"), d.is_some());
    t.hook("C", ASK);
    let d = t.until(4000, |t| t.at(&c));
    t.check(&format!("vuelve a la pestaña de C ({d:?} ms)"), d.is_some());

    println!("6. Esc durante la cuenta atrás");
    t.hook("B", STOP);
    t.until(1500, |t| t.state("B") == "done_unread");
    t.client.post("/v1/commands", r#"{"command":"mark_read"}"#).unwrap();
    sleep(ms(200));
    t.key("Enter");
    t.until(1500, |t| t.state("C") == "busy");
    sleep(ms(200));
    t.hook("C", ESC);
    let d = t.until(1000, |t| t.state("C") == "idle");
    t.check("C vuelve a reposo", d.is_some());
    let d = t.until(4000, Rig::in_game);
    t.check("no salta", d.is_none());

    println!("7. Cierre");
    let text = std::fs::read_to_string(dir.join("swapskreen.txt")).unwrap();
    let count = |s: &str| text.matches(s).count();
    let (go, back, bad) = (count("Cambio al juego"), count("Cambio a su panel"), count("No se pudo"));
    t.check(&format!("la app da por buenos todos sus cambios ({go} idas, {back} vueltas, {bad} errores)"), (go, back, bad) == (4, 4, 0));
    let (x, enter, esc) = (t.keys("B.log", 88), t.keys("B.log", 13), t.keys("A.log", 27) + t.keys("B.log", 27) + t.keys("C.log", 27));
    t.check("a B solo llegaron las teclas escritas para B; ninguna pausa a la terminal", (x, enter, esc) == (4, 1, 0));
    std::fs::write(dir.join("fin"), "").unwrap();
    let d = t.until(4000, |t| ["A", "B", "C"].iter().all(|s| t.state(s) == "-"));
    t.check("al cerrarse los agentes desaparecen", d.is_some());
    t.failures
}

fn terminals() -> Vec<isize> {
    window::list().iter().filter(|w| w.class == "CASCADIA_HOSTING_WINDOW_CLASS").map(|w| w.window.hwnd).collect()
}
