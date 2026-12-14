# Leistungs-Budgets

Prioritaet aller Arbeit: **Performance > Lesbarkeit > Design** (`AGENTS.md`).
Diese Datei definiert messbare Soll-Werte. Ein Wert ohne Messung gilt als
nicht eingehalten.

Stand der Messtechnik: Es gibt **noch kein Bench-Harness** im Repo (kein
`benches/`, kein Criterion in den `Cargo.toml`-Dateien erprueft). Fuer die
ersten Messungen reichen `cargo` + `std` (keine neue Abhaengigkeit noetig);
die Harness-Dateien sind Folge-Tickets. Nicht installiert (erprueft):
`wasm-bindgen`-CLI, `twiggy`, `cargo-bloat`, `hyperfine`, `valgrind` — keins
davon ist Voraussetzung fuer die untenstehenden Messungen.

## Budgets

Alle Zeitwerte: `--release` (Workspace-Profil: `opt-level=3`, Thin-LTO),
warme Maschine, Median aus 5 Prozess-Laeufen. Debug-Werte sind ungueltig
und duerfen nicht verglichen werden.

| # | Metrik | Referenz | Budget | Art |
|---|---|---|---|---|
| 1 | Signal `set` -> Effect-Laufzeit (synchron, `.set()` kehrt erst nach dem Effect zurueck) | 1x `Signal<u32>`, 1x `Effect` liest per `get()` und inkrementiert einen Zaehler; Mittel ueber >= 100'000 `set()`-Aufrufe | **<= 1 us pro `set()`** (Median). Invarianten (hart, deterministisch): Effekt laeuft genau 1x pro `set()` ausserhalb `batch()`; nicht abhaengige Effects 0x; in `batch()` bei N Sets genau 1x pro Effect | Ziel + Invarianten hart |
| 2 | SSR-Allokationen in `render_to_string` | Referenzbaum R: 100x `<p>` mit statischem Text + je 1 dynamischem `Signal<String>`-Kind; Baum wird vor der Messung gebaut, gemessen wird nur das Rendern | **<= 1 + D Allokationen pro Render** (D = Zahl dynamischer Knoten/Bindungen in R, hier 100) und **Allokations-Bytes <= Output-Laenge + dynamische Bytes + 25 %**. Formel statt Festzahl, damit R wachsen darf | Ziel; Baseline zuerst messen (s. u.) |
| 3 | CSS-Groesse | `MATERIAL_CSS` + `LIGHT.to_css_vars(":root")` + `DARK.to_css_vars(".dark")` aus `lumen-material` | **<= 8'192 Bytes roh** und **<= 2'048 Bytes gzip** | Hartes Cap (2026-12-14 ausdruecklich angehoben, s. Ist-Werte) |
| 4 | WASM-Bundle (Demo) | Rohes `.wasm` aus `cargo build -p lumen-demo --target wasm32-unknown-unknown --release` | **<= 524'288 Bytes (512 KiB) roh**, <= 204'800 Bytes gzip | Aspirational (Anstreben, kein automatischer Block) |

Ist-Werte (Stand: aus dem Quellcode gezaehlt bzw. noch nicht gemessen):

- CSS (gemessen 2026-12-14 nach Welle 5: Switch/Checkbox/List/
  Dialog/Snackbar/Layout + Focus-Regeln): `MATERIAL_CSS` = 4'552 Bytes
  roh / 1'081 Bytes gzip-9; eine Palette = 1'066 Bytes; Summe beider
  Schemas = 6'684 Bytes roh. Cap #3 wurde dafuer ausdruecklich von
  6'144 auf 8'192 Bytes roh (gzip 1'536 -> 2'048) angehoben:
  vorher 5'207 Bytes roh vor diesen Komponenten (zuvor `MATERIAL_CSS`
  3'075 B), nachher 6'684 Bytes — Zuwachs = neue Komponenten-Regeln,
  keine Aufblaehung bestehender Regeln.
- Signal-Latenz (gemessen, docs/bench-signals.md): Median 44,6 ns/set
  vor dem Diamond-Scheduling-Fix; danach 63,8 ns/set (1 Lauf, gleiche
  Maschine/Methode) — Scheduling kostet ~19 ns, Budget #1
  (<= 1 us) weiter um Faktor ~15 unterschritten.
- SSR: `render_to_string` startet mit `String::new()` ohne Kapazitaet
  (`crates/lumen-view/src/lib.rs`), der Buffer waechst per Reallocation;
  jede dynamische Bindung klont ihren `String` (`get_untracked()`).
  Budget #2 ist also ein Zielwert mit bekannter Luecke — die erste
  Messung legt die Ist-Baseline fest, danach greift die Regressionsregel.
- WASM (gemessen, docs/bundle-size.md): nach Welle 6 = 920'121 Bytes
  roh / 199'120 Bytes gzip (gzip unter Budget #4, roh darueber).
  Signal-Latenz: s. o. Keine Aussage "erfuellt" ohne Messung.

