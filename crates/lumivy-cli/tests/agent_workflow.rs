use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn cli(cwd: &Path, args: &[&str], success: bool) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_lumivy"))
        .current_dir(cwd)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("LUMIVY_PATH")
        .env("CARGO_TARGET_DIR", cwd.join("target"))
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        output.status.code(),
        Some(if success { 0 } else { 1 }),
        "{text}"
    );
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(text.starts_with(r#"{"schema":1,"version":""#), "{text}");
    assert!(text.contains(&format!("\"ok\":{success}")), "{text}");
    text
}

fn temp(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn guides_are_offline_and_discoverable() {
    let dir = temp("guide");
    let index = cli(&dir, &["guide"], true);
    assert!(index.contains("\"topics\":[\"start\""));
    for name in include_str!("../guide.md")
        .lines()
        .filter_map(|s| s.strip_prefix("## "))
    {
        let doc = cli(&dir, &["guide", name], true);
        assert!(doc.contains(&format!("\"topic\":\"{name}\"")));
        assert!(doc.contains("\"markdown\":"));
    }
    let search = cli(&dir, &["guide", "--search", "BIND:VALUE"], true);
    assert!(search.contains(r#""topics":["forms""#), "{search}");
    assert!(!search.contains("```rust"));
    let empty = cli(&dir, &["guide", "--search", "not-a-symbol"], true);
    assert!(empty.contains(r#""topics":[]"#));
    cli(&dir, &["guide", "--search"], false);
    let unknown = cli(&dir, &["guide", "x\n\"\\\u{1}ß"], false);
    assert!(unknown.contains(r#"x\n\"\\\u0001ß"#), "{unknown}");
    assert!(cli(&dir, &["doctor"], true).contains("\"name\":\"rustc\""));
}

#[test]
fn invalid_options_do_not_create_a_project_or_start_a_server() {
    let dir = temp("invalid");
    for args in [
        &["check", "--manifest-path", "missing"][..],
        &["dev"],
        &["new", "app", "--template", "missing"],
        &["new", "app", "--lumivy-path", "missing"],
        &["new", "app", "--lumivy-path", "."],
        &[
            "check",
            "--example",
            "demo",
            "--manifest-path",
            "Cargo.toml",
        ],
        &["check", "--example", "../demo"],
        &["check", "--release"],
        &["build", "--out-dir", "--release"],
    ] {
        assert!(cli(&dir, args, false).contains("\"error\":"));
    }
    assert!(!dir.join("app").exists());
}

#[test]
fn native_check_reports_locations_and_test_failures() {
    // No registry dependencies or installed browser tools required.
    let dir = temp("check");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[workspace]\n[package]\nname=\"sample\"\nversion=\"0.0.0\"\nedition=\"2021\"\n",
    )
    .unwrap();
    let source = dir.join("src/lib.rs");
    fs::write(&source, "pub fn f() { let _: u32 = false; }").unwrap();
    let error = cli(&dir, &["check", "--wasm"], false);
    assert!(error.contains(r#""code":"E0308""#), "{error}");
    assert!(error.contains(r#"lib.rs","line":1,"column":"#), "{error}");
    assert!(!error.contains(r#""name":"wasm""#));
    fs::write(
        &source,
        "#[test] fn check() { panic!(\"expected failure\"); }",
    )
    .unwrap();
    let failure = cli(&dir, &["check"], false);
    assert!(
        failure.contains(r#""test":"check","message":"expected failure""#),
        "{failure}"
    );
    assert!(
        failure.contains(r#"lib.rs","line":1,"column":"#),
        "{failure}"
    );
    assert!(failure.contains(r#""failed":1"#), "{failure}");
    fs::write(&source, "#[test] fn check() {}").unwrap();
    let ok = cli(&dir, &["check"], true);
    assert!(ok.contains(r#""name":"native""#));
    assert!(
        ok.contains(r#""tests":{"passed":1,"failed":0,"ignored":0}"#),
        "{ok}"
    );
}

#[test]
fn doctor_detects_mismatched_bindgen_without_downloading_dependencies() {
    let dir = temp("doctor");
    fs::write(
        dir.join("Cargo.lock"),
        "[[package]]\nname = \"wasm-bindgen\"\nversion = \"0.0.1\"\n",
    )
    .unwrap();
    let doctor = cli(&dir, &["doctor", "--wasm"], false);
    assert!(
        doctor.contains("cargo install wasm-bindgen-cli --version 0.0.1"),
        "{doctor}"
    );
}

#[test]
fn new_uses_a_caller_relative_path_and_preserves_existing_files() {
    let dir = temp("new");
    let facade = dir.join("crates/lumivy");
    fs::create_dir_all(&facade).unwrap();
    fs::write(facade.join("Cargo.toml"), "[package]\nname='lumivy'\n").unwrap();
    let app = dir.join("Büro Apps/123-app");
    let args = ["new", "Büro Apps/123-app", "--lumivy-path", "crates/lumivy"];
    assert!(cli(&dir, &args, true).contains("Büro Apps"));
    let toml = fs::read_to_string(app.join("Cargo.toml")).unwrap();
    assert!(toml.contains("name = \"app-123-app\""));
    assert!(toml.contains("crates/lumivy\""));
    assert!(app.join("AGENTS.md").exists());
    assert!(app.join("tests/app.rs").exists());
    assert!(fs::read_to_string(app.join("index.html"))
        .unwrap()
        .contains("./app_123_app.js"));
    fs::write(app.join("src/lib.rs"), "existing changes").unwrap();
    assert!(cli(&dir, &args, false).contains("not empty"));
    assert_eq!(
        fs::read_to_string(app.join("src/lib.rs")).unwrap(),
        "existing changes"
    );
    cli(&dir, &["new", "match"], true);
    let auto = fs::read_to_string(dir.join("match/Cargo.toml")).unwrap();
    assert!(auto.contains("name = \"app-match\""));
    assert!(auto.contains("crates/lumivy\""));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cli_flag_takes_precedence_over_a_shared_local_checkout() {
    let dir = temp("shared");
    for name in ["shared", "specific"] {
        let path = dir.join(name);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("Cargo.toml"), "[package]\nname='lumivy'\n").unwrap();
    }
    for (app, args, expected) in [
        ("one", &[][..], "shared"),
        ("two", &["--lumivy-path", "specific"][..], "specific"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_lumivy"))
            .current_dir(&dir)
            .env("LUMIVY_PATH", "shared")
            .args(["new", app, "--json"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let manifest = fs::read_to_string(dir.join(app).join("Cargo.toml")).unwrap();
        assert!(manifest.contains(&format!("/{expected}\"")), "{manifest}");
        assert!(manifest.contains("default-features = false"), "{manifest}");
        assert!(
            manifest.contains("features = [\"wasm-alloc\"]"),
            "{manifest}"
        );
    }
    fs::remove_dir_all(dir).unwrap();
}
