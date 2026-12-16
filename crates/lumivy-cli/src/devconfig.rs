//! Settings for `lumivy dev`: `[package.metadata.lumivy.dev]` in the app's
//! `Cargo.toml`, read through `cargo metadata`, overridden by flags.

use std::path::Path;
use std::process::Command;

/// Default dev server port.
pub(crate) const DEFAULT_PORT: u16 = 8080;

/// Dev flags as given on the command line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DevFlags {
    pub(crate) port: Option<u16>,
    pub(crate) host: Option<String>,
    pub(crate) open: bool,
    /// `PREFIX=URL`
    pub(crate) proxies: Vec<String>,
    /// `Name: value`
    pub(crate) headers: Vec<String>,
    /// Server binary for fullstack mode.
    pub(crate) server: Option<String>,
}

/// Fullstack mode: a native server binary of the app that `dev` builds,
/// runs and forwards page requests to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ServerCfg {
    pub(crate) bin: String,
    /// Arguments; `{port}` and `{dist}` are replaced.
    pub(crate) args: Vec<String>,
}

/// Forwards requests under `prefix` to an HTTP server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proxy {
    /// Path prefix, starts with `/`, no trailing `/`.
    pub(crate) prefix: String,
    /// `host:port` to connect to.
    pub(crate) authority: String,
    /// Path put in front of the forwarded path, empty or `/base`.
    pub(crate) base: String,
}

impl Proxy {
    /// `true` if `path` is `prefix` or below it.
    pub(crate) fn matches(&self, path: &str) -> bool {
        path.strip_prefix(self.prefix.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?']))
    }
}

/// Effective dev server settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DevConfig {
    pub(crate) port: u16,
    pub(crate) host: String,
    pub(crate) open: bool,
    pub(crate) proxies: Vec<Proxy>,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) server: Option<ServerCfg>,
}

impl DevConfig {
    /// Reads the manifest's settings and applies `flags` on top.
    pub(crate) fn load(manifest: &Path, flags: &DevFlags) -> Result<Self, String> {
        let meta = manifest_metadata(manifest, "dev")?;
        Self::merge(meta.as_ref(), flags)
    }

    /// Combines `[package.metadata.lumivy.dev]` (as JSON) and flags. Flags win;
    /// a flag proxy or header replaces one with the same prefix or name.
    pub(crate) fn merge(meta: Option<&Json>, flags: &DevFlags) -> Result<Self, String> {
        let mut cfg = DevConfig {
            port: DEFAULT_PORT,
            host: "127.0.0.1".into(),
            open: false,
            proxies: Vec::new(),
            headers: Vec::new(),
            server: None,
        };
        if let Some(meta) = meta {
            let Json::Obj(fields) = meta else {
                return Err("[package.metadata.lumivy.dev] must be a table".into());
            };
            for (key, val) in fields {
                match (key.as_str(), val) {
                    ("port", Json::Num(n)) if n.fract() == 0.0 && (0.0..=65535.0).contains(n) => {
                        cfg.port = *n as u16;
                    }
                    ("host", Json::Str(h)) => cfg.host = h.clone(),
                    ("open", Json::Bool(b)) => cfg.open = *b,
                    ("proxy", Json::Obj(map)) => {
                        for (prefix, target) in map {
                            let Json::Str(url) = target else {
                                return Err(format!(
                                    "dev proxy `{prefix}`: target must be a string"
                                ));
                            };
                            set_proxy(&mut cfg.proxies, parse_proxy(prefix, url)?);
                        }
                    }
                    ("headers", Json::Obj(map)) => {
                        for (name, value) in map {
                            let Json::Str(value) = value else {
                                return Err(format!("dev header `{name}`: value must be a string"));
                            };
                            set_header(&mut cfg.headers, check_header(name, value)?);
                        }
                    }
                    ("server", Json::Str(bin)) => {
                        cfg.server = Some(ServerCfg {
                            bin: bin.clone(),
                            args: Vec::new(),
                        });
                    }
                    ("server", Json::Obj(_)) => cfg.server = Some(parse_server(val)?),
                    (key, _) => {
                        return Err(format!(
                            "[package.metadata.lumivy.dev]: unknown or invalid `{key}` (port, host, open, proxy, headers, server)"
                        ));
                    }
                }
            }
        }
        if let Some(port) = flags.port {
            cfg.port = port;
        }
        if let Some(host) = &flags.host {
            cfg.host = host.clone();
        }
        cfg.open |= flags.open;
        if let Some(bin) = &flags.server {
            match &mut cfg.server {
                Some(server) if server.bin == *bin => {}
                server => {
                    *server = Some(ServerCfg {
                        bin: bin.clone(),
                        args: Vec::new(),
                    })
                }
            }
        }
        for spec in &flags.proxies {
            let (prefix, url) = spec
                .split_once('=')
                .ok_or_else(|| format!("--proxy expects PREFIX=URL, got `{spec}`"))?;
            set_proxy(&mut cfg.proxies, parse_proxy(prefix, url)?);
        }
        for spec in &flags.headers {
            let (name, value) = spec
                .split_once(':')
                .ok_or_else(|| format!("--header expects 'Name: value', got `{spec}`"))?;
            set_header(&mut cfg.headers, check_header(name, value)?);
        }
        // Longest prefix first, so `/api/v2` wins over `/api`.
        cfg.proxies
            .sort_by_key(|p| std::cmp::Reverse(p.prefix.len()));
        Ok(cfg)
    }

