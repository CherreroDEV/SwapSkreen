use crate::Runtime;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub enum ClientError {
    /// No hay instancia en marcha.
    NotRunning,
    Status(u16, String),
}

/// Cliente mínimo que solo sabe hablar con 127.0.0.1.
pub struct Client {
    runtime: Runtime,
    timeout: Duration,
}

impl Client {
    pub fn discover(home: &Path, timeout: Duration) -> Result<Client, ClientError> {
        std::fs::read(home.join("runtime.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .map(|runtime| Client { runtime, timeout })
            .ok_or(ClientError::NotRunning)
    }

    /// Si SwapSkreen quiere resúmenes de tarea.
    pub fn wants_titles(&self) -> bool {
        self.runtime.titles
    }

    pub fn post(&self, path: &str, body: &str) -> Result<String, ClientError> {
        self.send("POST", path, body)
    }

    pub fn put(&self, path: &str, body: &str) -> Result<String, ClientError> {
        self.send("PUT", path, body)
    }

    pub fn get(&self, path: &str) -> Result<String, ClientError> {
        self.send("GET", path, "")
    }

    fn send(&self, method: &str, path: &str, body: &str) -> Result<String, ClientError> {
        let raw = self.exchange(method, path, body).map_err(|_| ClientError::NotRunning)?;
        let (head, body) = raw.split_once("\r\n\r\n").ok_or(ClientError::NotRunning)?;
        let status = head.split(' ').nth(1).and_then(|s| s.parse().ok()).ok_or(ClientError::NotRunning)?;
        if (200..300).contains(&status) { Ok(body.into()) } else { Err(ClientError::Status(status, body.into())) }
    }

    fn exchange(&self, method: &str, path: &str, body: &str) -> std::io::Result<String> {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, self.runtime.port));
        let mut s = TcpStream::connect_timeout(&addr, self.timeout)?;
        s.set_read_timeout(Some(self.timeout))?;
        s.set_write_timeout(Some(self.timeout))?;
        s.set_nodelay(true)?;
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.runtime.token,
            body.len()
        );
        s.write_all(request.as_bytes())?;
        let mut out = Vec::new();
        s.read_to_end(&mut out)?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}
