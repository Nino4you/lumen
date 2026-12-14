//! The `site` command: builds the static site and serves it locally.
//!
//! ```text
//! cargo run --release -- build [--base /] [--out dist] [--site-url https://example.org]
//! cargo run --release -- serve [--port 8000] [--out dist]
//! cargo run --release -- dev   [--port 8000]       build, then serve
//! ```

mod agents;
mod assets;
mod markdown;
mod pages;
mod serve;

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

struct Opts {
    base: String,
    out: PathBuf,
    default_out: bool,
    site_url: Option<String>,
    port: u16,
}

fn parse(args: &[String]) -> Result<Opts, String> {
    let get = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let out = get("--out").map(PathBuf::from);
    let base = get("--base").unwrap_or_else(|| "/".into());
    if base.contains(':') || base.contains('\\') {
        // Git Bash rewrites `/lumivy/` into a Windows path.
        return Err(format!(
            "--base {base:?} looks like a file path; pass it without the leading slash, e.g. --base lumivy"
        ));
    }
    Ok(Opts {
        base,
        default_out: out.is_none(),
        out: out.unwrap_or_else(|| assets::crate_dir().join("dist")),
        site_url: get("--site-url").map(|u| u.trim_end_matches('/').to_string()),
        port: match get("--port") {
            Some(p) => p.parse().map_err(|_| format!("invalid port: {p}"))?,
            None => 8000,
        },
    })
}

fn build(o: &Opts) -> Result<(), String> {
    let started = Instant::now();
    lumivy_website::content::set_base(&o.base);
    if o.default_out && o.out.exists() {
        fs::remove_dir_all(&o.out).map_err(|e| format!("clean {}: {e}", o.out.display()))?;
    }
    fs::create_dir_all(&o.out).map_err(|e| e.to_string())?;
    let dir = assets::crate_dir();
    let repo = dir.join("..");
    let built = assets::build(&dir, &o.out)?;
    let ctx = pages::Ctx {
        assets: &built,
        rev: assets::git_rev(&repo),
        site_url: o.site_url.clone(),
        repo: &repo,
    };
    let paths = pages::write_all(&o.out, &ctx)?;
    agents::write(&o.out, &ctx)?;

    let mut robots = String::from("User-agent: *\nAllow: /\n");
    if let Some(url) = &o.site_url {
        let mut xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
        );
        for p in &paths {
            xml.push_str(&format!("  <url><loc>{url}{}</loc></url>\n", pages::esc(p)));
        }
        xml.push_str("</urlset>\n");
        fs::write(o.out.join("sitemap.xml"), xml).map_err(|e| e.to_string())?;
        robots.push_str(&format!("Sitemap: {url}/sitemap.xml\n"));
    }
    fs::write(o.out.join("robots.txt"), robots).map_err(|e| e.to_string())?;

    println!(
        "[site] {} pages in {} ({:.1}s)",
        paths.len() + 1,
        o.out.display(),
        started.elapsed().as_secs_f64()
    );
    println!(
        "[site] wasm {} bytes ({:.1} KB gzip), js {:.1} KB gzip, css {:.1} KB gzip",
        built.wasm_bytes,
        built.wasm_gzip as f64 / 1024.0,
        built.js_gzip as f64 / 1024.0,
        built.css_gzip as f64 / 1024.0
    );
    Ok(())
}

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = parse(&args).and_then(|o| match args.first().map(String::as_str) {
        Some("build") => build(&o),
        Some("serve") => serve::serve(&o.out, o.port),
        Some("dev") => build(&o).and_then(|()| serve::serve(&o.out, o.port)),
        _ => {
            println!("usage: site <build|serve|dev> [--base /] [--out dist] [--site-url URL] [--port 8000]");
            Ok(())
        }
    });
    if let Err(e) = result {
        eprintln!("[site] error: {e}");
        std::process::exit(1);
    }
}