    /// First proxy whose prefix covers `path`.
    pub(crate) fn proxy_for(&self, path: &str) -> Option<&Proxy> {
        self.proxies.iter().find(|p| p.matches(path))
    }
}

fn parse_server(val: &Json) -> Result<ServerCfg, String> {
    let bin = match val.get("bin") {
        Some(Json::Str(b)) if !b.is_empty() => b.clone(),
        _ => return Err("dev server: `bin` must name a binary".into()),
    };
    let mut args = Vec::new();
    match val.get("args") {
        None => {}
        Some(Json::Arr(items)) => {
            for item in items {
                let Json::Str(a) = item else {
                    return Err("dev server: `args` must be strings".into());
                };
                args.push(a.clone());
            }
        }
        Some(_) => return Err("dev server: `args` must be a list".into()),
    }
    Ok(ServerCfg { bin, args })
}

fn set_proxy(list: &mut Vec<Proxy>, proxy: Proxy) {
    list.retain(|p| p.prefix != proxy.prefix);
    list.push(proxy);
}

fn set_header(list: &mut Vec<(String, String)>, header: (String, String)) {
    list.retain(|(n, _)| !n.eq_ignore_ascii_case(&header.0));
    list.push(header);
}

fn parse_proxy(prefix: &str, url: &str) -> Result<Proxy, String> {
    let prefix = prefix.trim().trim_end_matches('/');
    if !prefix.starts_with('/') || prefix.starts_with("/__lumivy") {
        return Err(format!(
            "proxy prefix `{prefix}` must start with / and not with /__lumivy"
        ));
    }
    let rest = url.trim().strip_prefix("http://").ok_or_else(|| {
        format!("proxy target `{url}` must start with http:// (https is not supported)")
    })?;
    let (authority, base) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].trim_end_matches('/')),
        None => (rest, ""),
    };
    if authority.is_empty() || authority.contains(['@', ' ']) {
        return Err(format!("proxy target `{url}` has no valid host"));
    }
    let authority = if authority.contains(':') && !authority.ends_with(']') {
        authority.to_string()
    } else {
        format!("{authority}:80")
    };
    Ok(Proxy {
        prefix: prefix.to_string(),
        authority,
        base: base.to_string(),
    })
}

fn check_header(name: &str, value: &str) -> Result<(String, String), String> {
    let name = name.trim();
    let value = value.trim();
    let token = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c);
    if name.is_empty() || !name.chars().all(token) {
        return Err(format!("invalid header name `{name}`"));
    }
    if value.contains(['\r', '\n']) {
        return Err(format!("header `{name}`: value must be one line"));
    }
    Ok((name.to_string(), value.to_string()))
}

