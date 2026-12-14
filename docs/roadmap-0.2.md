# Roadmap 0.2 — Vorschlag (Ticket #100)

Status: Vorschlag auf Basis von `docs/ROADMAP_100.md`, `README.md` und
`AGENTS.md`. Kein Code in diesem Ticket.

## Leitplanken

- Prioritäten bleiben: **Performance > Lesbarkeit > Design** (`AGENTS.md`,
  `README.md`). Design nur Material 3, Seed `#4F5BD5`; keine neue Designsprache.
- Kein VDOM: nach wie vor ein Effekt pro Text-/Attributknoten, Update-Kosten
  O(betroffen) statt O(Seite). SSR und WASM laufen über denselben View-Baum.
- Bestehende öffentliche API (`signal`, `Effect`, `el`, `render_to_string`,
  `Palette`, `button`, ...) wird nicht umbenannt oder entfernt.
- Jedes Arbeitspaket bleibt genau eine Datei; Verdrahtung (`mod`-Deklarationen,
  `lib.rs`) erfolgt erst in separaten Integrations-Tickets (`AGENTS.md` Regeln 1-3).

## Ziel von 0.2

0.2 macht die Performance-Behauptungen des Frameworks **messbar**, ergänzt die
zwei fehlenden Alltags-Features (**Forms**, **Keyed Lists**) und härtet den
**WASM-Pfad** (Build, Fehlerverhalten, Feature-Audit). Alles andere ist
bewusst Nicht-Ziel (siehe unten).

## Säule 1: Performance (höchste Priorität)

Grundlage, ohne die Features nicht abgenommen werden:

| # | Ticket | Ergebnis für 0.2 |
|---|---|---|
| 61 | Perf-Budget (`docs/perf-budget.md`) | Konkrete Budgets: Signal-Set→Effect, SSR-Allokationen, Bundle-Größe, CSS-Größe; Schwellen als Regression-Gate formuliert |
| 7+62 | Bench-Harness Signal-Set→Effect (`docs/bench-signals.md`, zusammenführen, nicht zweimal) | reproduzierbar laufender Bench-Pfad statt Testaufbau von Hand |
| 4 | Gleicher-Wert-Set ohne Notify evaluieren (`docs/signal-eq.md`) | Entscheidung ja/nein mit Begründung; wirkt direkt auf Notify-Kosten |
| 63 | SSR-Allocations-Audit (`docs/ssr-alloc.md`) | Allokations-Hotspots im String-Rendering benannt, Top-Fund umgesetzt oder als Folge-Ticket vermerkt |
| 64+65 | CSS-Größe und Bundle-Größe messen (`docs/css-size.md`, `docs/bundle-size.md`) | Zahlen statt Schätzgefühl, Kürzungsmaßnahmen wo billig |
| 66 | Router-Hot-Path-Audit (`docs/router-perf.md`) | nur Audit des bestehenden Routers, keine neuen Router-Features |
| 67 | Clone-Kosten `get()` (`docs/clone-costs.md`) | Kosten quantifiziert; API bleibt (`signal`/`get`-Semantik unverändert), ggf. Empfehlung in Doku |
| 68+69 | Release-Profil und LTO-Wirkung prüfen (`docs/release-profile.md`, `docs/lto.md`) | dokumentierte Build-Flags mit gemessener Wirkung |
| 70 | PR-Perf-Checkliste (`docs/perf-checklist.md`) | Checkliste, an der jedes 0.2-Ticket gemessen wird |

Korrektheits-Gate für Säule 1 (Performance ohne diese Semantik ist wertlos):

- #1 Batch verschachtelt, #2 Computed-Ketten A→B→C, #3 Dispose-Semantik,
  #8 Diamond-Dependencies glitch-frei — alle als Tests in `crates/lumen-core/tests/`.
- #11 Escaping-Tests (`crates/lumen-view/tests/escaping.rs`) als Gate für Forms.

Abnahme: Jede Zahl in Budget/Doku stammt aus einem dokumentierten Lauf;
kein Perf-Claim im README/Changelog ohne Bench- oder Audit-Beleg.

## Säule 2: Keyed Lists

