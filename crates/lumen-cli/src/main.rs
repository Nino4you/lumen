//! Zero-dependency CLI (`lumen`) for scaffolding, building, and serving Lumen apps.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const VERSION: &str = env!("CARGO_PKG_VERSION");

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
    var es = new EventSource('/__lumen_events');
    es.addEventListener('reload', function(){ location.reload(); });
    return;
  }
  var ver = null;
  setInterval(function(){
    fetch('/__lumen_version', {cache:'no-store'})
      .then(function(r){ return r.text(); })
      .then(function(v){
        if (ver === null) { ver = v; }
        else if (v !== ver) { location.reload(); }
      })
      .catch(function(){});
  }, 700);
})();
</script>"#;

#[derive(Debug, PartialEq, Eq)]
enum Cmd {
    Help,
    Version,
    New {
        dir: PathBuf,
        lumen_path: Option<PathBuf>,
    },
    Build(BuildOpts),
    Dev {
        build: BuildOpts,
        port: u16,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BuildOpts {
    example: Option<String>,
    manifest_path: Option<PathBuf>,
    out_dir: Option<PathBuf>,
    release: bool,
    no_opt: bool,
}

fn print_help() {
    println!(
        "lumen {VERSION} — zero-dependency CLI for Lumen apps\n\n\
         USAGE:\n  \
           lumen new <dir> [--lumen-path <path>]   Scaffold a new standalone Lumen app\n  \
           lumen build [OPTIONS]                   Build WASM + wasm-bindgen bundle\n  \
           lumen dev [OPTIONS] [--port <port>]     Auto-rebuild dev server with SSE live reload\n\n\
         OPTIONS:\n  \
           --example <name>        Example directory under examples/\n  \
           --manifest-path <path>  Path to Cargo.toml (defaults to examples/todo-app or ./Cargo.toml)\n  \
           --out-dir <dir>         Output directory (defaults to target/dist-<name>)\n  \
           --release               Build optimized WASM bundle (uses wasm-release if available + wasm-opt)\n  \
           --no-opt                Skip running wasm-opt even on --release builds\n  \
           --port <port>           HTTP port for dev server (default: 8080)\n  \
           -h, --help              Show help\n  \
           -V, --version           Show version"
    );
}

fn parse_args(args: &[String]) -> Result<Cmd, String> {
    if args.is_empty() {
        return Ok(Cmd::Help);
    }
    match args[0].as_str() {
        "-h" | "--help" | "help" => Ok(Cmd::Help),
        "-V" | "--version" | "version" => Ok(Cmd::Version),
        "new" => {
            let mut dir: Option<PathBuf> = None;
            let mut lumen_path: Option<PathBuf> = None;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--lumen-path" => {
                        i += 1;
                        let v = args
                            .get(i)
                            .ok_or_else(|| "missing value after --lumen-path".to_string())?;
                        lumen_path = Some(PathBuf::from(v));
                    }
                    "-h" | "--help" => return Ok(Cmd::Help),
                    s if s.starts_with('-') => {
                        return Err(format!("unknown flag for `new`: {s}"));
                    }
                    s => {
                        if dir.is_some() {
                            return Err(format!("unexpected extra argument: {s}"));
                        }
                        dir = Some(PathBuf::from(s));
                    }
                }
                i += 1;
            }
            let dir = dir.ok_or_else(|| "usage: lumen new <dir>".to_string())?;
            Ok(Cmd::New { dir, lumen_path })
        }
        "build" => Ok(Cmd::Build(parse_build_opts(&args[1..], false)?.0)),
        "dev" => {
            let (build, port) = parse_build_opts(&args[1..], true)?;
            Ok(Cmd::Dev { build, port })
        }
        other => Err(format!("unknown command `{other}` (try --help)")),
    }
}

fn parse_build_opts(args: &[String], allow_port: bool) -> Result<(BuildOpts, u16), String> {
    let mut opts = BuildOpts {
        example: None,
        manifest_path: None,
        out_dir: None,
        release: false,
        no_opt: false,
    };
    let mut port = 8080u16;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--example" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "missing value after --example".to_string())?;
                opts.example = Some(v.clone());
            }
            "--manifest-path" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "missing value after --manifest-path".to_string())?;
                opts.manifest_path = Some(PathBuf::from(v));
            }
            "--out-dir" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "missing value after --out-dir".to_string())?;
                opts.out_dir = Some(PathBuf::from(v));
            }
            "--release" => opts.release = true,
            "--no-opt" => opts.no_opt = true,
            "--port" if allow_port => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "missing value after --port".to_string())?;
                port = v
                    .parse::<u16>()
                    .map_err(|_| format!("invalid port `{v}`"))?;
            }
            other => return Err(format!("unknown option `{other}`")),
        }
        i += 1;
    }
    Ok((opts, port))
}

