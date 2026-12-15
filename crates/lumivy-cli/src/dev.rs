use crate::args::BuildOpts;
use crate::bundle::{build_once, is_asset, resolve_manifest};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

/// Thread-safe reload sequence broadcaster for SSE clients and polling fallback.
struct ReloadBus {
    state: Mutex<u64>,
    cv: Condvar,
}

impl ReloadBus {
    fn new(initial: u64) -> Self {
        Self {
            state: Mutex::new(initial),
            cv: Condvar::new(),
        }
    }

    fn current(&self) -> u64 {
        *self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn bump(&self) -> u64 {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        *guard = guard.wrapping_add(1);
        let v = *guard;
        self.cv.notify_all();
        v
    }

    fn wait_change(&self, last: u64, timeout: Duration) -> Option<u64> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let deadline = Instant::now() + timeout;
        while *guard == last {
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let (next_guard, res) = self
                .cv
                .wait_timeout(guard, deadline - now)
                .unwrap_or_else(|e| e.into_inner());
            guard = next_guard;
            if res.timed_out() && *guard == last {
                return None;
            }
        }
        Some(*guard)
    }
}

const LIVE_RELOAD_SNIPPET: &str = r#"<script>
(function(){
  if (typeof EventSource !== 'undefined') {
    var es = new EventSource('/__lumivy_events');
    es.addEventListener('reload', function(){ location.reload(); });
    return;
  }
  var ver = null;
  setInterval(function(){
    fetch('/__lumivy_version', {cache:'no-store'})
      .then(function(r){ return r.text(); })
      .then(function(v){
        if (ver === null) { ver = v; }
        else if (v !== ver) { location.reload(); }
      })
      .catch(function(){});
  }, 700);
})();
</script>"#;

pub(crate) fn inject_live_reload(html: &str) -> String {
    if let Some(pos) = html.rfind("</body>") {
        let mut out = String::with_capacity(html.len() + LIVE_RELOAD_SNIPPET.len());
        out.push_str(&html[..pos]);
        out.push_str(LIVE_RELOAD_SNIPPET);
        out.push_str(&html[pos..]);
        out
    } else {
        format!("{html}\n{LIVE_RELOAD_SNIPPET}")
    }
}

fn scan_mtimes(roots: &[PathBuf], output: &Path) -> BTreeMap<PathBuf, SystemTime> {
    let mut map = BTreeMap::new();
    let public = roots[0].join("public");
    let mut stack: Vec<PathBuf> = roots.iter().filter(|p| p.exists()).cloned().collect();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p == output || p.is_symlink() {
                continue;
            }
            if p.is_dir() {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !matches!(name, "target" | ".git" | "node_modules") {
                    stack.push(p);
                }
            } else if matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("rs" | "toml" | "html")
            ) || is_asset(&p)
                || p.starts_with(&public)
            {
                if let Ok(mtime) = entry.metadata().and_then(|m| m.modified()) {
                    map.insert(p, mtime);
                }
            }
        }
    }
    map
}

fn mime_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        _ => "application/octet-stream",
    }
}

fn safe_rel_path(url_path: &str) -> Option<PathBuf> {
    let clean = url_path.split('?').next().unwrap_or(url_path);
    let trimmed = clean.trim_start_matches('/');
    let mut rel = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(p) => rel.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(rel)
}

fn write_http_response(
    mut stream: TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn serve_sse_events(mut stream: TcpStream, bus: &ReloadBus) {
    let mut ver = bus.current();
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\nevent: init\ndata: {ver}\n\n"
    );
    if stream.write_all(head.as_bytes()).is_err() || stream.flush().is_err() {
        return;
    }
    loop {
        match bus.wait_change(ver, Duration::from_secs(20)) {
            Some(next) => {
                ver = next;
                let msg = format!("event: reload\ndata: {ver}\n\n");
                if stream.write_all(msg.as_bytes()).is_err() || stream.flush().is_err() {
                    break;
                }
            }
            None => {
                if stream.write_all(b": ping\n\n").is_err() || stream.flush().is_err() {
                    break;
                }
            }
        }
    }
}