| # | Ticket | Ergebnis für 0.2 |
|---|---|---|
| 16 | Keyed-Lists-Design (`docs/keyed-lists.md`) | Key-Typ (String vs. generisch `Hash + Eq`), Verhalten bei Duplikat-Keys (Panic vs. letztes gewinnt — eine Variante festlegen), Reuse-/Move-Semantik SSR vs. WASM |
| 15 | `each()`-Helper, unverdrahtet (`crates/lumen-view/src/each.rs`) | Entwurf nach Design #16, noch ohne `mod`-Verdrahtung |
| 12 | Listen-Rendering mit Fragment testen (`crates/lumen-view/tests/lists.rs`) | Fragment-Verhalten im SSR-String fixiert |

Reihenfolge strikt: Design (#16) → Entwurf (#15) → Tests (#12) →
Integrations-Ticket (Verdrahtung). Abnahme: stabile Identität über Re-Render,
entfernte Einträge geben ihre Effekte frei (Bezug #3 Dispose), unveränderte
Einträge werden im WASM-Pfad nicht unnötig neu aufgebaut; kein VDOM-Diff.

## Säule 3: Forms (controlled inputs)

| # | Ticket | Ergebnis für 0.2 |
|---|---|---|
| 17 | Forms: controlled inputs, Design (`docs/forms.md`) | Binding-Richtung festgelegt: Signal ist Quelle der Wahrheit, `value`/`checked` als Attribut-Bindung, Input-Event schreibt einmalig zurück; API-Form (Attribut-Binder vs. Callback) hier entschieden, nicht im Code |
| 56 | `Signal<String>` vs. generisch (`docs/dynamic-any.md`) | nur die für Forms nötige Entscheidung (Text-Inputs zuerst; generische Werte bleiben möglich, aber nicht Ziel von 0.2) |
| 58 | Formular-Beispiel unverdrahtet (`examples/form.rs`) | lauffähige Skizze als Abnahme-Beispiel, kein neuer Example-App-Bau #59 |
| — | Folge-Tickets (aus #17 abgeleitet, je eine Datei) | nativer `input`/`textarea`/`select` controlled verdrahten, Tests in `crates/lumen-view/tests/` bzw. `crates/lumen-web/tests/` |

Abnahme: Tippen aktualisiert das Signal genau einmal, SSR rendert den
aktuellen Wert escaped (#11), kein uncontrolled Drift zwischen DOM und Signal
nach externem Set. Neue Material-Formular-Komponenten sind nicht Teil dieser
Säule (siehe Nicht-Ziele).

## Säule 4: WASM-Härtung

| # | Ticket | Ergebnis für 0.2 |
|---|---|---|
| 44 | wasm32-Build prüfen (`docs/wasm-build-check.md`) | `cargo build --target wasm32-unknown-unknown --release` grün, Ergebnis dokumentiert — Gate für alles andere in dieser Säule |
| 45 | Trunk/`wasm-bindgen-cli`-Anleitung (`docs/wasm-build.md`) | reproduzierbarer Build-Weg ohne Raten |
| 41+42 | Native Mount und Binding-Verhalten testen (`crates/lumen-web/tests/`) | Mount- und Ein-Effekt-pro-Bindung-Semantik auf nativem Testpfad fixiert |
| 43 | Event-Lebenszeit dokumentieren (`docs/wasm-events.md`) | Listener-/Closure-Lebenszeit und Cleanup-Regel schriftlich |
| 47 | Perf-Modell Textknoten (`docs/perf-model.md`) | Kostenmodell Effekt→Textknoten mit Budget #61 verknüpft |
| 48 | Web-Sys-Feature-Audit (`docs/websys-audit.md`) | nur genutzte Features aktiv; Fundus minimiert (Bundle-Größe #65) |
| 49 | WASM-Fehlerbehandlung (`docs/wasm-errors.md`) | Festlegung: wo Panik erlaubt ist, wo Fehler propagiert wird; keine stillen Fehler |
| 50 | CSS-Auslieferung, Design (`docs/css-delivery.md`) | Entscheidung Inline vs. ausgeliefert, gekoppelt an CSS-Größe #64 |

Abnahme: wasm32-Release-Build + native `lumen-web`-Tests grün, Audit-Liste in
#48 ohne ungenutzte Features, Fehlerpfade aus #49 in Tests oder Doku belegt.

## Reihenfolge

1. **Messen & Tore:** #61, #7/#62, #1, #2, #3, #8, #4, #11, #44.
2. **Designs (blockieren Implementierung):** #16 (Keyed Lists), #17 (Forms),
   #49/#43 (WASM-Fehler/Events), #56 (nur Forms-relevant).
3. **Implementieren, unverdrahtet + Tests:** #15, #12; Forms-Folge-Tickets aus
   #17; #41, #42.
4. **Audit & Kürzen:** #63, #64, #65, #66, #67, #68, #69, #48 — Ergebnisse in
   die Budgets aus #61 zurückschreiben.
5. **Integration (jeweils eigenes Ticket):** `mod`-Verdrahtung für `each()`
   und Forms, danach Smoke-/Snapshot-Läufe als Release-Gate
   (`cargo test --workspace`, wasm32-Build aus #44).

## Explizite Nicht-Ziele für 0.2

Alles aus `ROADMAP_100.md`, das hier nicht steht, ist für 0.2 gestrichen:

- **Router-Ausbau:** #21–#30 (Trailing-Slash-/Query-/Wildcard-Tests als
  Feature-Begleitung, Percent-Decoding #25, Nav-Guards #26, Scroll #27,
  Typed Params #28, Route-Priorität #30). Einzige Ausnahme: das Audit #66.
- **Neue Material-Komponenten:** #35 Switch, #36 Checkbox, #37 Dialog, #38 List,
  #39 Snackbar. Forms nutzen native Elemente bzw. vorhandene Komponenten.
- **Hydration (#46)** und **SSR-Streaming (#20):** nur Designs existieren ggf.,
  keine Implementierung in 0.2.
- **App-Ebene:** Auth-Guard #84, Loading-States #85, Error-Boundaries #86,
  i18n #87, Runtime-Seed #88, SEO #90, App-Layout/State-Konventionen
  #81–#83 als Features (A11y-Checkliste #89 nur, falls Forms sie berührt).
- **DX/Makros:** `view!`-Debatte #57, Tutorial #55, Todo-Skizze #59,
  Store-Beispiel #9, Komponenten-Katalog #53 über das für Forms Nötige hinaus.
- **CI-/Tooling-Ausbau:** #60, #71–#79 (GitHub-Actions-Entwürfe, Miri, Coverage,
  Fuzz-Idee). Lokale Gates (Workspace-Test, wasm32-Build) genügen für 0.2.
- **Release-Infra:** #92–#99 außer Versionsnummer/Changelog-Eintrag des
  0.2-Releases selbst; kein docs.rs-/Metadaten-Umbau.
- **Architektur-Brüche:** kein VDOM, keine Backend-/Server-Komponente, keine
  Umbenennung/Entfernung öffentlicher API, keine neue Designsprache.
- **Generische Signal-Werte als Feature:** `Signal<String>` bleibt der
  0.2-Normalfall; generische Erweiterungen nur, wenn #56 sie für Forms fordert.

## Offene Entscheidungen (in 0.2 zu schließen, nicht offen zu lassen)

- Key-Typ und Duplikat-Verhalten für Keyed Lists (#16).
- Forms-API-Form: Attribut-Binder oder Callback (#17) — vor Implementierung.
- Gleicher-Wert-Set: Notify unterdrücken oder nicht (#4), mit Bench-Beleg (#7).
- Konkrete Budget-Zahlen: erst nach #7/#63/#65 messen, dann in #61 festschreiben.
- CSS-Auslieferung: inline oder extern (#50), abhängig von #64.

## Exit-Kriterien für 0.2

- [ ] Budgets aus #61 mit gemessenen Werten gefüllt, Checkliste #70 angehängt
- [ ] Core-Gate-Tests #1, #2, #3, #8 und Escaping #11 grün
- [ ] Keyed Lists: Design #16 entschieden, `each()` verdrahtet, Tests #12 grün
- [ ] Forms: controlled `input`/`textarea`/`select` mit Beispiel #58 lauffähig
- [ ] WASM: Build #44/#45 reproduzierbar, Audits #47/#48/#49 abgelegt,
      `lumen-web`-Tests #41/#42 grün
- [ ] Keine der Nicht-Ziele oben ist als Feature in 0.2 gelandet