fn cmd_new(dir: &Path, lumen_path: Option<&Path>) -> Result<(), String> {
    if dir.exists() {
        let mut entries = fs::read_dir(dir).map_err(|e| format!("cannot read {dir:?}: {e}"))?;
        if entries.next().is_some() {
            return Err(format!("target directory `{}` is not empty", dir.display()));
        }
    }
    let src_dir = dir.join("src");
    fs::create_dir_all(&src_dir).map_err(|e| format!("failed to create directories: {e}"))?;

    let raw_name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("lumen-app");
    let pkg_name: String = raw_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let wasm_mod = pkg_name.replace('-', "_");

    let lumen_dep = match lumen_path {
        Some(p) => format!(
            "lumen = {{ path = \"{}\" }}",
            p.display().to_string().replace('\\', "/")
        ),
        None => "lumen = \"0.1.0\"".to_string(),
    };

    let cargo_toml = format!(
        "[package]\n\
         name = \"{pkg_name}\"\n\
         version = \"0.1.0\"\n\
         edition = \"2021\"\n\n\
         [workspace]\n\n\
         [lib]\n\
         crate-type = [\"cdylib\", \"rlib\"]\n\n\
         [dependencies]\n\
         {lumen_dep}\n\n\
         [target.'cfg(target_arch = \"wasm32\")'.dependencies]\n\
         web-sys = {{ version = \"0.3\", features = [\"Window\", \"Document\", \"Element\"] }}\n\
         wasm-bindgen = \"0.2\"\n"
    );

    let index_html = format!(
        "<!DOCTYPE html>\n\
         <html lang=\"en\">\n\
         <head>\n\
         <meta charset=\"utf-8\">\n\
         <title>{pkg_name}</title>\n\
         <style>\n\
         body{{font-family:system-ui,sans-serif;margin:0;background:#f8fafc;color:#0f172a}}\n\
         main{{max-width:34rem;margin:3rem auto;padding:1.5rem;background:#fff;border:1px solid #e2e8f0;border-radius:.75rem}}\n\
         button{{font:inherit;padding:.55rem 1rem;border:none;border-radius:.5rem;background:#0f172a;color:#fff;cursor:pointer}}\n\
         </style>\n\
         </head>\n\
         <body>\n\
         <div id=\"app\"></div>\n\
         <script type=\"module\">\n\
         import init from \"./{wasm_mod}.js\";\n\
         init();\n\
         </script>\n\
         </body>\n\
         </html>\n"
    );

    let lib_rs = r#"#[cfg(target_arch = "wasm32")]
use lumen::{signal, view, View};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() {
    let count = signal(0i64);
    let view: View = view! {
        <main>
            <h1>"Hello Lumen"</h1>
            <p>{move || format!("Count: {}", count.get())}</p>
            <button type="button" on:click={move || count.update(|n| *n += 1)}>
                "Increment"
            </button>
        </main>
    };
    if let Some(window) = web_sys::window() {
        if let Some(doc) = window.document() {
            if let Some(app) = doc.get_element_by_id("app") {
                let _mount = lumen::mount(&view, &app);
                std::mem::forget(_mount);
            }
        }
    }
}
"#;

    let main_rs = r#"use lumen::{render_to_string, signal, view};

fn main() {
    let count = signal(0i64);
    let page = view! {
        <main>
            <h1>"Hello Lumen"</h1>
            <p>{move || format!("Count: {}", count.get())}</p>
        </main>
    };
    println!("{}", render_to_string(&page));
}
"#;

    fs::write(dir.join("Cargo.toml"), cargo_toml).map_err(|e| format!("write Cargo.toml: {e}"))?;
    fs::write(dir.join("index.html"), index_html).map_err(|e| format!("write index.html: {e}"))?;
    fs::write(src_dir.join("lib.rs"), lib_rs).map_err(|e| format!("write src/lib.rs: {e}"))?;
    fs::write(src_dir.join("main.rs"), main_rs).map_err(|e| format!("write src/main.rs: {e}"))?;

    println!("Created Lumen app in {}", dir.display());
    Ok(())
}

