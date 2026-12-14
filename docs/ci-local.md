# Lokale CI

Kommandos, erwartete Ergebnisse und Reihenfolge fuer den vollen lokalen
Check ab Repo-Wurzel (`/root/projects/lumen`). Voraussetzungen:
MSRV laut `Cargo.toml` ist Rust 1.74 (Edition 2021); die Komponenten
`rustfmt` und `clippy` muessen installiert sein.

## Reihenfolge (fail-fast, schnell nach langsam)

| # | Schritt | Kommando | Warum an dieser Stelle |
| --- | --- | --- | --- |
| 1 | Format pruefen | `cargo fmt --all -- --check` | Schnellster Check, kein Build noetig; Formatfehler fallen sofort auf |
| 2 | Linting | `cargo clippy --workspace --all-targets` | Kompiliert alle Targets (Libs, Tests, Beispiele) und meldet Lints, bevor Tests laufen |
| 3 | Tests | `cargo test --workspace` | Teuerster nativer Schritt; profitiert vom Clippy-Build-Cache; AGENTS.md-Regel 4 verlangt vor dem Fertigmelden mindestens `cargo test -p <betroffenes-crate>` |
| 4 | WASM-Build (optional) | siehe unten | Separates Target-Verzeichnis, nur wenn `wasm32-unknown-unknown` installiert ist |

Gesamtlauf mit Abbruch beim ersten Fehler:

```bash
set -e
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo test --workspace
# Schritt 4 (WASM) nur bei installiertem Target, siehe unten
```

Fuer einen vollstaendigen Bericht trotz Fehlern die Kommandos einzeln
laufen lassen (Exit-Codes unten notieren) statt mit `set -e`.

## Erwartete Ergebnisse (gruen)

| Schritt | Exit-Code | Erwartete Ausgabe |
| --- | --- | --- |
| `cargo fmt --all -- --check` | `0` | Keine Ausgabe (keine Diffs). Bei Diffs: Exit `1` plus Diff pro Fundstelle |
| `cargo clippy --workspace --all-targets` | `0` | `Finished` am Ende. Warnungen sind zulaessig: `[workspace.lints.clippy] all = "warn"` in `Cargo.toml`, das Kommando setzt kein `-D warnings`. Kompilierfehler brechen mit Exit `101` ab |
| `cargo test --workspace` | `0` | Pro Test-Binary `test result: ok. ... 0 failed`, inklusive Doc-Tests; keine FAILED-Zeilen |
| WASM-Build | `0` | `Finished release`, Artefakt `target/wasm32-unknown-unknown/release/lumen_demo.wasm` |

## Schritt 4: WASM-Build (nur wenn Target vorhanden)

Das `wasm32`-Target wird im Repo nur cfg-geschuetzt verwendet
(`lumen-web`, `lumen-router`, `lumen-demo`); der native Check uebt diese
Pfade nicht. Pruefen, ob das Target installiert ist:

```bash
rustup target list --installed
```

Nur wenn `wasm32-unknown-unknown` in der Liste steht, bauen (Kommando wie
in `README.md`):

```bash
cargo build -p lumen-demo --target wasm32-unknown-unknown --release
```

Fehlt das Target, ist Schritt 4 uebersprungen, nicht bestanden. Zum
nachinstallieren: `rustup target add wasm32-unknown-unknown`. Ein
`cargo build` mit `--target wasm32-unknown-unknown` ohne installiertes
Target bricht mit Exit `101` (`can't find crate for std`) ab und ist
kein Codefehler.

## Aktueller Stand (Snapshot 2026-12-14, 12:56:29+00:00)

Letzter zusammenhaengender Lauf direkt nacheinander, ab Repo-Wurzel.
Geprueft mit `cargo`/`rustc` 1.99.1 (`rustc 1.99.1 (58cf8f9c3 2026-10-13)`,
`cargo 1.99.1 (5f94df478 2026-08-27)`).
Die Kommandos wurden nur lesend ausgefuehrt (`--check` bzw. Build nach
`target/`), keine Quelldatei wurde geaendert.

Hinweis zur Einordnung: In Laeufen wenige Minuten davor zeigten sich noch
andere, fluechtige Zwischenfehler (`Blocking waiting for file lock on
build directory`, wechselnde `E0063`/`E0425`/`E0593`-Kompilierfehler aus
parallel laufenden Tickets). Massgeblich ist nur der untenstehende
zusammenhaengende Lauf; nach Abschluss paralleler Arbeit den Snapshot
erneut fahren, bevor man sich darauf verlaesst.

| Schritt | Ergebnis | Exit-Code | Details |
| --- | --- | --- | --- |
| `cargo fmt --all -- --check` | ROT | `1` | 1 Diff in `crates/lumen-view/tests/forms_builder.rs:65` (`assert_eq!` zur Argumentliste umzubrechen); keine `src/`-Datei |
| `cargo clippy --workspace --all-targets` | GRUEN (mit Warnungen) | `0` | `Finished dev profile` in 2.41s. 3 Warnungen (toleriert, `all = "warn"`, kein `-D warnings`): `clippy::op_ref` in `crates/lumen-router/src/lib.rs:69`; `dead_code` fuer `find_input` (`crates/lumen-material/src/components.rs:129`) und `find_input_opt` (ebenda:145) |
| `cargo test --workspace` | ROT | `101` | 217 Tests bestanden (`test result: ok.`-Zeilen: 32, Summe der `passed`-Felder: 217, Summe `failed` in diesen Binaries: 0). Einziges FAILED: Doc-Tests von `lumen` (`crates/lumen/src/lib.rs - (line 7)`, 0 passed / 1 failed, `extern location for lumen does not exist: .../liblumen-1ecf478cafd09726.rlib`). Gesamt: 33 `test result:`-Zeilen, 217 passed, 1 failed |
| `rustup target list --installed` | `wasm32` VORHANDEN | `0` | Installiert: `aarch64-unknown-linux-gnu` und `wasm32-unknown-unknown` (in `rustup target list` als `(installed)` markiert) |
| WASM-Build | NICHT AUSGEFUEHRT | — | In diesem Snapshot wurde nur die Target-Liste geprueft, nicht gebaut; der WASM-Build ist damit weder bestanden noch verifiziert (Target ist vorhanden, Schritt 4 waere ausfuehrbar) |

## Hinweise

- `cargo fmt` (ohne `--check`) behebt die Format-Diffs, aendert aber
  potentiell viele Dateien. Nach AGENTS.md-Regel 1 beruehrt jede Aufgabe
  genau eine Datei; Format-Fixes daher nicht als Nebeneffekt in einem
  fremden Ticket mitlaufen lassen, sondern als eigenes Ticket.
- Clippy-Warnungen sind im gesunden Zustand toleriert (`warn`, nicht
  `deny`); ein rotes Clippy-Ergebnis entsteht nur durch echte
  Kompilierfehler (Exit `101`). Im Snapshot oben ist Clippy gruen
  (Exit `0`), der `cargo test`-Fehler ist ausschliesslich der
  Doc-Test von `lumen`.
- Fuer die schnelle Entwicklung zwischendurch genuegt
  `cargo test -p <crate>` fuer das betroffene Crate (AGENTS.md-Regel 4);
  die Reihenfolge oben ist das Gate vor Abschluss eines Tickets.
