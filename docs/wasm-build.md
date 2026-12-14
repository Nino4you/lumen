# WASM bauen & servieren (lumen-demo)

Stand: 2026-12-14. Alle Befehle ab Repo-Wurzel `/root/projects/lumen`,
sofern nicht anders angegeben. Quelle der Demo: `examples/demo`
(Counter, material-3). Der Einstieg für WASM ist
`examples/demo/src/lib.rs` (`#[wasm_bindgen(start)]`, mountet in `#app`),
nicht `src/main.rs` (das ist der native SSR-Druck per `cargo run`).

## Voraussetzungen

```bash
rustup target add wasm32-unknown-unknown
rustup target list --installed   # wasm32-unknown-unknown muss erscheinen
```

- MSRV laut Workspace-`Cargo.toml`: Rust 1.74 (Edition 2021).
  Geprüft wurde mit cargo/rustc 1.99.1.
- Das wasm32-Target ist hier bereits installiert. Fehlt es, bricht
  `cargo build --target wasm32-unknown-unknown` mit Exit 101
  (`can't find crate for std`) ab — kein Codefehler, Target nachinstallieren.
- Weder `wasm-bindgen`-CLI noch `trunk` sind als Repo-Tooling gepinnt;
  beide müssen separat installiert werden (Abschnitte unten). Im
  Workspace selbst sind nur die Crate-Abhängigkeiten `wasm-bindgen 0.2`
  und `web-sys 0.3` deklariert (gelockt: `wasm-bindgen 0.2.130`).

## Debug- und Release-Build (cargo)

```bash
cargo build -p lumen-demo --target wasm32-unknown-unknown
cargo build -p lumen-demo --target wasm32-unknown-unknown --release
```

Artefakt ist das cdylib-Lib aus `examples/demo/src/lib.rs`
(`crate-type = ["cdylib", "rlib"]` in `examples/demo/Cargo.toml`):

- Debug: `target/wasm32-unknown-unknown/debug/lumen_demo.wasm` (~9,5 MB)
- Release: `target/wasm32-unknown-unknown/release/lumen_demo.wasm`

Release-Profil (Workspace): `opt-level = 3`, `lto = "thin"`,
`codegen-units = 1`, `panic = "abort"`.

## Warum JS-Glue nötig ist

Die rohe `.wasm` aus `cargo build` ist ohne die von `wasm-bindgen`
generierte JS-Glue **nicht direkt im Browser lauffähig**. Fürs Serving
braucht es entweder die `wasm-bindgen`-CLI (manuell, unten) oder Trunk
(Alternative). Zusätzlich gilt:

- Die Host-Seite muss `<div id="app">` enthalten. `start()` in
  `examples/demo/src/lib.rs` sucht per `get_element_by_id("app")` genau
  dieses Element und mountet nur dann; fehlt es, bleibt die Seite leer
  (kein Fehler).
- CSS liefert die Host-Seite, nicht die `.wasm`. Nötig sind die
  Material-3-Variablen und -Styles: `Palette::to_css_vars(":root")` plus
  `MATERIAL_CSS` aus `lumen-material` (so baut es auch der native Demo-
  Lauf in `examples/demo/src/main.rs` in sein `<style>` ein;
  Details: `docs/css-delivery.md`). Ohne `<style>` mountet die App,
  aber ungestylt.

## Weg A: wasm-bindgen-CLI (primär)

Die CLI-Version muss zum gelockten Crate passen (`0.2.130`):

```bash
cargo install wasm-bindgen-cli --version 0.2.130
cargo build -p lumen-demo --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir dist target/wasm32-unknown-unknown/release/lumen_demo.wasm
```

Ergebnis in `dist/`: `lumen_demo.js` (Glue), `lumen_demo_bg.wasm`,
plus `*.d.ts`. Wichtig: als Eingabe die Lib-Datei
`target/wasm32-unknown-unknown/release/lumen_demo.wasm` verwenden,
nicht eine gehashte Binary unter `deps/`.

Host-Seite als `dist/index.html` (CSS-Block mit den oben genannten
Werten füllen):

```html
<!DOCTYPE html>
<html lang="de">
<head>
<meta charset="utf-8">
<title>Lumen Demo</title>
<style>/* Palette::to_css_vars(":root") + MATERIAL_CSS */</style>
</head>
<body>
<div id="app"></div>
<script type="module">
import init from "./lumen_demo.js";
init();
</script>
</body>
</html>
```