fn resolve_manifest(opts: &BuildOpts) -> Result<PathBuf, String> {
    if let Some(m) = &opts.manifest_path {
        if m.exists() {
            return Ok(m.clone());
        }
        return Err(format!("manifest not found: {}", m.display()));
    }
    if let Some(ex) = &opts.example {
        let p = PathBuf::from("examples").join(ex).join("Cargo.toml");
        if p.exists() {
            return Ok(p);
        }
        return Err(format!("example manifest not found: {}", p.display()));
    }
    let local = PathBuf::from("Cargo.toml");
    let todo = PathBuf::from("examples")
        .join("todo-app")
        .join("Cargo.toml");
    if todo.exists() && local.exists() {
        let text = fs::read_to_string(&local).unwrap_or_default();
        if text.contains("[workspace]") && !text.contains("[package]") {
            return Ok(todo);
        }
    }
    if local.exists() {
        Ok(local)
    } else {
        Err("no Cargo.toml found in current directory".to_string())
    }
}

fn parse_pkg_name(cargo_toml: &str) -> Option<String> {
    let mut in_package = false;
    for raw in cargo_toml.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if in_package {
            if let Some(rest) = line.strip_prefix("name") {
                let rest = rest.trim_start();
                if let Some(val) = rest.strip_prefix('=') {
                    let val = val.trim().trim_matches('"');
                    return Some(val.replace('-', "_"));
                }
            }
        }
    }
    None
}

fn extract_json_str(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":\"");
    let start = json.find(&needle)? + needle.len();
    let bytes = json.as_bytes();
    let mut out = String::new();
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some(out),
            b'\\' => {
                i += 1;
                if i < bytes.len() {
                    match bytes[i] {
                        b'\\' => out.push('\\'),
                        b'"' => out.push('"'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        other => out.push(other as char),
                    }
                }
            }
            b => out.push(b as char),
        }
        i += 1;
    }
    None
}

