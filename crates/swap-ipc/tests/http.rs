use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use swap_core::Command;
use swap_ipc::*;

struct Rig {
    server: Server,
    rx: mpsc::Receiver<Incoming>,
    board: Arc<StateBoard>,
    home: PathBuf,
}

fn rig(name: &str) -> Rig {
    let home = std::env::temp_dir().join(format!("swapipc-{}-{name}", std::process::id()));
    let (tx, rx) = mpsc::channel();
    let board = Arc::new(StateBoard::default());
    let server = Server::start(&home, board.clone(), move |i| tx.send(i).unwrap()).unwrap();
    Rig { server, rx, board, home }
}

impl Rig {
    fn raw(&self, head: &str, body: &str) -> u16 {
        let mut s = TcpStream::connect(("127.0.0.1", self.server.runtime.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        write!(s, "{head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out.split(' ').nth(1).unwrap().parse().unwrap()
    }
    fn post(&self, extra: &str, host: &str, token: &str, body: &str) -> u16 {
        self.raw(&format!("POST /v1/events HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}{extra}"), body)
    }
    fn host(&self) -> String {
        format!("127.0.0.1:{}", self.server.runtime.port)
    }
    fn client(&self) -> Client {
        Client::discover(&self.home, Duration::from_secs(3)).unwrap()
    }
}

fn event(id: &str) -> String {
    format!(r#"{{"v":1,"event_id":"{id}","source":"codex","session_id":"s","kind":"prompt_submitted","sent_at_ms":5}}"#)
}

#[test]
fn delivers_events_once() {
    let r = rig("once");
    r.client().post("/v1/events", &event("a")).unwrap();
    r.client().post("/v1/events", &event("a")).unwrap();
    r.client().post("/v1/events", &event("b")).unwrap();
    let got: Vec<_> = r.rx.try_iter().collect();
    assert_eq!(got.len(), 2);
    let Incoming::Event(e) = &got[0] else { panic!() };
    assert_eq!(e.agent().0, "codex:s");
}

#[test]
fn rejects_strangers() {
    let r = rig("auth");
    let (host, token) = (r.host(), r.server.runtime.token.clone());
    assert_eq!(token.len(), 64);
    assert_eq!(r.post("", &host, "mal", &event("1")), 401);
    assert_eq!(r.post("", &host, "", &event("1")), 401);
    assert_eq!(r.post("", "evil.test", &token, &event("1")), 403);
    assert_eq!(r.post("\r\nOrigin: http://localhost", &host, &token, &event("1")), 403);
    assert_eq!(r.rx.try_iter().count(), 0);
    assert_eq!(r.post("", &host, &token, &event("1")), 202);
}

#[test]
fn rejects_bad_bodies() {
    let r = rig("bodies");
    let (host, token) = (r.host(), r.server.runtime.token.clone());
    assert_eq!(r.post("", &host, &token, "{"), 400);
    assert_eq!(r.post("", &host, &token, r#"{"v":1}"#), 400);
    assert_eq!(r.post("", &host, &token, r#"{"v":2}"#), 426);
    assert_eq!(r.post("", &host, &token, &"x".repeat(MAX_BODY + 1)), 413);
    assert!(matches!(r.client().get("/nada"), Err(ClientError::Status(404, _))));
    assert_eq!(r.rx.try_iter().count(), 0);
}

#[test]
fn accepts_commands() {
    let r = rig("commands");
    r.client().post("/v1/commands", r#"{"command":"force_game"}"#).unwrap();
    r.client().post("/v1/commands", r#"{"command":"return_to_agent"}"#).unwrap();
    assert!(r.client().post("/v1/commands", r#"{"command":"rm"}"#).is_err());
    let got: Vec<_> = r.rx.try_iter().collect();
    assert_eq!(
        got,
        [Incoming::Command(Command::ForceGame), Incoming::Command(Command::ReturnToAgent { agent: None, pause: true })]
    );
}

#[test]
fn state_waits_for_changes_without_blocking_events() {
    let r = rig("state");
    r.board.publish("{\"n\":1}".into());
    assert_eq!(r.client().get("/v1/state").unwrap(), r#"{"rev":1,"state":{"n":1}}"#);
    let client = r.client();
    let waiter = std::thread::spawn(move || client.get("/v1/state?since=1").unwrap());
    std::thread::sleep(Duration::from_millis(150));
    let t = Instant::now();
    r.client().post("/v1/events", &event("x")).unwrap();
    assert!(t.elapsed() < Duration::from_millis(500));
    r.board.publish("{\"n\":2}".into());
    assert_eq!(waiter.join().unwrap(), r#"{"rev":2,"state":{"n":2}}"#);
}

#[test]
fn stopping_removes_the_runtime_file() {
    let r = rig("stop");
    let (home, file) = (r.home.clone(), r.home.join("runtime.json"));
    assert!(file.exists());
    drop(r.server);
    assert!(!file.exists());
    assert!(Client::discover(&home, Duration::from_millis(50)).is_err());
}

#[test]
fn config_waits_for_the_main_loop() {
    let r = rig("config");
    let client = r.client();
    let caller = std::thread::spawn(move || client.put("/v1/config", &"x".repeat(MAX_BODY + 1)));
    let Incoming::PutConfig { body, reply } = r.rx.recv_timeout(Duration::from_secs(3)).unwrap() else { panic!() };
    assert_eq!(body.len(), MAX_BODY + 1);
    // Un hook que llegue mientras tanto no espera.
    let start = Instant::now();
    r.client().post("/v1/events", &event("z")).unwrap();
    assert!(start.elapsed() < Duration::from_millis(500));
    reply.send(409, r#"{"error":"x"}"#.into());
    assert_eq!(caller.join().unwrap(), Err(ClientError::Status(409, r#"{"error":"x"}"#.into())));
}
