# Regeln für Subagenten (und Menschen)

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
5. Design: Material 3, Seed `#4F5BD5`. Keine neuen Designsprachen erfinden.
6. Keine Emojis im Code. Kommentare kurz.
7. Bestehende öffentliche API (`signal`, `Effect`, `el`, `render_to_string`,
   `Palette`, `button`, …) nicht umbenennen/entfernen.

## Architektur

- **Kein VDOM.** Bindungen = ein Effekt pro Text-/Attributknoten.
- Komponenten sind Funktionen `fn(...) -> View`.
- SSR-String-Rendering und WASM-Rendering laufen über denselben View-Baum.