/// `[package.metadata.lumivy.<key>]` of the package at `manifest`, if any.
pub(crate) fn manifest_metadata(manifest: &Path, key: &str) -> Result<Option<Json>, String> {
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
    let text = String::from_utf8_lossy(&out.stdout);
    let root = Json::parse(&text).ok_or("cargo metadata returned invalid JSON")?;
    let wanted = manifest
        .canonicalize()
        .map_err(|e| format!("resolve {}: {e}", manifest.display()))?;
    let Some(Json::Arr(packages)) = root.get("packages") else {
        return Ok(None);
    };
    for pkg in packages {
        let Some(Json::Str(path)) = pkg.get("manifest_path") else {
            continue;
        };
        if Path::new(path).canonicalize().ok().as_deref() == Some(wanted.as_path()) {
            let table = pkg
                .get("metadata")
                .and_then(|m| m.get("lumivy"))
                .and_then(|l| l.get(key));
            return Ok(table.cloned());
        }
    }
    Ok(None)
}

/// Minimal JSON value for reading `cargo metadata`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub(crate) fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Json> {
        let mut p = Parser {
            b: text.as_bytes(),
            i: 0,
        };
        let v = p.value(0)?;
        p.ws();
        (p.i == p.b.len()).then_some(v)
    }
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.b.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        let hit = self.b.get(self.i) == Some(&c);
        if hit {
            self.i += 1;
        }
        hit
    }

    fn lit(&mut self, word: &str, v: Json) -> Option<Json> {
        self.b[self.i..].starts_with(word.as_bytes()).then(|| {
            self.i += word.len();
            v
        })
    }

    fn value(&mut self, depth: u32) -> Option<Json> {
        if depth > 128 {
            return None;
        }
        self.ws();
        match *self.b.get(self.i)? {
            b'n' => self.lit("null", Json::Null),
            b't' => self.lit("true", Json::Bool(true)),
            b'f' => self.lit("false", Json::Bool(false)),
            b'"' => self.string().map(Json::Str),
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                if self.eat(b']') {
                    return Some(Json::Arr(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    if self.eat(b']') {
                        return Some(Json::Arr(items));
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut fields = Vec::new();
                if self.eat(b'}') {
                    return Some(Json::Obj(fields));
                }
                loop {
                    self.ws();
                    let key = self.string()?;
                    if !self.eat(b':') {
                        return None;
                    }
                    fields.push((key, self.value(depth + 1)?));
                    if self.eat(b'}') {
                        return Some(Json::Obj(fields));
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                }
            }
            _ => {
                let start = self.i;
                while self
                    .b
                    .get(self.i)
                    .is_some_and(|c| c.is_ascii_digit() || b"+-.eE".contains(c))
                {
                    self.i += 1;
                }
                std::str::from_utf8(&self.b[start..self.i])
                    .ok()?
                    .parse()
                    .ok()
                    .map(Json::Num)
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let s = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(s, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        if self.b.get(self.i) != Some(&b'"') {
            return None;
        }
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let hi = self.hex4()?;
                            let code = if (0xD800..0xDC00).contains(&hi) {
                                if self.b.get(self.i..self.i + 2) != Some(b"\\u") {
                                    return None;
                                }
                                self.i += 2;
                                let lo = self.hex4()?;
                                0x10000 + ((hi - 0xD800) << 10) + lo.checked_sub(0xDC00)?
                            } else {
                                hi
                            };
                            char::from_u32(code)?
                        }
                        _ => return None,
                    };
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                c => out.push(c),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_json() {
        let v = Json::parse(r#" {"a": [1, -2.5e1, true, null], "s": "x\"ä😀", "o": {}} "#).unwrap();
        assert_eq!(
            v.get("a"),
            Some(&Json::Arr(vec![
                Json::Num(1.0),
                Json::Num(-25.0),
                Json::Bool(true),
                Json::Null
            ]))
        );
        assert_eq!(v.get("s"), Some(&Json::Str("x\"\u{e4}\u{1F600}".into())));
        assert_eq!(v.get("o"), Some(&Json::Obj(vec![])));
        assert!(Json::parse("{\"a\":1,}").is_none());
        assert!(Json::parse("[1] x").is_none());
    }

    #[test]
    fn merges_manifest_and_flags() {
        let meta = Json::parse(
            r#"{"port": 3001, "open": true, "proxy": {"/api": "http://127.0.0.1:3000", "/img/": "http://cdn.local/static/"},
                "headers": {"Cross-Origin-Opener-Policy": "same-origin"}}"#,
        )
        .unwrap();
        let flags = DevFlags {
            port: Some(9000),
            host: Some("0.0.0.0".into()),
            proxies: vec![
                "/api=http://localhost:4000".into(),
                "/api/v2=http://localhost:5000".into(),
            ],
            headers: vec!["cross-origin-opener-policy: unsafe-none".into()],
            ..DevFlags::default()
        };
        let cfg = DevConfig::merge(Some(&meta), &flags).unwrap();
        assert_eq!(
            (cfg.port, cfg.host.as_str(), cfg.open),
            (9000, "0.0.0.0", true)
        );
        assert_eq!(
            cfg.proxy_for("/api/v2/x").unwrap().authority,
            "localhost:5000"
        );
        assert_eq!(
            cfg.proxy_for("/api?q=1").unwrap().authority,
            "localhost:4000"
        );
        let img = cfg.proxy_for("/img/a.png").unwrap();
        assert_eq!(
            (img.authority.as_str(), img.base.as_str()),
            ("cdn.local:80", "/static")
        );
        assert!(cfg.proxy_for("/apix").is_none());
        assert_eq!(
            cfg.headers,
            vec![("cross-origin-opener-policy".into(), "unsafe-none".into())]
        );

        let server =
            Json::parse(r#"{"server": {"bin": "app-server", "args": ["--port", "{port}"]}}"#)
                .unwrap();
        let cfg = DevConfig::merge(Some(&server), &DevFlags::default()).unwrap();
        assert_eq!(
            cfg.server,
            Some(ServerCfg {
                bin: "app-server".into(),
                args: vec!["--port".into(), "{port}".into()],
            })
        );
        let flags = DevFlags {
            server: Some("other".into()),
            ..DevFlags::default()
        };
        let cfg = DevConfig::merge(Some(&server), &flags).unwrap();
        assert_eq!(cfg.server.unwrap().args, Vec::<String>::new());

        let defaults = DevConfig::merge(None, &DevFlags::default()).unwrap();
        assert_eq!(
            (defaults.port, defaults.host.as_str()),
            (DEFAULT_PORT, "127.0.0.1")
        );
    }

    #[test]
    fn rejects_bad_settings() {
        let bad = |json: &str| DevConfig::merge(Json::parse(json).as_ref(), &DevFlags::default());
        assert!(bad(r#"{"prot": 1}"#).is_err());
        assert!(bad(r#"{"port": 70000}"#).is_err());
        assert!(bad(r#"{"proxy": {"api": "http://x:1"}}"#).is_err());
        assert!(bad(r#"{"proxy": {"/__lumivy_events": "http://x:1"}}"#).is_err());
        assert!(bad(r#"{"proxy": {"/api": "https://x"}}"#).is_err());
        assert!(bad(r#"{"headers": {"Bad Name": "x"}}"#).is_err());
        assert!(bad(r#"{"server": {"args": []}}"#).is_err());
        assert!(bad(r#"{"server": {"bin": "s", "args": [1]}}"#).is_err());
        let flags = DevFlags {
            headers: vec!["X-A: b\r\nInjected: 1".into()],
            ..DevFlags::default()
        };
        assert!(DevConfig::merge(None, &flags).is_err());
    }
}
