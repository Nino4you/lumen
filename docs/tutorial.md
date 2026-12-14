# Tutorial: Counter, M3-Button und Router-Seite

Du baust in drei kurzen Schritten eine Seite aus einem Zähler, einem
Material-3-Button und einer Router-Seite. Alle Namen unten sind echte
Lumen-APIs (wie in `examples/demo/src/main.rs`).

Grundideen:

- Eine Komponente ist eine Funktion `fn(...) -> View`.
- `signal(wert)` hält einen Wert; `get()` liest, `set(v)` schreibt,
  `update(|v| ...)` ändert ihn in-place.
- Ein `Effect` läuft sofort und erneut, wenn ein gelesenes Signal
  sich ändert. Es gibt keinen Virtual DOM: ein Effekt aktualisiert
  nur seine eine Bindung (hier: einen Textknoten).

Die Imports stehen bei jedem Schritt dabei — am Ende einfach
zusammenführen.

## 1. Counter mit Signal und Effekt

```rust
use lumen::material::{button, headline, ButtonVariant};
use lumen::{el, fragment, signal, Effect, View};

pub fn counter_page() -> View {
    let count = signal(0i64);
    let label = signal("Klicks: 0".to_string());

    let counter_effect = Effect::new({
        let (c, l) = (count.clone(), label.clone());
        move || l.set(format!("Klicks: {}", c.get()))
    });
    std::mem::forget(counter_effect); // Effekt am Leben halten

    fragment([
        headline("Hallo von Lumen"),
        el("p").child(label).build(),
        button("Zähler erhöhen", ButtonVariant::Filled, {
            let c = count.clone();
            move || c.update(|n| *n += 1)
        }),
    ])
}
```

So liest sich das:

1. `count` ist der Zustand (`i64`), `label` ist sein Text.
2. Der `Effect` liest `c.get()` und schreibt das neue Label mit
   `l.set(...)`. Dadurch läuft er bei jedem Klick erneut —
   aber nur der Textknoten mit `label` wird neu geschrieben.
   Wichtig: Den `Effect`-Handle nicht fallen lassen; `Drop`
   stoppt den Effekt. Die Demo behält ihn deshalb bewusst
   mit `std::mem::forget(...)` am Leben.
3. `.child(label)` bindet das Signal direkt an den Textknoten
   des `<p>`-Elements.

Zum Ausprobieren genügt die Demo (`cargo run -p lumen-demo`), die
genau diese Bausteine mit `app_bar(...)`, `card(...)` und
`el("main")` zu einer Seite zusammensetzt.

## 2. M3-Button und Styling

Ein M3-Button ist eine Funktion mit drei Argumenten:
Label, Variante und Klick-Closure:

```rust
use lumen::material::{button, ButtonVariant};

button("Speichern", ButtonVariant::Filled, || {});
// Varianten: Filled, Tonal, Outlined, Text
```

Die Klick-Closure aus Schritt 1 (`move || c.update(|n| *n += 1)`)
ist dasselbe Muster: Sie besitzt eine geklonte `Signal`-Kopie und
ändert den Wert — der Effekt aus Schritt 1 reagiert automatisch.

Für das Aussehen brauchst du nur die Palette (Material 3, Seed
`#4F5BD5`) plus das mitgelieferte CSS:

```rust
use lumen::material::{Palette, Scheme, MATERIAL_CSS};

let css = format!(
    "{}{}",
    Palette::for_scheme(Scheme::Light).to_css_vars(":root"),
    MATERIAL_CSS
);
```

## 3. Router-Seite

Routen sind Muster-Strings. `:name` fängt ein Segment als Param,
ein abschließendes `*` fängt den Rest der URL:

```rust
use lumen::router::Router;

let router = Router::new(&["/", "/users/:id"]);
router.navigate("/users/42");

assert_eq!(router.path(), "/users/42");
let (pattern, params) = router.resolve(&router.path()).unwrap();
assert_eq!(pattern, "/users/:id");
assert_eq!(params["id"], "42");
```

`resolve` gibt das spezifischste passende Muster plus seine
`Params` zurück. Daraus baust du die Seite als normale `View`-Funktion:

```rust
use lumen::material::headline;
use lumen::router::Router;
use lumen::View;

pub fn page(router: &Router) -> View {
    match router.resolve(&router.path()) {
        Some((pattern, params)) if pattern == "/users/:id" => {
            headline(format!("User {}", params["id"]))
        }
        Some(_) => headline("Start"),
        None => headline("404"),
    }
}
```

Merke dir die Reihenfolge: Der Router sortiert nach Spezifität
(statisches Segment > `:param` > `*`), bei Gleichstand zählt die
Registrierungsreihenfolge. Für `/users/new` gewinnt also immer
`"/users/new"` — egal ob `"/users/:id"` davor steht.

