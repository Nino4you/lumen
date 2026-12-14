# Lumen

Ein performance-first Rust Web-Frontend-Framework.

**Prioritäten:** 1) Performance · 2) Usability/Lesbarkeit · 3) Design (Material 3)

## Warum schnell?

Kein Virtual DOM. Feingranulare Signals: Ein Effekt, der einen Signal-Wert
liest, wird beim Setzen direkt benachrichtigt. Gerendert wird einmal;
danach schreibt nur ein Effekt pro Bindung — ein Textknoten, ein Attribut.
Update-Kosten sind O(betroffen), nicht O(Seite). Dazu: `batch()` bündelt
Bursts, statische M3-Farbtabellen statt Laufzeit-Farbmath, dünne
Builder-API statt schwerer Makros.

## Design-Quelle

Material 3 Tokens aus dem Mitschrift-Projekt
(`/root/projects/mitschrift/src/ui/theme/`): Seed `#4F5BD5`,
`SchemeTonalSpot`, Success `#2E7D4F`, Marker `#E8A317`, Subject-Farben,
layered Surfaces (screen/item/raised). Generierte Light/Dark-Werte liegen
als Konstanten in `crates/lumen-material/src/palette.rs`.

## Struktur

| Crate | Inhalt |
|---|---|
| `lumen-core` | Signals (`signal()`/`Signal`), `Effect`, `Computed`, `batch()` |
| `lumen-view` | View-Baum, Builder (`el("button").class(..).child(..)`), SSR-String-Rendering (`render_to_string()`), Helfer `text()`, `fragment()`, `when()`, `each()`, `interpolate()`/`TextPart` |
| `lumen-web` | WASM-DOM-Renderer `mount()` (nur wasm32 aktiv; nativ SSR-Fallback) |
| `lumen-router` | Pfad-Patterns `:param`, `*rest`, Query (`parse_query()`), `percent_decode()` (einmalig dekodiert; auch für Params/Wildcard/Query), `MemoryHistory`, Typed Params (`TypedParams`-Trait sowie `get_str`/`get_i64`/`get_bool`) |
| `lumen-material` | M3-Palette als CSS-Variablen + Komponenten: `button()`/`submit_button()`/`ButtonVariant`, `card()`, `app_bar()`, `chip()` (im Modul `components` zusätzlich `chip_button()`), `headline()`, `body()`, `text_field()` (im Modul `components` zusätzlich `text_field_with_error()`), `bound_text_field()` (zweiweg: Signal ↔ Eingabe), `checkbox()`, `switches()` (Alias `switch`), `list()`/`list_item()`, `dialog()` (Markup only, noch kein Open-Binding), `snackbar()`/`snackbar_host()`, Layout-Bausteine `page()`/`sidebar()`/`sidebar_item()` |
| `lumen` | Fassade mit Re-Exports, inkl. `material`- und `router`-Namespaces |
| `examples/demo` | Counter-Demo → `cargo run -p lumen-demo` (SSR-HTML) oder interaktiv via `scripts/serve-demo.sh` (s. u.) |

## Schnellstart

```bash
cargo test --workspace         # komplette Testsuite ausführen
cargo run -p lumen-demo        # gibt die komplette HTML-Seite aus
rustup target add wasm32-unknown-unknown
cargo build -p lumen-demo --target wasm32-unknown-unknown --release
```

Eine feste Testanzahl steht hier bewusst nicht: sie würde mit jedem
neuen Test veralten. Maßgeblich ist die Ausgabe von
`cargo test --workspace` im jeweiligen Lauf.

### Demo im Browser starten (WASM)

Das Skript `scripts/serve-demo.sh` baut die Demo für `wasm32`, erzeugt
mit `wasm-bindgen` den Output in `dist/`, kopiert
`examples/demo/index.html` dorthin und served `dist/` per
`python3 -m http.server` (Standard-Port `8080`, per `PORT` übersteuerbar):

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli   # nur falls `wasm-bindgen` nicht installiert ist
./scripts/serve-demo.sh          # z. B. PORT=8081 ./scripts/serve-demo.sh
```

Danach die Demo im Browser öffnen: `http://localhost:8080`
(bzw. der gesetzte `PORT`).

## Beispiel

```rust
use lumen::{el, signal, render_to_string};
let count = signal("0".to_string());
let view = el("button").class("md-btn").child(count.clone()).build();
assert!(render_to_string(&view).contains("0"));
```

Ausführungs-Planung (100 Arbeitspakete, Wellen):
[`docs/ROADMAP_100.md`](docs/ROADMAP_100.md) — aktueller Stand (gemessen
2026-12-14, inkl. bekannter offener Punkte):
[Status-Abschnitt der Roadmap](docs/ROADMAP_100.md#status-2026-12-14).

Regeln für parallele Subagenten: [`AGENTS.md`](AGENTS.md).
