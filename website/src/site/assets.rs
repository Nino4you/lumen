//! Builds the WebAssembly bundle and writes fingerprinted assets.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Public URLs and sizes of the built assets.
pub struct Assets {
    pub css: String,
    pub js: String,
    pub wasm: String,
    pub wasm_bytes: u64,
    pub wasm_gzip: u64,
    pub js_gzip: u64,
    pub css_gzip: u64,
}

impl Assets {
    /// WebAssembly plus JS glue sent to the browser, gzip, in KB.
    pub fn script_kb(&self) -> f64 {
        (self.wasm_gzip + self.js_gzip) as f64 / 1024.0
    }
}

fn fnv1a(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:08x}", h >> 32)
}

pub fn gzip_len(bytes: &[u8]) -> u64 {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    let _ = e.write_all(bytes);
    e.finish().map_or(0, |v| v.len() as u64)
}

fn run(cmd: &mut Command, what: &str) -> Result<(), String> {
    let status = cmd.status().map_err(|e| format!("{what}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{what} failed ({status})"))
    }
}

fn has(cmd: &str) -> bool {
    Command::new(cmd)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let p = entry.path();
        let dest = to.join(entry.file_name());
        if p.is_dir() {
            copy_dir(&p, &dest)?;
        } else {
            fs::copy(&p, &dest).map_err(|e| format!("copy {}: {e}", p.display()))?;
        }
    }
    Ok(())
}

/// Compiles the crate to WebAssembly, runs wasm-bindgen (and wasm-opt if
/// installed) and writes `assets/` into `out` with content hashes.
pub fn build(crate_dir: &Path, out: &Path) -> Result<Assets, String> {
    let target = crate_dir.join("target");
    println!("[site] compiling WebAssembly (wasm-release)...");
    run(
        Command::new(env!("CARGO"))
            .current_dir(crate_dir)
            .args([
                "build",
                "--lib",
                "--target",
                "wasm32-unknown-unknown",
                "--profile",
                "wasm-release",
            ])
            .arg("--target-dir")
            .arg(&target),
        "cargo build (wasm)",
    )?;
    let wasm_in = target.join("wasm32-unknown-unknown/wasm-release/lumivy_website.wasm");
    let pkg = target.join("site-pkg");
    let _ = fs::remove_dir_all(&pkg);
    run(
        Command::new("wasm-bindgen")
            .args([
                "--target",
                "web",
                "--no-typescript",
                "--remove-name-section",
                "--remove-producers-section",
                "--out-dir",
            ])
            .arg(&pkg)
            .arg(&wasm_in),
        "wasm-bindgen (install with `cargo install wasm-bindgen-cli --version 0.2.130`)",
    )?;
    let bg = pkg.join("lumivy_website_bg.wasm");
    if has("wasm-opt") {
        run(
            Command::new("wasm-opt")
                .arg("-Oz")
                .arg("--enable-bulk-memory")
                .arg(&bg)
                .arg("-o")
                .arg(&bg),
            "wasm-opt",
        )?;
    } else {
        println!("[site] wasm-opt not found; skipping (install binaryen for a smaller bundle)");
    }

    let assets = out.join("assets");
    fs::create_dir_all(&assets).map_err(|e| e.to_string())?;
    let write = |name: &str, ext: &str, bytes: &[u8]| -> Result<String, String> {
        let file = format!("{name}.{}.{ext}", fnv1a(bytes));
        fs::write(assets.join(&file), bytes).map_err(|e| e.to_string())?;
        Ok(file)
    };

    let wasm = fs::read(&bg).map_err(|e| format!("read {}: {e}", bg.display()))?;
    let js = fs::read(pkg.join("lumivy_website.js")).map_err(|e| e.to_string())?;
    let css = fs::read(crate_dir.join("assets/site.css")).map_err(|e| e.to_string())?;
    let wasm_file = write("app", "wasm", &wasm)?;
    let js_file = write("app", "js", &js)?;
    let css_file = write("site", "css", &css)?;
    if pkg.join("snippets").is_dir() {
        copy_dir(&pkg.join("snippets"), &assets.join("snippets"))?;
    }
    fs::copy(
        crate_dir.join("assets/favicon.svg"),
        out.join("favicon.svg"),
    )
    .map_err(|e| e.to_string())?;

    Ok(Assets {
        css: format!("assets/{css_file}"),
        js: format!("assets/{js_file}"),
        wasm: format!("assets/{wasm_file}"),
        wasm_bytes: wasm.len() as u64,
        wasm_gzip: gzip_len(&wasm),
        js_gzip: gzip_len(&js),
        css_gzip: gzip_len(&css),
    })
}

/// Short commit hash of the checkout, if git is available.
pub fn git_rev(dir: &Path) -> Option<String> {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
