//! Dependency-ordered crate publishing for maintainers.
//!
//! `lumivy release` checks that every workspace crate uses the workspace
//! version, then runs `cargo publish` in dependency order. `--dry-run`
//! passes `--dry-run` to Cargo and does not upload anything.

use crate::report::Report;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Workspace crates in dependency order. Dependents come after their
/// path dependencies, with `lumivy` last.
pub(crate) const PUBLISH_ORDER: &[(&str, &str)] = &[
    ("lumivy-template", "crates/lumivy-template"),
    ("lumivy-core", "crates/lumivy-core"),
    ("lumivy-macros", "crates/lumivy-macros"),
    ("lumivy-view", "crates/lumivy-view"),
    ("lumivy-router", "crates/lumivy-router"),
    ("lumivy-web", "crates/lumivy-web"),
    ("lumivy-i18n", "crates/lumivy-i18n"),
    ("lumivy-a11y", "crates/lumivy-a11y"),
    ("lumivy-cli", "crates/lumivy-cli"),
    ("lumivy", "crates/lumivy"),
];

pub(crate) fn run(dry_run: bool, _json: bool) -> Result<Report, String> {
    let cwd = env::current_dir().map_err(|e| format!("current directory: {e}"))?;
    let root = find_workspace_root(&cwd)?;
    let workspace_manifest = fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| format!("read {}: {e}", root.join("Cargo.toml").display()))?;
    let version = parse_workspace_version(&workspace_manifest)
        .ok_or("workspace Cargo.toml has no [workspace.package] version")?;
    check_member_versions(&root, &version)?;

    let commands = crate_commands(dry_run);
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    for (name, args) in &commands {
        if !dry_run {
            eprintln!("[lumivy] publishing {name} {version}");
        }
        let status = Command::new(&cargo)
            .args(args)
            .current_dir(&root)
            .status()
            .map_err(|e| format!("run cargo publish for {name}: {e}"))?;
        if !status.success() {
            return Err(format!("cargo publish failed for {name}"));
        }
    }

    let crates: Vec<&str> = PUBLISH_ORDER.iter().map(|(name, _)| *name).collect();
    let command_lines: Vec<String> = commands
        .iter()
        .map(|(_, args)| format!("cargo {}", args.join(" ")))
        .collect();
    let command_refs: Vec<&str> = command_lines.iter().map(String::as_str).collect();
    Ok(Report::success()
        .raw("dry_run", if dry_run { "true" } else { "false" })
        .field("version", &version)
        .strings("crates", &crates)
        .strings("commands", &command_refs))
}

fn crate_commands(dry_run: bool) -> Vec<(String, Vec<String>)> {
    PUBLISH_ORDER
        .iter()
        .map(|(name, _)| {
            let mut args = vec![
                "publish".to_string(),
                "-p".to_string(),
                (*name).to_string(),
                "--locked".to_string(),
            ];
            if dry_run {
                args.push("--dry-run".to_string());
            }
            ((*name).to_string(), args)
        })
        .collect()
}

fn find_workspace_root(start: &Path) -> Result<PathBuf, String> {
    for dir in start.ancestors() {
        let manifest = dir.join("Cargo.toml");
        if let Ok(text) = fs::read_to_string(&manifest) {
            if text.lines().any(|line| line.trim() == "[workspace]") {
                return Ok(dir.to_path_buf());
            }
        }
    }
    Err("could not find the workspace Cargo.toml; run from the Lumivy repository".into())
}

fn parse_workspace_version(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for raw in manifest.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            in_package = line == "[workspace.package]";
            continue;
        }
        if !in_package {
            continue;
        }
        if let Some(value) = line.strip_prefix("version") {
            if let Some(value) = value.trim_start().strip_prefix('=') {
                let value = value.trim().trim_matches('"');
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

fn check_member_versions(root: &Path, version: &str) -> Result<(), String> {
    for (name, dir) in PUBLISH_ORDER {
        let path = root.join(dir).join("Cargo.toml");
        let manifest =
            fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        for raw in manifest.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            let Some(value) = line.strip_prefix("version") else {
                continue;
            };
            let Some(value) = value.trim_start().strip_prefix('=') else {
                continue;
            };
            let value = value.trim().trim_matches('"');
            if value != version {
                return Err(format!(
                    "{name} pins version {value}, expected workspace version {version}"
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_workspace_version() {
        let manifest =
            "[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"1.2.3\" # comment\n";
        assert_eq!(parse_workspace_version(manifest).as_deref(), Some("1.2.3"));
        assert_eq!(
            parse_workspace_version("[package]\nversion = \"9.9.9\""),
            None
        );
    }

    #[test]
    fn publish_order_puts_dependencies_first() {
        let index = |name: &str| {
            PUBLISH_ORDER
                .iter()
                .position(|(crate_name, _)| *crate_name == name)
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        for (before, after) in [
            ("lumivy-template", "lumivy-macros"),
            ("lumivy-template", "lumivy-cli"),
            ("lumivy-core", "lumivy-view"),
            ("lumivy-macros", "lumivy-view"),
            ("lumivy-view", "lumivy-router"),
            ("lumivy-router", "lumivy-web"),
            ("lumivy-web", "lumivy"),
            ("lumivy-cli", "lumivy"),
        ] {
            assert!(
                index(before) < index(after),
                "{before} must precede {after}"
            );
        }
        assert_eq!(PUBLISH_ORDER.last().map(|(name, _)| *name), Some("lumivy"));
    }

    #[test]
    fn workspace_versions_are_synchronized() {
        let cwd = env::current_dir().expect("cwd");
        let root = find_workspace_root(&cwd).expect("workspace root");
        let manifest = fs::read_to_string(root.join("Cargo.toml")).expect("root manifest");
        let version = parse_workspace_version(&manifest).expect("workspace version");
        check_member_versions(&root, &version).expect("versions match");
    }

    #[test]
    fn dry_run_plan_adds_the_flag_to_every_crate() {
        let dry = crate_commands(true);
        assert_eq!(dry.len(), PUBLISH_ORDER.len());
        assert!(dry
            .iter()
            .all(|(_, args)| args.last().map(String::as_str) == Some("--dry-run")));
        let real = crate_commands(false);
        assert!(real
            .iter()
            .all(|(_, args)| !args.iter().any(|arg| arg == "--dry-run")));
    }
}
