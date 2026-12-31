//! Relé que invocan los hooks: `swap-hook <claude|codex>`, con el JSON del hook por la entrada estándar.
//!
//! Sale siempre con código 0 y sin escribir nada: nunca decide un permiso ni frena al agente.
use std::io::Read;
use std::time::Duration;
use swap_adapters::{Source, title, translate};
use swap_ipc::{Client, Origin, WireEvent, random_hex};
use swap_win32::process;

const LIMIT: Duration = Duration::from_millis(200);

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let worker = std::thread::spawn(relay);
    let start = std::time::Instant::now();
    while !worker.is_finished() && start.elapsed() < LIMIT {
        std::thread::sleep(Duration::from_millis(1));
    }
    std::process::exit(0);
}

fn relay() -> Option<()> {
    let source = Source::parse(&std::env::args().nth(1)?)?;
    let mut input = Vec::new();
    std::io::stdin().read_to_end(&mut input).ok()?;
    let input: serde_json::Value = serde_json::from_slice(&input).ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64;
    let t = translate(source, &input, now)?;
    // `claude -p` y el SDK: no hay nadie esperando delante.
    if std::env::var("CLAUDE_CODE_ENTRYPOINT").is_ok_and(|e| source == Source::Claude && e.starts_with("sdk")) {
        return None;
    }
    let home = std::env::var_os("SWAPSKREEN_HOME").map(std::path::PathBuf::from).unwrap_or_else(|| {
        std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".swapskreen")
    });
    let client = Client::discover(&home, Duration::from_millis(120)).ok()?;
    let ancestors = process::ancestors(std::process::id());
    let (own, other) = match source {
        Source::Claude => ("claude.exe", "codex.exe"),
        Source::Codex => ("codex.exe", "claude.exe"),
    };
    let is = |name: &str, exe: &str| name.eq_ignore_ascii_case(exe);
    // Lo que haya por encima de la terminal solo indica quién la abrió.
    let hosts = ["WindowsTerminal.exe", "Code.exe", "Cursor.exe", "explorer.exe"];
    let inside: Vec<_> = ancestors.iter().take_while(|(_, n)| !hosts.iter().any(|h| is(n, h))).collect();
    // Un agente lanzado por otro es una herramienta de ese otro.
    if inside.iter().any(|(_, n)| is(n, other)) {
        return None;
    }
    let agent_pid = inside.iter().find(|(_, n)| is(n, own)).or(inside.first())?.0;
    let event = WireEvent {
        v: 1,
        event_id: random_hex(16),
        source: source.wire_name().into(),
        session_id: t.session_id,
        kind: t.kind,
        sent_at_ms: now,
        turn_id: t.turn_id,
        request_fingerprint: t.fingerprint,
        tool_started_at_ms: t.tool_started_at,
        background: t.background,
        tasks: t.tasks,
        // Con la opción apagada, ni una letra del prompt sale de este proceso.
        title: if client.wants_titles() { title::from_prompt(&input) } else { None },
        automatic: t.automatic,
        cwd_name: t.cwd_name,
        origin: Origin {
            agent_pid,
            agent_started_at: process::started_at(agent_pid).unwrap_or(0),
            ancestor_pids: ancestors.iter().map(|a| a.0).collect(),
            wt_session: std::env::var("WT_SESSION").ok(),
            elevated: process::is_elevated(std::process::id()) == Some(true),
        },
    };
    client.post("/v1/events", &serde_json::to_string(&event).ok()?).ok()?;
    Some(())
}