`navigate(path)` setzt nur das Signal `router.current`;
`page(router)` liest den Pfad beim Bauen. Für einen Button genügt
eine geklonte `Rc<Router>`-Referenz in der Klick-Closure:

```rust
use std::rc::Rc;

let router = Rc::new(Router::new(&["/", "/users/:id"]));
let target = router.clone();
button("Zu User 42", ButtonVariant::Text, move || {
    target.navigate("/users/42")
});
```

### Hilfen des Routers

| API | Zweck |
|---|---|
| `Route::new("/users/:id").match_path(path)` | einzelnes Muster gegen einen Pfad prüfen |
| `parse_query("?a=1&b=two")` | Query-String in `Params` zerlegen (Keys und Werte werden percent-dekodiert, `+` bleibt literal — siehe Abschnitt 5) |
| `MemoryHistory::new("/").push("/users/42")` | Pfad-Signal nur im Speicher, z. B. für Tests und SSR |

## Prüfen

```bash
cargo run -p lumen-demo   # komplette HTML-Seite mit Counter + M3-Button
cargo test --workspace    # inkl. Router- und Button-Tests
```

## 4. Zwei-Wege-Textfeld mit `bound_text_field`

`bound_text_field(label, value)` ist das controlled Textfeld: Das
Signal treibt den `value`-Wert des `<input>`, und Tippen schreibt
zurück in dasselbe Signal — ohne eigenen `Effect` und ohne
Re-Render des Baums (ein Effekt pro Bindung, wie in Abschnitt 1).

Echte Signatur (`crates/lumen-material/src/components.rs`, exportiert
über `lumen::material`):

```rust
pub fn bound_text_field(label: &str, value: Signal<String>) -> View
```

```rust
use lumen::material::bound_text_field;
use lumen::{el, fragment, render_to_string, signal};

let name = signal("Ada".to_string());
let view = fragment([
    bound_text_field("Name", name.clone()),
    el("p").child(name.clone()).build(),
]);

name.set("Bob".to_string()); // programmatisch setzen geht genauso
assert!(render_to_string(&view).contains(r#"value="Bob""#));
```

Intern klont `bound_text_field` das Signal als Writer und ruft
`text_field(label, value, move |s| writer.set(s))`. Brauchst du die
rohe Eingabe selbst (transformieren, ablehnen, mitprotokollieren),
nimm direkt `text_field` — der Handler bekommt den vollen String
bei jedem Tastenschlag:

```rust
pub fn text_field(label: &str, value: Signal<String>, on_input: impl Fn(String) + 'static) -> View
```

```rust
use lumen::material::text_field;

let name = signal(String::new());
let view = text_field("Name", name.clone(), {
    let n = name.clone();
    move |s| n.set(s.to_uppercase()) // abgelehnter/transformierter Wert korrigiert das Feld
});
```

Merke: In Handlern liest du mit `get_untracked()`, in
`Effect`/`Computed` mit `get()` — `bound_text_field` erspart dir
diese Unterscheidung für den Standardfall Tippen ↔ Signal.

## 5. Percent-dekodiertes Routing (`%20`, Query)

Seit der Percent-Decoding-Arbeit dekodiert der Router Param-Werte,
Wildcard-Reste, statische Segmente und Query-Paare genau einmal.
`+` bleibt dabei literal (kein Leerzeichen) — nur `%20` wird zum
Leerzeichen.

```rust
use lumen::router::{percent_decode, Router};

let router = Router::new(&["/users/:id"]);
let (pattern, params) = router.resolve("/users/hello%20world").unwrap();
assert_eq!(pattern, "/users/:id");
assert_eq!(params["id"], "hello world"); // %20 dekodiert

assert_eq!(percent_decode("hello%20world"), "hello world");
assert_eq!(percent_decode("%2520"), "%20"); // genau ein Durchlauf
assert_eq!(percent_decode("a+b"), "a+b"); // '+' bleibt literal
assert_eq!(percent_decode("a%2Bb"), "a+b");
```

Für Muster:

```rust
use lumen::router::Route;

let r = Route::new("/users/:id");
assert_eq!(r.match_path("/users/Jos%C3%A9").unwrap()["id"], "José");
assert_eq!(r.match_path("/users/a%2Fb").unwrap()["id"], "a/b"); // %2F ist Daten, kein neues Segment

let files = Route::new("/files/*");
assert_eq!(
    files.match_path("/files/a%20b/c%2Fd").unwrap()["*rest"],
    "a b/c/d" // je Segment dekodiert, dann mit '/' verbunden
);
```

