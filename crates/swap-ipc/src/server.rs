use crate::{MAX_BODY, PREFERRED_PORT, Runtime, WireEvent, random_hex};
use std::collections::VecDeque;
use std::io::Read;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use swap_core::Command;
use tiny_http::{Header, Method, Request, Response};

#[derive(Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)] // Vive lo que tarda en procesarse.
pub enum Incoming {
    Event(WireEvent),
    Command(Command),
    /// Se ha vuelto a abrir la aplicación: mostrar el selector de juegos.
    OpenLauncher,
    /// Abrir el juego de un perfil, por su acceso directo.
    Launch(String),
    GetConfig { reply: Reply },
    PutConfig { body: Vec<u8>, reply: Reply },
}

/// Vía de respuesta para lo que solo el bucle principal puede contestar: estado HTTP y JSON.
#[derive(Debug)]
pub struct Reply(std::sync::mpsc::Sender<(u16, String)>);

impl Reply {
    pub fn send(self, status: u16, json: String) {
        let _ = self.0.send((status, json));
    }
}

// Una petición solo es igual a sí misma.
impl PartialEq for Reply {
    fn eq(&self, _: &Reply) -> bool {
        false
    }
}
impl Eq for Reply {}

/// Último estado publicado, con espera por cambios.
#[derive(Default)]
pub struct StateBoard {
    current: Mutex<(u64, String)>,
    changed: Condvar,
}

impl StateBoard {
    pub fn publish(&self, json: String) {
        let mut c = self.current.lock().unwrap();
        if c.1 != json {
            *c = (c.0 + 1, json);
            self.changed.notify_all();
        }
    }

    fn wait(&self, since: Option<u64>, max: Duration) -> String {
        let c = self.current.lock().unwrap();
        let (c, _) = self.changed.wait_timeout_while(c, max, |c| Some(c.0) == since).unwrap();
        format!("{{\"rev\":{},\"state\":{}}}", c.0, if c.1.is_empty() { "null" } else { &c.1 })
    }
}

const MAX_WAITERS: usize = 4;

struct Shared {
    host: String,
    token: String,
    seen: Mutex<VecDeque<String>>,
    board: Arc<StateBoard>,
    waiters: AtomicUsize,
    deliver: Box<dyn Fn(Incoming) + Send + Sync>,
}

pub struct Server {
    http: Arc<tiny_http::Server>,
    thread: Option<JoinHandle<()>>,
    runtime_file: PathBuf,
    pub runtime: Runtime,
}

impl Server {
    /// Escucha solo en 127.0.0.1 y publica puerto y token en `runtime.json`.
    pub fn start(
        home: &Path,
        board: Arc<StateBoard>,
        deliver: impl Fn(Incoming) + Send + Sync + 'static,
    ) -> std::io::Result<Server> {
        let http = tiny_http::Server::http((Ipv4Addr::LOCALHOST, PREFERRED_PORT))
            .or_else(|_| tiny_http::Server::http((Ipv4Addr::LOCALHOST, 0)))
            .map_err(std::io::Error::other)?;
        let port = http.server_addr().to_ip().expect("TCP").port();
        let runtime = Runtime { port, pid: std::process::id(), token: random_hex(32), titles: false };
        let runtime_file = home.join("runtime.json");
        swap_config::write_atomic(&runtime_file, &serde_json::to_string(&runtime)?)?;
        let shared = Arc::new(Shared {
            host: format!("127.0.0.1:{port}"),
            token: runtime.token.clone(),
            seen: Mutex::default(),
            board,
            waiters: AtomicUsize::new(0),
            deliver: Box::new(deliver),
        });
        let http = Arc::new(http);
        let listener = http.clone();
        let thread = std::thread::spawn(move || {
            for request in listener.incoming_requests() {
                handle(&shared, request);
            }
        });
        Ok(Server { http, thread: Some(thread), runtime_file, runtime })
    }
}

impl Server {
    /// Indica a los relés si pueden enviar resúmenes de tarea.
    pub fn set_titles(&mut self, on: bool) -> std::io::Result<()> {
        if self.runtime.titles != on {
            let next = Runtime { titles: on, ..self.runtime.clone() };
            swap_config::write_atomic(&self.runtime_file, &serde_json::to_string(&next)?)?;
            self.runtime = next;
        }
        Ok(())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.http.unblock();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        // Solo si sigue siendo nuestro.
        let ours = std::fs::read(&self.runtime_file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Runtime>(&b).ok())
            .is_some_and(|r| r == self.runtime);
        if ours {
            let _ = std::fs::remove_file(&self.runtime_file);
        }
    }
}