fn handle_client(stream: TcpStream, dist_dir: &Path, bus: &ReloadBus) {
    let mut buf = [0u8; 4096];
    let Ok(n) = (&stream).read(&mut buf) else {
        return;
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let raw_path = req
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("/");
    let clean = raw_path.split('?').next().unwrap_or("/");

    if clean == "/__lumivy_events" {
        serve_sse_events(stream, bus);
        return;
    }

    if clean == "/__lumivy_version" {
        let v = bus.current().to_string();
        let _ = write_http_response(stream, "200 OK", "text/plain; charset=ascii", v.as_bytes());
        return;
    }

    let Some(rel) = safe_rel_path(clean) else {
        let _ = write_http_response(stream, "400 Bad Request", "text/plain", b"bad path");
        return;
    };

    let mut target = if clean == "/" || rel.as_os_str().is_empty() {
        dist_dir.join("index.html")
    } else {
        dist_dir.join(&rel)
    };

    if !target.exists() && !clean.contains('.') {
        target = dist_dir.join("index.html");
    }

    match fs::read(&target) {
        Ok(bytes) => {
            let _ = write_http_response(stream, "200 OK", mime_type(&target), &bytes);
        }
        Err(_) => {
            let _ = write_http_response(stream, "404 Not Found", "text/plain", b"not found");
        }
    }
}

pub(crate) fn cmd_dev(opts: BuildOpts, port: u16) -> Result<(), String> {
    let manifest = resolve_manifest(&opts)?;
    let dist_dir = build_once(&opts, &manifest, true)?
        .dir
        .canonicalize()
        .map_err(|e| format!("resolve output directory: {e}"))?;
    let bus = Arc::new(ReloadBus::new(1));

    let app_dir = manifest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut watch_roots = vec![app_dir
        .canonicalize()
        .map_err(|e| format!("resolve app directory: {e}"))?];
    let crates_dir = PathBuf::from("crates");
    if let Ok(crates_dir) = crates_dir.canonicalize() {
        if !crates_dir.starts_with(&watch_roots[0]) {
            watch_roots.push(crates_dir);
        }
    }

    let bus_watch = Arc::clone(&bus);
    let opts_watch = opts.clone();
    let manifest_watch = manifest.clone();
    let ignore = dist_dir.clone();
    let mut prev = scan_mtimes(&watch_roots, &ignore);
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(600));
        let cur = scan_mtimes(&watch_roots, &ignore);
        if cur != prev {
            prev = cur;
            match build_once(&opts_watch, &manifest_watch, true) {
                Ok(_) => {
                    bus_watch.bump();
                }
                Err(e) => eprintln!("[lumivy] rebuild error: {e}"),
            }
        }
    });

    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr).map_err(|e| format!("failed to bind {addr}: {e}"))?;
    let bound = listener
        .local_addr()
        .map_err(|e| format!("read server address: {e}"))?;
    println!("[lumivy] serving http://{bound}");

    for stream in listener.incoming().flatten() {
        let dist = dist_dir.clone();
        let bus_c = Arc::clone(&bus);
        thread::spawn(move || handle_client(stream, &dist, &bus_c));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_and_live_reload_injection() {
        assert_eq!(mime_type(Path::new("app_bg.wasm")), "application/wasm");
        assert_eq!(
            mime_type(Path::new("app.js")),
            "application/javascript; charset=utf-8"
        );
        let injected = inject_live_reload("<html><body><div id=\"app\"></div></body></html>");
        assert!(injected.contains("/__lumivy_events"));
        assert!(injected.contains("/__lumivy_version"));
        assert!(safe_rel_path("/../secret").is_none());
        assert_eq!(safe_rel_path("/app.js"), Some(PathBuf::from("app.js")));
    }

    #[test]
    fn reload_bus_wakes_waiter_on_bump() {
        let bus = Arc::new(ReloadBus::new(1));
        let bus_c = Arc::clone(&bus);
        let handle = thread::spawn(move || bus_c.wait_change(1, Duration::from_secs(2)));
        thread::sleep(Duration::from_millis(20));
        let next = bus.bump();
        assert_eq!(next, 2);
        assert_eq!(handle.join().unwrap(), Some(2));
    }
}