fn resolve_target_and_pkg(manifest: &Path) -> Result<(PathBuf, String), String> {
    let cargo_txt =
        fs::read_to_string(manifest).map_err(|e| format!("read {}: {e}", manifest.display()))?;
    let pkg = parse_pkg_name(&cargo_txt)
        .ok_or_else(|| format!("missing [package] name in {}", manifest.display()))?;

    let out = Command::new("cargo")
        .args([
            "metadata",
            "--manifest-path",
            &manifest.to_string_lossy(),
            "--no-deps",
            "--format-version",
            "1",
        ])
        .output()
        .map_err(|e| format!("failed to run cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let json = String::from_utf8_lossy(&out.stdout);
    let target = extract_json_str(&json, "target_directory")
        .ok_or_else(|| "cargo metadata missing target_directory".to_string())?;
    Ok((PathBuf::from(target), pkg))
}

fn has_wasm_release_profile(manifest: &Path) -> bool {
    let mut dir = manifest.parent();
    while let Some(d) = dir {
        let root_toml = d.join("Cargo.toml");
        if let Ok(txt) = fs::read_to_string(&root_toml) {
            if txt.contains("[profile.wasm-release]") {
                return true;
            }
            if txt.contains("[workspace]") {
                return false;
            }
        }
        dir = d.parent();
    }
    false
}

fn command_exists(name: &str) -> bool {
    Command::new(name)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn inject_live_reload(html: &str) -> String {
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

fn build_once(opts: &BuildOpts, manifest: &Path, live_reload: bool) -> Result<PathBuf, String> {
    let (target_dir, pkg_name) = resolve_target_and_pkg(manifest)?;
    let app_dir = manifest.parent().unwrap_or_else(|| Path::new("."));
    let dist_dir = opts
        .out_dir
        .clone()
        .unwrap_or_else(|| target_dir.join(format!("dist-{pkg_name}")));

    let mut cmd = Command::new("cargo");
    cmd.args([
        "build",
        "--manifest-path",
        &manifest.to_string_lossy(),
        "--target",
        "wasm32-unknown-unknown",
    ]);

    let profile_dir = if opts.release {
        if has_wasm_release_profile(manifest) {
            cmd.args(["--profile", "wasm-release"]);
            "wasm-release"
        } else {
            cmd.arg("--release");
            "release"
        }
    } else {
        "debug"
    };

    println!("[lumen] building {} ({profile_dir})...", manifest.display());
    let status = cmd
        .status()
        .map_err(|e| format!("failed to run cargo build: {e}"))?;
    if !status.success() {
        return Err("cargo build failed".to_string());
    }

    let wasm_in = target_dir
        .join("wasm32-unknown-unknown")
        .join(profile_dir)
        .join(format!("{pkg_name}.wasm"));
    if !wasm_in.exists() {
        return Err(format!("missing wasm artifact: {}", wasm_in.display()));
    }

    fs::create_dir_all(&dist_dir).map_err(|e| format!("create dist dir: {e}"))?;
    let wb_status = Command::new("wasm-bindgen")
        .args([
            "--target",
            "web",
            "--no-typescript",
            "--out-dir",
            &dist_dir.to_string_lossy(),
            &wasm_in.to_string_lossy(),
        ])
        .status()
        .map_err(|e| {
            format!(
                "failed to run wasm-bindgen (install with `cargo install wasm-bindgen-cli`): {e}"
            )
        })?;
    if !wb_status.success() {
        return Err("wasm-bindgen failed".to_string());
    }

    let bg_wasm = dist_dir.join(format!("{pkg_name}_bg.wasm"));
    if opts.release && bg_wasm.exists() && !opts.no_opt {
        let before = fs::metadata(&bg_wasm).map(|m| m.len()).unwrap_or(0);
        if command_exists("wasm-opt") {
            let opt_status = Command::new("wasm-opt")
                .args([
                    "-Oz",
                    &bg_wasm.to_string_lossy(),
                    "-o",
                    &bg_wasm.to_string_lossy(),
                ])
                .status();
            if let Ok(s) = opt_status {
                if s.success() {
                    let after = fs::metadata(&bg_wasm).map(|m| m.len()).unwrap_or(before);
                    let pct = if before > 0 && after <= before {
                        ((before - after) as f64 / before as f64) * 100.0
                    } else {
                        0.0
                    };
                    println!("[lumen] wasm-opt -Oz: {before} -> {after} bytes ({pct:.1}% saved)");
                }
            }
        } else {
            println!(
                "[lumen] tip: install wasm-opt (binaryen) for smaller --release bundles, or pass --no-opt"
            );
        }
    }

    if let Ok(meta) = fs::metadata(&bg_wasm) {
        println!(
            "[lumen] bundle: {} ({} bytes)",
            bg_wasm.display(),
            meta.len()
        );
    }

    let index_src = app_dir.join("index.html");
    if index_src.exists() {
        let html = fs::read_to_string(&index_src).map_err(|e| format!("read index.html: {e}"))?;
        let final_html = if live_reload {
            inject_live_reload(&html)
        } else {
            html
        };
        fs::write(dist_dir.join("index.html"), final_html)
            .map_err(|e| format!("write dist index.html: {e}"))?;
    }
    let copied = copy_static_assets(app_dir, &dist_dir)?;
    if copied > 0 {
        println!("[lumen] copied {copied} static asset(s)");
    }

    Ok(dist_dir)
}

/// Extensions of files next to `index.html` that `build` copies to dist
/// (stylesheets, images, fonts, manifests).
const ASSET_EXTS: &[&str] = &[
    "css",
    "svg",
    "png",
    "jpg",
    "jpeg",
    "gif",
    "webp",
    "avif",
    "ico",
    "woff",
    "woff2",
    "ttf",
    "otf",
    "webmanifest",
    "txt",
    "xml",
];

fn is_asset(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ASSET_EXTS.iter().any(|a| a.eq_ignore_ascii_case(e)))
}

/// Copies static assets into `dist`: every file in `public/` (keeping its
/// folders) and asset files next to `index.html`, e.g. `style.css`.
/// Returns how many files were copied.
fn copy_static_assets(app_dir: &Path, dist_dir: &Path) -> Result<usize, String> {
    let mut copied = 0;
    if let Ok(entries) = fs::read_dir(app_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && is_asset(&p) {
                fs::copy(&p, dist_dir.join(entry.file_name()))
                    .map_err(|e| format!("copy {}: {e}", p.display()))?;
                copied += 1;
            }
        }
    }
    let public = app_dir.join("public");
    let mut stack = vec![public.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let rel = p.strip_prefix(&public).unwrap_or(&p);
            if p.is_dir() {
                fs::create_dir_all(dist_dir.join(rel))
                    .map_err(|e| format!("create {}: {e}", rel.display()))?;
                stack.push(p);
            } else {
                fs::copy(&p, dist_dir.join(rel))
                    .map_err(|e| format!("copy {}: {e}", p.display()))?;
                copied += 1;
            }
        }
    }
    Ok(copied)
}

fn scan_mtimes(roots: &[PathBuf]) -> BTreeMap<PathBuf, SystemTime> {
    let mut map = BTreeMap::new();
    let mut stack: Vec<PathBuf> = roots.iter().filter(|p| p.exists()).cloned().collect();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !matches!(name, "target" | ".git" | "node_modules") {
                    stack.push(p);
                }
            } else if matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("rs" | "toml" | "html")
            ) || is_asset(&p)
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

    if clean == "/__lumen_events" {
        serve_sse_events(stream, bus);
        return;
    }

    if clean == "/__lumen_version" {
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

fn cmd_dev(opts: BuildOpts, port: u16) -> Result<(), String> {
    let manifest = resolve_manifest(&opts)?;
    let dist_dir = build_once(&opts, &manifest, true)?;
    let bus = Arc::new(ReloadBus::new(1));

    let app_dir = manifest
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut watch_roots = vec![app_dir];
    let crates_dir = PathBuf::from("crates");
    if crates_dir.exists() {
        watch_roots.push(crates_dir);
    }

    let bus_watch = Arc::clone(&bus);
    let opts_watch = opts.clone();
    let manifest_watch = manifest.clone();
    thread::spawn(move || {
        let mut prev = scan_mtimes(&watch_roots);
        loop {
            thread::sleep(Duration::from_millis(600));
            let cur = scan_mtimes(&watch_roots);
            if cur != prev {
                prev = cur;
                match build_once(&opts_watch, &manifest_watch, true) {
                    Ok(_) => {
                        bus_watch.bump();
                    }
                    Err(e) => eprintln!("[lumen] rebuild error: {e}"),
                }
            }
        }
    });

    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr).map_err(|e| format!("failed to bind {addr}: {e}"))?;
    println!("[lumen] serving http://{addr}");

    for stream in listener.incoming().flatten() {
        let dist = dist_dir.clone();
        let bus_c = Arc::clone(&bus);
        thread::spawn(move || handle_client(stream, &dist, &bus_c));
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let res = match parse_args(&args) {
        Ok(Cmd::Help) => {
            print_help();
            Ok(())
        }
        Ok(Cmd::Version) => {
            println!("lumen {VERSION}");
            Ok(())
        }
        Ok(Cmd::New { dir, lumen_path }) => cmd_new(&dir, lumen_path.as_deref()),
        Ok(Cmd::Build(opts)) => resolve_manifest(&opts)
            .and_then(|m| build_once(&opts, &m, false))
            .map(|_| ()),
        Ok(Cmd::Dev { build, port }) => cmd_dev(build, port),
        Err(e) => Err(e),
    };
    if let Err(e) = res {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(slice: &[&str]) -> Vec<String> {
        slice.iter().map(|v| (*v).to_string()).collect()
    }

    #[test]
    fn parses_cli_commands() {
        assert_eq!(parse_args(&[]).unwrap(), Cmd::Help);
        assert_eq!(parse_args(&s(&["--version"])).unwrap(), Cmd::Version);
        assert_eq!(
            parse_args(&s(&["new", "my-app"])).unwrap(),
            Cmd::New {
                dir: PathBuf::from("my-app"),
                lumen_path: None,
            }
        );
        assert_eq!(
            parse_args(&s(&["build", "--example", "demo", "--release", "--no-opt"])).unwrap(),
            Cmd::Build(BuildOpts {
                example: Some("demo".into()),
                manifest_path: None,
                out_dir: None,
                release: true,
                no_opt: true,
            })
        );
        assert_eq!(
            parse_args(&s(&["dev", "--example", "todo-app", "--port", "9090"])).unwrap(),
            Cmd::Dev {
                build: BuildOpts {
                    example: Some("todo-app".into()),
                    manifest_path: None,
                    out_dir: None,
                    release: false,
                    no_opt: false,
                },
                port: 9090,
            }
        );
        assert!(parse_args(&s(&["unknown"])).is_err());
    }

    #[test]
    fn parses_cargo_toml_and_metadata_json() {
        let toml = "[package]\nname = \"lumen-todo-app\"\nversion = \"0.1.0\"\n";
        assert_eq!(parse_pkg_name(toml).as_deref(), Some("lumen_todo_app"));

        let json = r#"{"packages":[],"target_directory":"C:\\Dev\\lumen\\target","version":1}"#;
        assert_eq!(
            extract_json_str(json, "target_directory").as_deref(),
            Some(r"C:\Dev\lumen\target")
        );
    }

    #[test]
    fn mime_and_live_reload_injection() {
        assert_eq!(mime_type(Path::new("app_bg.wasm")), "application/wasm");
        assert_eq!(
            mime_type(Path::new("app.js")),
            "application/javascript; charset=utf-8"
        );
        let injected = inject_live_reload("<html><body><div id=\"app\"></div></body></html>");
        assert!(injected.contains("/__lumen_events"));
        assert!(injected.contains("/__lumen_version"));
        assert!(safe_rel_path("/../secret").is_none());
        assert_eq!(safe_rel_path("/app.js"), Some(PathBuf::from("app.js")));
    }

    #[test]
    fn copies_assets_next_to_index_and_public_dir() {
        let base = env::temp_dir().join(format!("lumen_cli_assets_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let app = base.join("app");
        let dist = base.join("dist");
        fs::create_dir_all(app.join("public/fonts")).unwrap();
        fs::create_dir_all(&dist).unwrap();
        fs::write(app.join("style.css"), "body{}").unwrap();
        fs::write(app.join("logo.SVG"), "<svg/>").unwrap();
        fs::write(app.join("Cargo.toml"), "[package]").unwrap();
        fs::write(app.join("notes.md"), "x").unwrap();
        fs::write(app.join("public/robots.txt"), "User-agent: *").unwrap();
        fs::write(app.join("public/fonts/a.woff2"), "x").unwrap();
        fs::write(app.join("public/data.bin"), "x").unwrap();

        assert_eq!(copy_static_assets(&app, &dist).unwrap(), 5);
        assert_eq!(
            fs::read_to_string(dist.join("style.css")).unwrap(),
            "body{}"
        );
        assert!(dist.join("logo.SVG").exists());
        assert!(dist.join("robots.txt").exists());
        assert!(dist.join("fonts/a.woff2").exists());
        assert!(dist.join("data.bin").exists(), "public/ is copied as is");
        assert!(!dist.join("Cargo.toml").exists());
        assert!(!dist.join("notes.md").exists());
        let _ = fs::remove_dir_all(&base);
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

    #[test]
    fn standalone_workspace_stops_wasm_release_lookup() {
        let base = env::temp_dir().join(format!("lumen_cli_ws_{}", std::process::id()));
        let child = base.join("examples").join("sub");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&child).unwrap();
        fs::write(
            base.join("Cargo.toml"),
            "[workspace]\n[profile.wasm-release]\nopt-level = \"z\"\n",
        )
        .unwrap();
        let child_manifest = child.join("Cargo.toml");
        fs::write(&child_manifest, "[package]\nname = \"sub\"\n[workspace]\n").unwrap();
        assert!(!has_wasm_release_profile(&child_manifest));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn cmd_new_scaffolds_valid_project_files() {
        let tmp = env::temp_dir().join(format!("lumen_cli_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        cmd_new(&tmp, None).expect("scaffold succeeds");
        assert!(tmp.join("Cargo.toml").exists());
        assert!(tmp.join("index.html").exists());
        assert!(tmp.join("src/lib.rs").exists());
        assert!(tmp.join("src/main.rs").exists());
        let cargo = fs::read_to_string(tmp.join("Cargo.toml")).unwrap();
        assert!(cargo.contains("[workspace]"));
        assert!(cargo.contains("lumen = \"0.1.0\""));
        let _ = fs::remove_dir_all(&tmp);
    }
}