fn header<'a>(r: &'a Request, name: &'static str) -> Option<&'a str> {
    r.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn reply(r: Request, status: u16, body: &str) {
    let json = Header::from_bytes("Content-Type", "application/json").expect("cabecera fija");
    let _ = r.respond(Response::from_string(body).with_status_code(status).with_header(json));
}

/// Con muchos perfiles de juego, la configuración no cabe en el límite de los hooks.
const MAX_CONFIG: usize = 64 * 1024;

/// Espera la respuesta en otro hilo: los hooks no pueden quedarse en cola detrás.
fn answer_later(r: Request, rx: std::sync::mpsc::Receiver<(u16, String)>) {
    std::thread::spawn(move || {
        let (status, json) = rx
            .recv_timeout(Duration::from_secs(3))
            .unwrap_or((503, r#"{"error":"SwapSkreen no responde"}"#.into()));
        reply(r, status, &json);
    });
}

fn handle(shared: &Arc<Shared>, mut r: Request) {
    // Una web abierta en el navegador siempre delata su origen o usa otro nombre de host.
    if header(&r, "Origin").is_some() || header(&r, "Host") != Some(&shared.host) {
        return reply(r, 403, r#"{"error":"origen no permitido"}"#);
    }
    let token = header(&r, "Authorization").and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
    if !same(token.as_bytes(), shared.token.as_bytes()) {
        return reply(r, 401, r#"{"error":"token no válido"}"#);
    }
    let max = if r.url() == "/v1/config" { MAX_CONFIG } else { MAX_BODY };
    if r.body_length().is_some_and(|n| n > max) {
        return reply(r, 413, r#"{"error":"demasiado grande"}"#);
    }
    let mut body = Vec::new();
    if r.as_reader().take(max as u64 + 1).read_to_end(&mut body).is_err() {
        return reply(r, 400, r#"{"error":"cuerpo ilegible"}"#);
    }
    if body.len() > max {
        return reply(r, 413, r#"{"error":"demasiado grande"}"#);
    }
    let url = r.url().to_owned();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    match (r.method(), path) {
        (Method::Post, "/v1/events") => {
            let value: serde_json::Value = match serde_json::from_slice(&body) {
                Ok(v) => v,
                Err(_) => return reply(r, 400, r#"{"error":"formato"}"#),
            };
            if value["v"] != 1 {
                return reply(r, 426, r#"{"error":"versión no admitida"}"#);
            }
            let Ok(event) = serde_json::from_value::<WireEvent>(value) else {
                return reply(r, 400, r#"{"error":"formato"}"#);
            };
            if shared.is_new(&event.event_id) {
                (shared.deliver)(Incoming::Event(event));
            }
            reply(r, 202, r#"{"accepted":true}"#)
        }
        (Method::Post, "/v1/commands") => match serde_json::from_slice(&body) {
            Ok(c) => {
                (shared.deliver)(Incoming::Command(c));
                reply(r, 202, r#"{"accepted":true}"#)
            }
            Err(_) => reply(r, 400, r#"{"error":"orden desconocida"}"#),
        },
        (Method::Post, "/v1/launcher") => {
            let path = serde_json::from_slice::<serde_json::Value>(&body).ok().and_then(|v| Some(v["path"].as_str()?.to_owned()));
            (shared.deliver)(path.map_or(Incoming::OpenLauncher, Incoming::Launch));
            reply(r, 202, r#"{"accepted":true}"#)
        }
        (Method::Get, "/v1/config") => {
            let (tx, rx) = std::sync::mpsc::channel();
            (shared.deliver)(Incoming::GetConfig { reply: Reply(tx) });
            answer_later(r, rx)
        }
        (Method::Put, "/v1/config") => {
            let (tx, rx) = std::sync::mpsc::channel();
            (shared.deliver)(Incoming::PutConfig { body, reply: Reply(tx) });
            answer_later(r, rx)
        }
        (Method::Get, "/v1/health") => reply(r, 200, r#"{"ok":true,"v":1}"#),
        (Method::Get, "/v1/state") => {
            let since = query.split('&').find_map(|p| p.strip_prefix("since=")).and_then(|n| n.parse().ok());
            if since.is_none() {
                return reply(r, 200, &shared.board.wait(None, Duration::ZERO));
            }
            // La espera larga va aparte: los hooks no pueden quedarse en cola detrás.
            if shared.waiters.fetch_add(1, Ordering::SeqCst) >= MAX_WAITERS {
                shared.waiters.fetch_sub(1, Ordering::SeqCst);
                return reply(r, 503, r#"{"error":"demasiadas esperas"}"#);
            }
            let shared = shared.clone();
            std::thread::spawn(move || {
                let state = shared.board.wait(since, Duration::from_secs(25));
                reply(r, 200, &state);
                shared.waiters.fetch_sub(1, Ordering::SeqCst);
            });
        }
        _ => reply(r, 404, r#"{"error":"no existe"}"#),
    }
}

impl Shared {
    fn is_new(&self, id: &str) -> bool {
        let mut seen = self.seen.lock().unwrap();
        if seen.iter().any(|s| s == id) {
            return false;
        }
        if seen.len() == 256 {
            seen.pop_front();
        }
        seen.push_back(id.to_owned());
        true
    }
}