## Wie gemessen wird

### 1. Signal-Latenz (std + cargo, keine neue Dependency)

Harness als Beispiel-/Test-Binary (Folge-Ticket, z. B. in
`crates/lumen-core/tests/` oder als Example), Kern ist nur `Instant`:

```rust
let s = signal(0u32);
let runs = Cell::new(0u32);
let _e = Effect::new({ let s = s.clone(); move || { runs.set(runs.get() + s.get()); } });
for i in 0..10_000 { s.set(i); }              // Warmup
let t = Instant::now();
for i in 0..1_000_000 { s.set(i); }
let ns_pro_set = t.elapsed().as_nanos() / 1_000_000;
assert_eq!(runs.get(), 1_010_000);           // exakt 1 Lauf pro set
```

```bash
cargo test --release -p lumen-core -- --nocapture   # 5x laufen, Median nehmen
cargo test -p lumen-core                              # Invarianten (runs, batch) - deterministisch, immer
```

### 2. SSR-Allokationen (zaehlender Allocator, nur std)

Ein `#[global_allocator]`-Wrapper um `System`, der `alloc`-Aufrufe und
Bytes in `AtomicUsize` zaehlt (pro Binary genau einer). Ablauf: Baum R
bauen, Zaehler auf 0, `render_to_string(&r)` 1'000x aufrufen, durch
1'000 teilen. Konsistent innerhalb eines Laufs vergleichen.

```bash
cargo test --release -p lumen-view -- --nocapture    # Harness aus Folge-Ticket
```

### 3. CSS-Groesse (sofort messbar, ohne neues Harness)

```bash
cargo run --release -p lumen-demo | wc -c            # ganze Seite (HTML+CSS), nur zur Orientierung
# Exakt: Laenge von MATERIAL_CSS + LIGHT/DARK to_css_vars ausgeben
# (kleines Test-/Example-Programm), dann:
# <programm> | gzip -c | wc -c                       # gzip-Wert fuer Budget #3
```

### 4. WASM-Bundle

```bash
rustup target add wasm32-unknown-unknown            # hier noch nicht installiert
cargo build -p lumen-demo --target wasm32-unknown-unknown --release
wc -c target/wasm32-unknown-unknown/release/lumen_demo.wasm
gzip -c target/wasm32-unknown-unknown/release/lumen_demo.wasm | wc -c
```

Das rohe Cargo-`.wasm` ist der Messwert fuer Budget #4. Das spaeter per
`wasm-bindgen`-CLI erzeugte Web-Bundle (`.wasm` + JS-Glue) ist ein
separater, spaeter zu definierender Wert — nicht stillschweigend gleichsetzen.

## Regressionsregel (Merge-Blockade)

1. **Baseline** ist der Wert auf `main` (bzw. vor der Aenderung), gemessen
   mit der Referenz oben, gleiche Maschine, `--release`. Zeitwerte als
   Median aus 5 Laeufen; Groessen- und Allokationswerte sind deterministisch.
2. **Blockiert den Merge**, wenn irgendein Wert um **> 20 %** gegenueber
   der Baseline steigt (Latenz, Allokationen/Bytes, CSS-Groesse,
   WASM-Groesse) — auch wenn das absolute Budget noch eingehalten ist.
   Begruendung: relative Vergleiche auf einer Maschine sind rauscharm;
   absolute Ziele allein wuerden schleichende Verschlechterung durchlassen.
3. **Blockiert den Merge** ausserdem bei Ueberschreitung des CSS-Caps
   (#3) und bei Verletzung der Signal-Invarianten (#1, deterministisch
   per `cargo test -p lumen-core` pruefbar).
4. **Nicht automatisch blockierend:** Ueberschreitung des WASM-Absolutwerts
   (#4, aspirational) und des SSR-Zielwerts (#2) vor der ersten
   Baseline-Messung. Ab der Baseline gilt fuer beide die 20-%-Regel (#2),
   und jede Ueberschreitung braucht eine Begruendung im PR.
5. **Ausnahme nur explizit:** Ein Budget wird nicht im Feature-PR still
   angehoben. Erhoehung = eigene, sichtbare Aenderung in dieser Datei
   mit Vorher/Nachher-Messwerten und Grund (z. B. neue Komponente),
   reviewt wie Code.
6. **Keine Messung, keine Freigabe:** Wer `lumen-core` (Reaktivitaet),
   `lumen-view` (SSR), `lumen-material` (CSS/Palette) oder `lumen-web`/
   Demo-WASM anfasst, legt die betroffenen Vorher/Nachher-Werte in die
   PR-Beschreibung (Tabelle: Metrik, vorher, nachher, Maschine/Modus).
   Ein einzelner Ausreisser bei Zeitwerten blockiert nicht — der Median
   aus 5 Laeufen entscheidet.
