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
/// Each bump is a full reload or a stylesheet-only refresh.
struct ReloadBus {
    // (current version, last version that needs a full reload)
    state: Mutex<(u64, u64)>,
    cv: Condvar,
}

impl ReloadBus {
    fn new(initial: u64) -> Self {
        Self {
            state: Mutex::new((initial, initial)),
            cv: Condvar::new(),
        }
    }

    fn current(&self) -> u64 {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).0
    }

    fn bump_kind(&self, css_only: bool) -> u64 {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.0 = guard.0.wrapping_add(1);
        if !css_only {
            guard.1 = guard.0;
        }
        let v = guard.0;
        self.cv.notify_all();
        v
    }

    /// `true` if any bump after `seen` needs a full reload.
    fn needs_reload_since(&self, seen: u64) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).1 > seen
    }

    fn wait_change(&self, last: u64, timeout: Duration) -> Option<u64> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let deadline = Instant::now() + timeout;
        while guard.0 == last {
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let (next_guard, res) = self
                .cv
                .wait_timeout(guard, deadline - now)
                .unwrap_or_else(|e| e.into_inner());
            guard = next_guard;
            if res.timed_out() && guard.0 == last {
                return None;
            }
        }
        Some(guard.0)
    }
}

/// `true` when every changed watched file is a stylesheet.
fn only_css_changed(
    prev: &BTreeMap<PathBuf, SystemTime>,
    cur: &BTreeMap<PathBuf, SystemTime>,
) -> bool {
    let is_css = |p: &PathBuf| {
        p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("css"))
    };
    let mut any = false;
    for (p, t) in cur {
        if prev.get(p) != Some(t) {
            any = true;
            if !is_css(p) {
                return false;
            }
        }
    }
    for p in prev.keys() {
        if !cur.contains_key(p) {
            any = true;
            if !is_css(p) {
                return false;
            }
        }
    }
    any
}

const LIVE_RELOAD_SNIPPET: &str = r#"<script>
(function(){
  window.$lumivyHot = true;
  var S = null;
  try { S = window.sessionStorage; } catch (e) {}
  if (S) {
    try {
      if (S.getItem('lumivy:hot') !== '1') {
        for (var i = S.length - 1; i >= 0; i--) {
          var k = S.key(i);
          if (k && k.indexOf('lumivy:hot:') === 0) S.removeItem(k);
        }
      }
      S.removeItem('lumivy:hot');
    } catch (e) {}
  }
  function reload(){
    try { if (S) S.setItem('lumivy:hot', '1'); } catch (e) {}
    location.reload();
  }
  function css(){
    var l = document.querySelectorAll('link[rel="stylesheet"]');
    for (var i = 0; i < l.length; i++) {
      var h = l[i].getAttribute('href').replace(/[?&]lumivy-css=\d+$/, '');
      l[i].setAttribute('href', h + (h.indexOf('?') < 0 ? '?' : '&') + 'lumivy-css=' + Date.now());
    }
  }
  if (typeof EventSource !== 'undefined') {
    var es = new EventSource('/__lumivy_events');
    es.addEventListener('reload', reload);
    es.addEventListener('css', css);
    return;
  }
  var ver = null;
  setInterval(function(){
    fetch('/__lumivy_version', {cache:'no-store'})
      .then(function(r){ return r.text(); })
      .then(function(v){
        if (ver === null) { ver = v; }
        else if (v !== ver) { reload(); }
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
                let kind = if bus.needs_reload_since(ver) {
                    "reload"
                } else {
                    "css"
                };
                ver = next;
                let msg = format!("event: {kind}\ndata: {ver}\n\n");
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
            let css_only = only_css_changed(&prev, &cur);
            prev = cur;
            match build_once(&opts_watch, &manifest_watch, true) {
                Ok(_) => {
                    bus_watch.bump_kind(css_only);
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
        let next = bus.bump_kind(false);
        assert_eq!(next, 2);
        assert_eq!(handle.join().unwrap(), Some(2));
    }

    #[test]
    fn css_changes_refresh_styles_without_reload() {
        let t0 = SystemTime::UNIX_EPOCH;
        let t1 = t0 + Duration::from_secs(1);
        let prev = BTreeMap::from([
            (PathBuf::from("style.css"), t0),
            (PathBuf::from("src/lib.rs"), t0),
        ]);
        let mut cur = prev.clone();
        assert!(!only_css_changed(&prev, &cur), "nothing changed");
        cur.insert(PathBuf::from("style.css"), t1);
        assert!(only_css_changed(&prev, &cur));
        cur.insert(PathBuf::from("src/lib.rs"), t1);
        assert!(!only_css_changed(&prev, &cur));

        let bus = ReloadBus::new(1);
        bus.bump_kind(true);
        assert!(!bus.needs_reload_since(1));
        bus.bump_kind(false);
        bus.bump_kind(true);
        assert!(bus.needs_reload_since(2), "a reload between wins");
        assert!(!bus.needs_reload_since(3));

        let html = inject_live_reload("<body></body>");
        assert!(html.contains("$lumivyHot") && html.contains("addEventListener('css'"));
    }
}
