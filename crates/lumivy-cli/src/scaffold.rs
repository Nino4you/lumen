use std::fs;
use std::io::Write;
use std::path::Path;

use crate::bundle::parse_pkg_name;

fn dependency(path: Option<&Path>) -> Result<String, String> {
    let local = Path::new("crates/lumivy");
    let Some(dir) = path.or_else(|| local.join("Cargo.toml").is_file().then_some(local)) else {
        return Ok(format!(
            "version = \"{}\", default-features = false, features = [\"wasm-alloc\"]",
            env!("CARGO_PKG_VERSION")
        ));
    };
    let dir = dir
        .canonicalize()
        .map_err(|e| format!("--lumivy-path {}: {e}", dir.display()))?;
    let manifest = dir.join("Cargo.toml");
    let toml =
        fs::read_to_string(&manifest).map_err(|e| format!("read {}: {e}", manifest.display()))?;
    if parse_pkg_name(&toml).as_deref() != Some("lumivy") {
        return Err("--lumivy-path must point to the facade crate (crates/lumivy)".into());
    }
    let raw = dir
        .to_str()
        .ok_or("the dependency path must be valid UTF-8")?;
    #[cfg(windows)]
    let raw = raw.strip_prefix(r"\\?\").unwrap_or(raw);
    #[cfg(windows)]
    let raw = &raw
        .strip_prefix(r"UNC\")
        .map_or_else(|| raw.to_owned(), |s| format!("//{s}"))
        .replace('\\', "/");
    Ok(format!(
        "path = {}, default-features = false, features = [\"wasm-alloc\"]",
        super::report::quote(raw)
    ))
}

fn package_name(dir: &Path) -> String {
    let mut name: String = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("lumivy-app")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    // The scaffold imports this name as a Rust crate, including in integration tests.
    const RESERVED: &str = "lumivy web_sys wasm_bindgen std core alloc test build deps examples incremental \
        as break const continue crate else enum extern false fn for if impl in let loop match mod move \
        mut pub ref return self static struct super trait true type unsafe use where while async await \
        dyn abstract become box do final macro override priv typeof unsized virtual yield try";
    let module = name.replace('-', "_");
    if !name.starts_with(|c: char| c.is_ascii_alphabetic())
        || RESERVED.split_whitespace().any(|word| word == module)
    {
        name.insert_str(0, "app-");
    }
    name
}

pub struct Template {
    pub name: &'static str,
    app: &'static str,
    tests: &'static str,
}

macro_rules! template {
    ($name:literal) => {
        Template {
            name: $name,
            app: include_str!(concat!("../templates/", $name, ".rs")),
            tests: include_str!(concat!("../templates/", $name, ".test.rs")),
        }
    };
}

pub const TEMPLATES: &[Template] = &[
    template!("counter"),
    template!("form"),
    template!("store"),
    template!("theme-toggle"),
    template!("todo"),
];

pub fn names() -> Vec<&'static str> {
    TEMPLATES.iter().map(|t| t.name).collect()
}

pub(super) fn cmd_new(dir: &Path, path: Option<&Path>, template: &str) -> Result<(), String> {
    let starter = TEMPLATES
        .iter()
        .find(|t| t.name == template)
        .ok_or_else(|| {
            format!(
                "unknown template `{template}`. Choose one of {}",
                names().join(", ")
            )
        })?;
    if dir.exists() {
        let mut entries = fs::read_dir(dir).map_err(|e| format!("cannot read {dir:?}: {e}"))?;
        if entries.next().is_some() {
            return Err(format!("target directory `{}` is not empty", dir.display()));
        }
    }
    let dep = dependency(path)?;
    let name = package_name(dir);
    let module = name.replace('-', "_");
    let manifest = format!(
        r#"[package]
name = "{name}"
version = "0.1.0"
edition = "2021"
rust-version = "1.81"
publish = false

[workspace]

[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
lumivy = {{ {dep} }}

[target.'cfg(target_arch = "wasm32")'.dependencies]
wasm-bindgen = "=0.2.130"

[profile.wasm-release]
inherits = "release"
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = "debuginfo"
"#
    );
    for folder in ["src", "tests"] {
        fs::create_dir_all(dir.join(folder)).map_err(|e| format!("create {folder}: {e}"))?;
    }
    let lib = format!(
        "{}\n\n{}",
        starter.app.trim_end(),
        include_str!("../templates/lib.rs.txt")
    );
    let tests = format!(
        "{}\n\n{}",
        include_str!("../templates/test.rs.txt").trim_end(),
        starter.tests
    );
    for (file, contents) in [
        ("Cargo.toml", manifest.as_str()),
        ("index.html", include_str!("../templates/index.html")),
        ("src/lib.rs", lib.as_str()),
        ("src/main.rs", include_str!("../templates/main.rs.txt")),
        ("tests/app.rs", tests.as_str()),
        ("AGENTS.md", include_str!("../templates/AGENTS.md")),
        (".gitignore", "/target/\n"),
    ] {
        let text = if file == "Cargo.toml" {
            contents.to_owned()
        } else {
            contents
                .replace("__APP__", &module)
                .replace("__NAME__", &name)
        };
        fs::File::create_new(dir.join(file))
            .and_then(|mut output| output.write_all(text.as_bytes()))
            .map_err(|e| format!("write {file}: {e}"))?;
    }
    Ok(())
}
