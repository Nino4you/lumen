# Perf-Checkliste fuer Pull Requests

Diese Checkliste operationalisiert [`docs/perf-budget.md`](perf-budget.md)
fuer PRs. Prioritaet: **Performance > Lesbarkeit > Design** (`AGENTS.md`).
Massgeblich sind die Budget-Nummern (#1 bis #4) und die Regressionsregel in
`perf-budget.md`; bei Widerspruch gilt `perf-budget.md`.

Ein Wert ohne Messung gilt als nicht eingehalten. Kein PR, der eine der
unten betroffenen Stellen anfasst, ohne die betroffenen Vorher/Nachher-Werte
in der PR-Beschreibung.

## Betroffenheit feststellen

Checkboxen nur fuer wirklich beruehrte Bereiche abhaken, ausgelassene
Bereiche mit Grund (“nicht betroffen, weil …”) vermerken:

- [ ] `lumen-core` / Reaktivitaet beruehrt -> Abschnitt 1 (Tests, #1)
- [ ] `lumen-view` / SSR (`render_to_string`) beruehrt -> Abschnitt 2 (Allokationen, #2)
- [ ] `lumen-material` / CSS / Palette beruehrt -> Abschnitt 3 (CSS, #3)
- [ ] `lumen-web` / Demo-WASM beruehrt -> Abschnitt 4 (Bundle, #4)
- [ ] Keiner der Bereiche beruehrt -> im PR vermerken, Messung entfaellt mit Begruendung

## Messbedingungen (fuer alle Abschnitte)

- [ ] Nur `--release` gemessen (Workspace-Profil: `opt-level=3`, Thin-LTO); Debug-Werte werden nicht verglichen.
- [ ] Zeitwerte: warme Maschine, Median aus 5 Prozess-Laeufen; einzelner Ausreisser allein blockiert nicht. Groessen- und Allokationswerte sind deterministisch.
- [ ] Baseline = Wert auf `main` bzw. vor der Aenderung, gleiche Maschine, gleiche Referenz wie im Budget definiert.
- [ ] Nicht installierte Werkzeuge (`wasm-bindgen`-CLI, `twiggy`, `cargo-bloat`, `hyperfine`, `valgrind`) und noch fehlendes Bench-Harness werden nicht als Voraussetzung verlangt; Messmethoden aus `perf-budget.md` (nur `cargo` + `std`) verwendet. Noch nicht Messbares ehrlich als “nicht gemessen” berichten, nie als “erfuellt”.

## Vorher/Nachher-Tabelle in der PR-Beschreibung

- [ ] Tabelle vorhanden mit Spalten: Metrik | Budget-# | vorher (Baseline) | nachher | Maschine/Modus (`--release`, Median aus 5, falls Zeitwert).
- [ ] Jede betroffene Metrik (#1 bis #4) ist in der Tabelle vertreten oder als nicht betroffen/nicht messbar begruendet.

## 1. Tests — Signal-Latenz und -Invarianten (#1, haerteste Pruefung)

Nur bei Beruehrung von `lumen-core`:

- [ ] `cargo test -p lumen-core` gelaufen und Ergebnis im PR genannt (Invarianten sind deterministisch und immer zu pruefen, auch ohne Latenz-Harness).
- [ ] Invarianten unverletzt: Effekt laeuft genau 1x pro `set()` ausserhalb `batch()`; nicht abhaengige Effects 0x; in `batch()` bei N Sets genau 1x pro Effect. **Verletzung blockiert den Merge.**
- [ ] Latenz, falls gemessen: Referenz aus `perf-budget.md` (1x `Signal<u32>`, 1x `Effect` mit `get()`, Mittel ueber >= 100'000 `set()`), Budget **<= 1 us pro `set()`** (Median, `--release`, 5 Laeufe).
- [ ] Falls noch nicht messbar (kein Harness gelandet): Ist-Zustand offen aussprechen statt Budget als erfuellt zu markieren; Harness folgt als eigenes Ticket.
- [ ] Neue Tests liegen in `crates/<crate>/tests/<name>.rs` (kein `lib.rs`-Edit noetig), bestehende oeffentliche API (`signal`, `Effect`, …) weder umbenannt noch entfernt.

## 2. Allokationen — SSR in `render_to_string` (#2)

Nur bei Beruehrung von `lumen-view`:

- [ ] Referenzbaum R aus `perf-budget.md` verwendet (vor Messung gebaut, nur das Rendern gemessen); Formel statt Festzahl: **<= 1 + D Allokationen pro Render** (D = dynamische Knoten/Bindungen) und **Allokations-Bytes <= Output-Laenge + dynamische Bytes + 25 %**.
- [ ] Gemessen mit zaehlendem Allocator nach `perf-budget.md` (Zaehler nullen, Render N-mal, durch N teilen) oder — falls Harness noch fehlt — als “Baseline noch zu messen” vermerkt.
- [ ] Vor der ersten Baseline-Messung: Zielwert-Ueberschreitung ist nicht automatisch blockierend, braucht aber Begruendung im PR. Nach der Baseline gilt die 20-%-Regel (siehe Abschnitt 5).
- [ ] Bekannte Ist-Luecke nicht stillschweigend verschlimmert: Buffer ohne Kapazitaet (`String::new()`) und Klon pro dynamischer Bindung sind in `perf-budget.md` dokumentiert; neue Allokationen pro Render explizit ausweisen.

## 3. CSS-Groesse (#3, hartes Cap)

Nur bei Beruehrung von `lumen-material` (CSS/Palette):

- [ ] Gezaehlt wird `MATERIAL_CSS` + `LIGHT.to_css_vars(":root")` + `DARK.to_css_vars(".dark")` (beide Schemas, auch wenn das Demo-HTML nur Light schickt).
- [ ] Roh **<= 6'144 Bytes** und gzip **<= 1'536 Bytes** eingehalten. **Ueberschreitung blockiert den Merge** — kein “Budget noch nicht gemessen” fuer diese sofort messbare Metrik.
- [ ] Messung exakt nach `perf-budget.md` Abschnitt 3 (Laengen ausgeben, dann gzip-Wert bilden); blosses `cargo run -p lumen-demo | wc -c` ist nur Orientierung (ganze Seite), nicht der Cap-Wert.
- [ ] Design bleibt Material 3, Seed `#4F5BD5`; keine neue Designsprache, keine Emojis (Stil kurz halten).

## 4. Bundle — WASM-Groesse (#4, aspirational)

Nur bei Beruehrung von `lumen-web` / Demo-WASM:

- [ ] Gemessen: rohes `.wasm` aus `cargo build -p lumen-demo --target wasm32-unknown-unknown --release` (Dateigroesse roh und gzip), nicht das spaetere `wasm-bindgen`-Web-Bundle — beide Werte nicht stillschweigend gleichsetzen.
- [ ] Zielwerte zur Orientierung: **<= 524'288 Bytes (512 KiB) roh**, **<= 204'800 Bytes gzip**. Ueberschreitung des Absolutwerts blockiert nicht automatisch (aspirational), braucht aber Begruendung im PR; ab Baseline gilt die 20-%-Regel.
- [ ] Falls `wasm32`-Target nicht installiert ist: Zustand ehrlich berichten (“nicht gemessen”) statt einen Wert zu behaupten.

## 5. Regression und Merge-Blockade

- [ ] Kein betroffener Wert steigt um **> 20 %** gegenueber der Baseline (`main` / Vorher-Wert) — gilt fuer Latenz, Allokationen/Bytes, CSS-Groesse und WASM-Groesse, **auch wenn das absolute Budget noch eingehalten ist**.
- [ ] Harte Blockaden geprueft: CSS-Cap (#3) nicht ueberschritten, Signal-Invarianten (#1) nicht verletzt.
- [ ] Kein Budget wurde im Feature-PR still angehoben. Budget-Aenderung nur als eigene, sichtbare Aenderung in `docs/perf-budget.md` mit Vorher/Nachher-Messwerten und Grund, reviewt wie Code.
- [ ] Architektur unverletzt: kein VDOM (ein Effekt pro Text-/Attributknoten), Komponenten bleiben `fn(...) -> View`, SSR und WASM laufen ueber denselben View-Baum.

## Abschluss vor dem Fertigmeldung

- [ ] `cargo test -p <betroffenes-crate>` gelaufen, Ergebnis (auch Fehlschlaege, ehrlich) im Bericht genannt.
- [ ] Genau eine Datei bzw. abgegrenzter Ticket-Umfang beruehrt; keine `Cargo.toml`-, Workspace- oder `lib.rs`-Aenderung ohne ausdrueckliches Ticket.
- [ ] Alle betroffenen Abschnitte oben abgehakt oder mit Begruendung als nicht betroffen markiert; Vorher/Nachher-Tabelle ist im PR verlinkt.
