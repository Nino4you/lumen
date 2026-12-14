# Lumivy

Für Apps zuerst [Agenten-Einstieg](docs/agents.md) und
[kompakte Rezepte](crates/lumivy-cli/guide.md) lesen. Für die vollständige
`view!`-Syntax gibt es [kompilierte Beispiele](docs/syntax.md). Alle
folgenden Befehle starten im Repository-Stamm. Die Rust-API heißt
`lumivy`, auch wenn der Checkout oder die GitHub-URL noch `lumen` heißt.

```sh
cargo run -q -p lumivy-cli -- guide --json
cargo run -q -p lumivy-cli -- guide --search bind:value
cargo run -q -p lumivy-cli -- guide forms
cargo run -q -p lumivy-cli -- check --example demo --wasm --json
```

## Arbeit am Framework

| Bereich | Einstieg | Schneller Test |
| --- | --- | --- |
| Signale und Lebensdauer | `crates/lumivy-core` | `cargo test -p lumivy-core` |
| Syntax und Fehlermeldungen | `crates/lumivy-macros` | `cargo test -p lumivy-view --test macro_diagnostics` |
| View-Baum und SSR | `crates/lumivy-view` | `cargo test -p lumivy-view` |
| DOM und Hydration | `crates/lumivy-web` | `cargo test -p lumivy-web` |
| Routen und Übersetzungen | `crates/lumivy-router`, `crates/lumivy-i18n` | `cargo test -p lumivy-router -p lumivy-i18n` |
| Öffentliche API und Rezepte | `crates/lumivy` | `cargo test -p lumivy` |
| CLI und Projektvorlage | `crates/lumivy-cli` | `cargo test -p lumivy-cli` |

`cargo test --workspace` prüft die Framework-Crates und die Zähler-Demo.
Die anderen Beispiele und `website` haben eigene Workspaces. Siehe
[lokale CI](docs/ci-local.md) für Browser- und Buildtests. Die CLI hat
keine externen Abhängigkeiten. Neue Rezepte in `crates/lumivy-cli/guide.md`
mit einem `##`-Thema anlegen. Ihre Rust-Blöcke laufen als Doctests.

## Regeln für Subagenten (und Menschen)

Prioritäten: **Performance > Lesbarkeit > Design**.

## Parallel-Regeln (wichtig!)

1. Jede Aufgabe berührt **genau eine Datei** (steht im Ticket). Niemals
   `Cargo.toml`, Workspace-Dateien oder `lib.rs` ändern, außer das Ticket
   sagt es ausdrücklich — sonst kollidieren parallele Agenten.
2. Neue Tests gehören in `crates/<crate>/tests/<name>.rs` (Cargo findet
   sie automatisch, kein `lib.rs`-Edit nötig).
3. Neue Module: erst die Datei anlegen; Verdrahtung (`mod`-Deklaration)
   macht ein explizites Integrations-Ticket danach.
4. Vor dem Fertigmelden: `cargo test -p <betroffenes-crate>` laufen lassen
   und Ergebnis im Bericht nennen. Fehlschläge ehrlich berichten.
5. Design-agnostisch: kein eingebautes Design-System/Theme im Framework.
6. Keine Emojis im Code. Kommentare kurz.
7. Bestehende öffentliche API (`signal`, `Effect`, `el`, `render_to_string`, …)
   nicht umbenennen/entfernen.

## Architektur

- **Kein VDOM.** Bindungen = ein Effekt pro Text-/Attributknoten.
- Komponenten sind Funktionen `fn(...) -> View`.
- SSR-String-Rendering und WASM-Rendering laufen über denselben View-Baum.