Statische Segmente vergleichen dekodiert auf beiden Seiten
(`/users/n%65w` trifft `/users/new`) — und nach Spezifität
sortiert gewinnt `/users/new` gegen `/users/:id`, auch für die
codierte Schreibweise (Abschnitt 3). Param-*Namen* werden nicht
dekodiert, nur die Werte.

Query-Strings zerlegt `parse_query` erst an rohem `&`/`=` und
dekodiert dann Keys und Werte — codierte Trenner (`%26`, `%3D`)
erzeugen keine neuen Paare:

```rust
use lumen::router::parse_query;

let q = parse_query("?q=hello%20world&name=Jos%C3%A9&x=a%26b%3Dc");
assert_eq!(q["q"], "hello world");
assert_eq!(q["name"], "José");
assert_eq!(q["x"], "a&b=c");

assert_eq!(parse_query("a=b+c")["a"], "b+c"); // '+' bleibt literal
assert_eq!(parse_query("a=1&a=2")["a"], "2"); // doppelte Keys: letzter gewinnt
```

Fehlerfall-Verhalten (kein Panic): Malformed Escapes (`%`, `%2`,
`%2G`) bleiben literal und das Scannen läuft dahinter weiter;
sind die dekodierten Bytes kein gültiges UTF-8 (z. B. `%FF`),
gibt `percent_decode` die Komponente unverändert zurück.

## 6. Weitere Komponenten: Dialog, Snackbar, Layout

Alle drei gibt es als reine `View`-Funktionen unter
`lumen::material::{...}` (Re-Exports in
`crates/lumen-material/src/lib.rs`). Die echten Signaturen:

```rust
pub fn dialog(title: &str, title_id: &str, content: View, actions: Vec<View>) -> View
pub fn snackbar(message: &str, action_label: Option<&str>, on_action: impl Fn() + 'static) -> View
pub fn snackbar_host() -> View
pub fn page(content: View) -> View
pub fn sidebar(label: &str, items: Vec<View>) -> View
pub fn sidebar_item(label: &str, href: &str, active: bool) -> View
```

### Dialog

```rust
use lumen::material::{button, dialog, ButtonVariant};
use lumen::text;

dialog(
    "Notiz löschen?",
    "delete-note-title", // eindeutig/stabil; paart <h2 id> mit aria-labelledby
    text("Das kann nicht rückgängig gemacht werden."),
    vec![
        button("Abbrechen", ButtonVariant::Text, || {}),
        button("Löschen", ButtonVariant::Filled, || {}),
    ],
)
```

`dialog` rendert `<dialog class="md-dialog">` mit Titel-`<h2>`,
Inhalt und `.md-dialog-actions` in der vorgegebenen Reihenfolge
(üblicherweise dismissive Aktion zuerst). Wichtig: Es gibt noch
**kein** `open`-Binding und keinen `showModal()`/`close()`-Sync,
Scrim-Dismissal oder Focus-Trap — das ist Markup/Scaffold
(`crates/lumen-material/src/dialog.rs`, Tickets in `docs/dialog.md`).
Offen/geschlossen steuerst du aktuell selbst.

### Snackbar

```rust
use lumen::material::{snackbar, snackbar_host};

snackbar("Gespeichert", Some("Rückgängig"), || {}); // mit Action-Button
snackbar("Gespeichert", None, || {}); // ohne Button; on_action wird trotzdem erwartet
snackbar_host(); // leerer, immer gemounteter aria-live="polite"-Host
```

Auch die Snackbar ist rein präsentativ: Timer und Queue sind
Folge-Tickets (`docs/snackbar.md`). Du mountest `snackbar(...)`,
wenn die Nachricht erscheinen soll; `snackbar_host()` ist der
leere Live-Region-Platzhalter für die künftige Queue — Sichtbarkeit
ist Anwesenheit/Abwesenheit im Baum, nie `display:none`.

### Layout-Bausteine

Eine Funktion `layout(...)` existiert nicht — das Modul
`material::layout` exportiert `page`, `sidebar` und `sidebar_item`
(die Shell-Komposition ist aufgeschoben, `docs/layout.md`):

```rust
use lumen::material::{headline, page, sidebar, sidebar_item};
use lumen::fragment;

fragment([
    sidebar("Primary", vec![
        sidebar_item("Home", "/", true),     // aktiv: md-sidebar-item-active + aria-current="page"
        sidebar_item("Notes", "/notes", false),
    ]),
    page(headline("Start")),
])
```

`page(content)` ist das einzige `<main id="md-main">` des Baums
(genau eines pro Tree, Caller-Vertrag) und Ziel des Skip-Links.
`sidebar(label, items)` rendert `<aside><nav aria-label="{label}">`
und erwartet `sidebar_item(...)`-Views als Items.