`init()` instanziiert das Modul; das generierte Glue ruft danach
`wasm.start()` auf, also unseren `#[wasm_bindgen(start)]`-Einstieg.

Servieren (nicht per `file://` — ES-Modul + WASM-Fetch brauchen HTTP):

```bash
python3 -m http.server 8000 --directory dist
# http://localhost:8000/
```

Geprüft: Python liefert `lumen_demo_bg.wasm` als `application/wasm`
und `lumen_demo.js` als JavaScript aus; beide mit HTTP 200.

## Weg B: Trunk (Alternative, im Repo nicht eingerichtet)

Im Repo gibt es weder `index.html` noch `Trunk.toml` — Trunk ist eine
Option für später, hier nicht durchgespielt. Ablauf:

```bash
cargo install trunk
```

Dann `examples/demo/index.html` anlegen (nur ein Exemplar; das ist
eine eigene Änderung, nicht Teil dieses Dokuments) mit:

```html
<!DOCTYPE html>
<html lang="de">
<head>
<meta charset="utf-8">
<title>Lumen Demo</title>
<link data-trunk rel="rust" />
<style>/* Palette::to_css_vars(":root") + MATERIAL_CSS */</style>
</head>
<body>
<div id="app"></div>
</body>
</html>
```

```bash
cd examples/demo
trunk build --release   # Output: examples/demo/dist/
trunk serve --release   # Build + lokaler Server mit Live-Reload
```

Achtung: Die Demo hat Lib (`src/lib.rs`, cdylib + `start`) und Binary
(`src/main.rs`, nativer SSR). Prüfen, dass Trunk das Lib-Target baut
und nicht die Binary — sonst mountet nichts in `#app`.

## Größe messen (Release)

```bash
wc -c target/wasm32-unknown-unknown/release/lumen_demo.wasm
gzip -c target/wasm32-unknown-unknown/release/lumen_demo.wasm | wc -c
ls -lh dist/
```

Gemessen (2026-12-14, Release):

| Datei | Größe |
|---|---|
| Rohes Cargo-`.wasm` (`lumen_demo.wasm`) | 874.156 Bytes |
| Dasselbe, `gzip -c` | 189.027 Bytes |
| Nach `wasm-bindgen --target web`: `lumen_demo_bg.wasm` | 76.873 Bytes |
| JS-Glue `lumen_demo.js` | 14.497 Bytes |

Budget #4 (`docs/perf-budget.md`, Details `docs/bundle-size.md`):
roh <= 524.288 Bytes (512 KiB, aspirational) — der rohe Wert liegt
darüber; gzip <= 204.800 Bytes ist eingehalten. Das rohe Cargo-`.wasm`
ist der Budget-Messwert; das wasm-bindgen-Web-Bundle ist ein separater
Wert und darf nicht stillschweigend damit gleichgesetzt werden.

## Troubleshooting

- **`can't find crate for std`, Exit 101:** wasm32-Target fehlt.
  `rustup target add wasm32-unknown-unknown` ausführen.
- **Früherer Build-Fehler (behoben):** `docs/wasm-build-check.md`
  dokumentiert einen Fehlschlag vom 2026-12-14: `E0599 no method named
  'unchecked_ref'` in `crates/lumen-web/src/lib.rs`, weil der Trait
  `JsCast` nicht im Scope war. Fix: `use wasm_bindgen::JsCast;`
  (cfg `wasm32`, jetzt Zeile 15). Der Release-Build ist seither grün;
  tritt der Fehler erneut auf, Import und cfg-Guard prüfen.
- **Leere Seite:** `#app` fehlt in der Host-Seite, oder falsches
  Artefakt (Binary statt cdylib-Lib), oder per `file://` geöffnet.
  HTTP-Server nutzen und Response von `.js`/`.wasm` per Browser-
  Netzwerktab prüfen (200, `application/wasm`).
- **CLI-Fehler von wasm-bindgen:** CLI-Version an `Cargo.lock`
  anpassen (`wasm-bindgen 0.2.130` → `wasm-bindgen-cli 0.2.130`).
- **App läuft, aber ungestylt:** CSS fehlt auf der Host-Seite
  (`Palette::to_css_vars(":root")` + `MATERIAL_CSS`, s. o.).
