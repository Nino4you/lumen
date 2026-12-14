//! Zero-dependency SSR HTTP server + static WASM asset server for `fullstack-app`.

use lumivy::render_app;
use lumivy_fullstack_app::app::{build_app, APP_CSS};
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::thread;

fn render_document(path: &str) -> String {
    let ssr = lumivy::SsrData::new();
    ssr.insert(
        "api_status",
        "API bereit (per SSR übertragen, 0 Client-Fetches)",
    );
    let body_html = render_app(|| {
        lumivy::provide_ssr_data(ssr.clone());
        build_app(path, true).0
    });
    let ssr_script = ssr.to_script_tag();
    format!(
        "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>Lumivy Fullstack SSR + Hydration</title>\
         <style>{APP_CSS}</style></head>\
         <body><div id=\"app\">{body_html}</div><div id=\"modal-root\"></div>\
         {ssr_script}\
         <script type=\"module\">import init from \"/lumivy_fullstack_app.js\";init();</script>\
         </body></html>"
    )
}

fn mime_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "wasm" => "application/wasm",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "html" => "text/html; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn safe_rel(clean: &str) -> Option<PathBuf> {
    let mut rel = PathBuf::new();
    for comp in Path::new(clean.trim_start_matches('/')).components() {
        match comp {
            Component::Normal(p) => rel.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(rel)
}

fn write_response(mut stream: TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_request(stream: TcpStream, dist_dir: &Path) {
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

    if clean == "/api/notes" {
        let json = br#"[{"id":1,"text":"SSR Note"},{"id":2,"text":"Hydrated Note"}]"#;
        write_response(stream, "200 OK", "application/json; charset=utf-8", json);
        return;
    }

    if clean.contains('.') {
        if let Some(rel) = safe_rel(clean) {
            let file_path = dist_dir.join(rel);
            if let Ok(bytes) = fs::read(&file_path) {
                write_response(stream, "200 OK", mime_type(&file_path), &bytes);
                return;
            }
        }
        write_response(stream, "404 Not Found", "text/plain", b"asset not found");
        return;
    }

    let html = render_document(raw_path);
    write_response(
        stream,
        "200 OK",
        "text/html; charset=utf-8",
        html.as_bytes(),
    );
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--print-ssr") {
        let path = args.get(1).map(String::as_str).unwrap_or("/");
        println!("{}", render_document(path));
        return;
    }

    let port: u16 = args
        .windows(2)
        .find(|w| w[0] == "--port")
        .and_then(|w| w[1].parse().ok())
        .unwrap_or(8090);
    let dist_dir = args
        .windows(2)
        .find(|w| w[0] == "--dist")
        .map(|w| PathBuf::from(&w[1]))
        .unwrap_or_else(|| {
            PathBuf::from("examples/fullstack-app/target/dist-lumivy_fullstack_app")
        });

    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr).expect("bind SSR server");
    println!(
        "Lumivy fullstack SSR server listening on http://{}",
        listener.local_addr().unwrap()
    );
    for stream in listener.incoming().flatten() {
        let dist = dist_dir.clone();
        thread::spawn(move || handle_request(stream, &dist));
    }
}
