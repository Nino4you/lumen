//! Fullstack mode for `lumivy dev`: runs the app's native server and adds
//! the live-reload snippet to the HTML it sends.

use crate::devconfig::ServerCfg;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, Instant};

/// How long a restarted server may take to accept connections.
const READY_TIMEOUT: Duration = Duration::from_secs(15);

/// The running app server, if any. Stops it on drop.
pub(crate) struct AppServer {
    cfg: ServerCfg,
    child: Option<Child>,
}

impl AppServer {
    pub(crate) fn new(cfg: ServerCfg) -> Self {
        Self { cfg, child: None }
    }

    pub(crate) fn bin(&self) -> &str {
        &self.cfg.bin
    }

    /// Stops the old process, starts `exe` on a free port and waits until it
    /// accepts connections. Returns the port.
    pub(crate) fn restart(&mut self, exe: &Path, dist: &Path) -> Result<u16, String> {
        self.stop();
        let port = free_port()?;
        let dist_s = dist.to_string_lossy();
        let port_s = port.to_string();
        let args: Vec<String> = self
            .cfg
            .args
            .iter()
            .map(|a| a.replace("{port}", &port_s).replace("{dist}", &dist_s))
            .collect();
        let mut child = Command::new(exe)
            .args(&args)
            .env("PORT", &port_s)
            .env("LUMIVY_DIST", dist)
            .env("LUMIVY_DEV", "1")
            .spawn()
            .map_err(|e| format!("start server {}: {e}", exe.display()))?;
        let deadline = Instant::now() + READY_TIMEOUT;
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                return Err(format!(
                    "server `{}` exited during start ({status}); it must listen on PORT or the {{port}} argument",
                    self.cfg.bin
                ));
            }
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                break;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "server `{}` did not listen on 127.0.0.1:{port} within {} s",
                    self.cfg.bin,
                    READY_TIMEOUT.as_secs()
                ));
            }
            thread::sleep(Duration::from_millis(20));
        }
        self.child = Some(child);
        eprintln!("[lumivy] server `{}` on 127.0.0.1:{port}", self.cfg.bin);
        Ok(port)
    }

    pub(crate) fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for AppServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn free_port() -> Result<u16, String> {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| format!("find a free port: {e}"))
}

/// Body bytes searched for `<head>` before giving up on injection.
const SCAN_MAX: usize = 8 * 1024;
/// Largest response head accepted for injection.
const RESP_HEAD_MAX: usize = 64 * 1024;

/// Copies the response head and the start of the body from `up` to `client`,
/// putting `snippet` right after `<head ...>` of an HTML page. Content-Length
/// is adjusted; chunked responses pass through unchanged. The caller copies
/// the rest.
pub(crate) fn pipe_head_with_snippet(
    up: &mut TcpStream,
    client: &mut TcpStream,
    snippet: &str,
) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break Some(p + 4);
        }
        if buf.len() >= RESP_HEAD_MAX {
            break None;
        }
        let n = up.read(&mut chunk)?;
        if n == 0 {
            break None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let Some(head_end) = head_end else {
        return client.write_all(&buf);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let lower = head.to_ascii_lowercase();
    let html = lower
        .lines()
        .any(|l| l.starts_with("content-type:") && l.contains("text/html"));
    let chunked = lower
        .lines()
        .any(|l| l.starts_with("transfer-encoding:") && l.contains("chunked"));
    if !html || chunked {
        return client.write_all(&buf);
    }
    let mut body = buf[head_end..].to_vec();
    let at = loop {
        if let Some(at) = head_tag_end(&body) {
            break Some(at);
        }
        if body.len() >= SCAN_MAX {
            break None;
        }
        let n = up.read(&mut chunk)?;
        if n == 0 {
            break None;
        }
        body.extend_from_slice(&chunk[..n]);
    };
    let Some(at) = at else {
        client.write_all(head.as_bytes())?;
        return client.write_all(&body);
    };
    let mut out = String::with_capacity(head.len() + 16);
    for line in head.split("\r\n") {
        if line.is_empty() {
            continue;
        }
        let new_len = line
            .split_once(':')
            .filter(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
            .and_then(|(_, v)| v.trim().parse::<usize>().ok())
            .map(|len| len + snippet.len());
        match new_len {
            Some(len) => out.push_str(&format!("Content-Length: {len}")),
            None => out.push_str(line),
        }
        out.push_str("\r\n");
    }
    out.push_str("\r\n");
    client.write_all(out.as_bytes())?;
    client.write_all(&body[..at])?;
    client.write_all(snippet.as_bytes())?;
    client.write_all(&body[at..])
}

/// Byte offset just after the `>` of the `<head>` start tag.
fn head_tag_end(body: &[u8]) -> Option<usize> {
    let lower: Vec<u8> = body.iter().map(u8::to_ascii_lowercase).collect();
    let start = lower
        .windows(5)
        .enumerate()
        .find(|(i, w)| {
            *w == b"<head" && matches!(lower.get(i + 5), Some(b'>' | b' ' | b'\t' | b'\n' | b'\r'))
        })
        .map(|(i, _)| i)?;
    let close = lower[start..].iter().position(|&c| c == b'>')?;
    Some(start + close + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_head_tag() {
        assert_eq!(head_tag_end(b"<!DOCTYPE html><html><head><meta>"), Some(27));
        assert_eq!(head_tag_end(b"<HTML><HEAD lang=x>"), Some(19));
        assert_eq!(head_tag_end(b"<header>no</header>"), None);
        assert_eq!(head_tag_end(b"<head"), None);
    }

    fn roundtrip(response: &[u8]) -> Vec<u8> {
        let up_l = TcpListener::bind("127.0.0.1:0").unwrap();
        let out_l = TcpListener::bind("127.0.0.1:0").unwrap();
        let (up_addr, out_addr) = (up_l.local_addr().unwrap(), out_l.local_addr().unwrap());
        let resp = response.to_vec();
        let server = thread::spawn(move || {
            let (mut s, _) = up_l.accept().unwrap();
            s.write_all(&resp).unwrap();
        });
        let reader = thread::spawn(move || {
            let (mut s, _) = out_l.accept().unwrap();
            let mut got = Vec::new();
            s.read_to_end(&mut got).unwrap();
            got
        });
        let mut up = TcpStream::connect(up_addr).unwrap();
        let mut client = TcpStream::connect(out_addr).unwrap();
        pipe_head_with_snippet(&mut up, &mut client, "<s>").unwrap();
        std::io::copy(&mut up, &mut client).unwrap();
        drop(client);
        server.join().unwrap();
        reader.join().unwrap()
    }

    #[test]
    fn injects_into_html_and_fixes_length() {
        let got = roundtrip(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 26\r\n\r\n<html><head></head></html>",
        );
        assert_eq!(
            String::from_utf8(got).unwrap(),
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 29\r\n\r\n<html><head><s></head></html>"
        );
        let json = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"head\":1}";
        assert_eq!(roundtrip(json), json);
        let chunked = b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nTransfer-Encoding: chunked\r\n\r\n6\r\n<head>\r\n0\r\n\r\n";
        assert_eq!(roundtrip(chunked), chunked);
    }
}
