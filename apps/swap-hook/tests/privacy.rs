//! Qué sale exactamente del relé. Usa el ejecutable real y un servidor que solo anota lo recibido.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Lo que el relé envía para ese hook, con los resúmenes permitidos o no.
fn sent(name: &str, titles: &str, input: &str) -> String {
    let home = std::env::temp_dir().join(format!("swaphook-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    std::fs::write(home.join("runtime.json"), format!(r#"{{"port":{port},"pid":1,"token":"t"{titles}}}"#)).unwrap();
    let listener = std::thread::spawn(move || {
        let (mut s, _) = server.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
        let (mut all, mut buf) = (Vec::new(), [0; 4096]);
        while let Ok(n) = s.read(&mut buf) {
            if n == 0 {
                break;
            }
            all.extend_from_slice(&buf[..n]);
            if all.ends_with(b"}") {
                break;
            }
        }
        let _ = s.write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 2\r\n\r\n{}");
        String::from_utf8(all).unwrap()
    });
    let mut relay = Command::new(env!("CARGO_BIN_EXE_swap-hook"))
        .arg("claude")
        .env("SWAPSKREEN_HOME", &home)
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    relay.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = relay.wait_with_output().unwrap();
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
    std::fs::remove_dir_all(home).unwrap();
    listener.join().unwrap()
}

const PROMPT: &str = r#"{"hook_event_name":"UserPromptSubmit","session_id":"s","cwd":"C:/x/repo","prompt":"Arregla ZANAHORIA\nsegunda línea PEPINO"}"#;

#[test]
fn nothing_of_the_prompt_leaves_when_titles_are_off() {
    for (name, flag) in [("off", r#","titles":false"#), ("old", "")] {
        let body = sent(name, flag, PROMPT);
        assert!(body.contains("prompt_submitted"), "{body}");
        assert!(!body.contains("ZANAHORIA") && !body.contains("PEPINO"), "{body}");
    }
}

#[test]
fn only_a_short_first_line_leaves_when_they_are_on() {
    let body = sent("on", r#","titles":true"#, PROMPT);
    assert!(body.contains(r#""title":"Arregla ZANAHORIA""#) && !body.contains("PEPINO"), "{body}");
}

#[test]
fn task_names_and_arguments_never_leave() {
    for (name, input) in [
        ("task", r#"{"hook_event_name":"TaskCreated","session_id":"s","task_id":"1","task_subject":"ZANAHORIA"}"#),
        ("tool", r#"{"hook_event_name":"PostToolUse","session_id":"s","tool_name":"Bash","tool_input":{"command":"ZANAHORIA"},"tool_response":"ZANAHORIA"}"#),
        ("stop", r#"{"hook_event_name":"Stop","session_id":"s","last_assistant_message":"ZANAHORIA"}"#),
    ] {
        let body = sent(name, r#","titles":true"#, input);
        assert!(body.contains("\"v\":1") && !body.contains("ZANAHORIA"), "{body}");
    }
}
