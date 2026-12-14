# App Layout — Folder and Module Convention for Lumen Apps

Status: convention for application code built on Lumen. It does not
describe the framework crates themselves, and it changes no code.

Priorities remain **performance > readability > design** (`AGENTS.md`).
The layout follows directly from Lumen's architecture: there is no
VDOM, components are plain functions `fn(...) -> View`, and one effect
per text/attribute binding does the updating. So an app is organised
by *who creates state once*, *who composes a page*, and *who only
renders a reusable piece* — not by re-render boundaries, because
there are none.

## 1. Basis in this workspace

The convention is generalised from what already exists here:

| Existing structure | What the convention takes from it |
|---|---|
| Workspace members are the framework crates plus one app crate, `examples/demo` (`Cargo.toml` at the root) | An app is **one workspace-member crate**, not a set of loose files next to the framework |
| `examples/demo/Cargo.toml`: package `lumen-demo`, workspace-inherited version/edition/license, path dependency on the `lumen` facade, `crate-type = ["cdylib", "rlib"]`, wasm-only dependencies gated by `target.'cfg(target_arch = "wasm32")'` | App crates copy this shape: depend on the facade, keep wasm dependencies target-gated |
| `examples/demo/src/main.rs`: native entry that builds one view and prints the SSR document via `render_to_string` | Native entry stays a thin shell (see §4) |
| `examples/demo/src/lib.rs`: wasm entry (`#[cfg(target_arch = "wasm32")]`) that mounts the same kind of view into `#app` via `lumen::mount` | Wasm entry stays a thin shell too — but both entries must call **one shared root builder**, instead of duplicating view construction as the demo scaffold still does |
| `examples/store.rs`: one `AppState` in a single `Signal`, actions as the only mutation site, `Computed` for derived values, an effect mirroring a derived label into a `Signal<String>` for the view | The `state/` pattern in §3.3 |
| `examples/todo.rs`, `examples/form.rs`, `examples/theme-toggle.rs`: single-file sketches, explicitly **not wired** into the workspace and not built by Cargo | A single file is a proof-of-concept shape, not the layout for a multi-page app (§6) |
| Framework crates keep one topic per file (`palette.rs`, `components.rs`, `each.rs`, `typed.rs`, …) and declare/re-export modules only in `lib.rs` | One topic per file in the app; namespace roots contain declarations, no logic (§5) |
| Tests live in `crates/<crate>/tests/<name>.rs` and are found by Cargo automatically | App tests live in `tests/<name>.rs` in the app crate (§5) |
| App code imports the facade shapes `lumen::{…}`, `lumen::material::{…}`, `lumen::router::{…}` (demo, tutorial) | Apps import through the facade namespaces, not deep crate paths |

Framework layers (`lumen-core`, `lumen-view`, `lumen-web`,
`lumen-router`, `lumen-material`, facade `lumen`) are **not** copied
into an app. If generic widgets, tokens, routing, or reactivity are
needed, they come from those crates (§6, promotion rule).

## 2. Canonical layout

A wired app today lives at `examples/<app>/`, like `examples/demo`,
with package name `lumen-<app>`. When an example becomes a shipped
product, it may move to `apps/<app>/`; that move — including the
workspace `members` entry and any `lib.rs` wiring — is one explicit
integration step, never a side effect of adding a module (parallel
work rules in `AGENTS.md`).

```text
examples/<app>/
  Cargo.toml                  package, facade dependency, wasm gating
  src/
    lib.rs                    module declarations, narrow re-exports,
                              wasm start (mount into #app) only
    main.rs                   native/SSR entry only
    app.rs                    root builder: creates store + router once,
                              composes the shell, owns long-lived handles
    routes.rs                 route table + dispatch to pages, 404
    theme.rs                  Palette + MATERIAL_CSS assembly
    pages.rs                  namespace root (declarations only)
    pages/
      home.rs                 one page per file
      users.rs
      users/
        detail.rs             only when a page needs several files
    components.rs             namespace root (declarations only)
    components/
      app_header.rs           reusable, app-specific widgets
      todo_item.rs
    state.rs                  namespace root (declarations only)
    state/
      store.rs                global AppState signal + actions + Computed
      session.rs              a further slice, only when unrelated
  tests/
    routing.rs                resolve/dispatch behaviour, via public root
    store_actions.rs          state actions without a DOM
    pages_render.rs           render_to_string snapshots per page
```

Rules that come with the tree:

- **Empty folders/files are not created in advance.** A layer starts
  as a single file (`src/pages.rs` can hold a small app's pages);
  it becomes a folder only when a second file appears in it. The
  folder form and the single-file form are the same module either way.
- **Depth is capped at two levels below `src/`** (`pages/users/detail.rs`
  is the deepest shape). Needing more means the feature has outgrown
  a folder — extract it per §6 instead of nesting deeper.
- **No `utils.rs`, `helpers.rs`, or `common.rs`.** A helper belongs to
  the page or state slice that owns it. A named module (e.g.
  `validation.rs` next to a form page or its state) is created only
  when the helper is reused inside that feature — and a helper used
  by two features is promoted deliberately (§6), not hidden in a dump file.
- **Route paths do not mirror the folder tree one-to-one.** Folders
  group by page/feature; `routes.rs` owns the URL patterns and their
  order. A folder named `users/` does not imply a `/users` route exists.

## 3. The three layers

### 3.1 `pages/` — one screen per file, composed once

- One file per page (one route pattern, or one screen with no route),
  exposing one page function `fn(...) -> View`, named after the file
  (`users.rs` → `user_page(...)` or the feature's page function).
- A page **composes**: it takes explicitly passed handles (store
  clones, router, route `Params`) and builds its `View` from
  `lumen-material` components, app `components/`, and signal bindings.
  It does not look up globals, construct a `Router`, parse the URL,
  or assemble CSS.
- A page owns only **page-local, ephemeral state** (a draft text, a
  local toggle) — and only when that state is created once, when the
  root/page view is built, with its handles kept by the owner. State
  must never be created inside a component/page body that is invoked
  repeatedly: each invocation would create a new, never-cleaned-up
  computation (see the pitfalls in `docs/signals.md`). Cross-page or
  long-lived state belongs in `state/`, passed in.
- Live values are bound as signals (a `Signal<String>` child becomes
  the one dynamic text node; a bound attribute likewise). Formatting
  `signal.get()` into a string while building the view is a one-time
  snapshot, not a binding — derived text is prepared in `state/`
  (a `Computed`, mirrored to a signal where the view needs one).
- Event handlers in a page are closures over cloned signal/store
  handles that call **state actions**; the page does not scatter raw
  `set`/`update` calls across markup for shared state.
- A page may contain private helper components used only by that page.
  They stay in the page file (or `pages/<page>/…`) until a second page
  needs them (§6).

### 3.2 `components/` — reusable, app-specific, presentational

- A component is a plain function `fn(...) -> View` in its own file,
  named with the singular noun it renders (`todo_item.rs` →
  `todo_item(...)`), mirroring `lumen-material` naming.
- Components are **presentational**: props are explicit plain values,
  `Signal<String>` clones to bind, and handler closures
  (`on_click`-style) supplied by the calling page. A component does
  not know the route table, does not navigate, does not mutate a
  store directly, and does not create signals/effects/computeds.
  Navigation or store work arrives as a closure from the page.
- Generic Material 3 widgets (`button`, `card`, `app_bar`, `chip`,
  `text_field`, …) are **never re-implemented or forked** in an app.
  App components wrap or compose them (an app-specific header, a list
  row for a domain type) and emit the semantic `md-*` classes that
  `MATERIAL_CSS` styles. No hex colours, no palette code, and no CSS
  strings inside components.
- Promotion, not anticipation: a widget starts private to its page;
  when a second page (or the shell) uses it, it moves to
  `components/` unchanged. A widget needed by several apps is a
  candidate for `lumen-material` or a new shared crate (§6), not a copy.

### 3.3 `state/` — one signal per slice, actions as the only writers

Following `examples/store.rs`:

- The global store is a small struct holding **one `Signal<AppState>`**
  where `AppState` is a plain `Clone + PartialEq` data struct.
  Actions are methods on the store (`increment`, `toggle_dark`, …)
  and are the **only** place that mutates that signal
  (`state.update(...)`). Pages and components call actions; they do
  not call `set` on the shared state.
- Derived values are `Computed`s created once inside the store
  constructor and kept in the store struct (`Rc<Computed<T>>` clones
  are cheap). Formatting/derivation lives here, not in component bodies.
- Where the view needs a bound `Signal<String>` and the source is a
  `Computed`, the mirror-effect pattern from the demo/store sketch is
  used, owned by the root that owns the store — kept in a named
  variable/struct field for the intended lifetime, never dropped
  accidentally (`let _ = Effect::new(...)` disposes immediately).
- Unrelated slices get their own file and type (`session.rs`,
  `settings.rs`) with the same one-signal-plus-actions shape, rather
  than one ever-growing `store.rs`. Cross-slice composition happens
  in `app.rs`, not by slices reaching into each other.
- The router is state too: `Router` (or `MemoryHistory` for tests/SSR)
  is created once in `app.rs` and passed/cloned explicitly. Pages
  receive resolved `Params`; they do not re-read or re-parse the path.
  One logical action touching several signals wraps its writes in
  `batch(...)` inside the action, so observers see one consistent change.
- Page-local ephemeral state (§3.1) is the deliberate exception to
  "everything in `state/`" — but it must be named and owned as such,
  and it is promoted into a state slice the moment another page,
  the shell, or a later navigation needs it.

## 4. Root, routes, theme, and entries

- **`app.rs` is the composition root.** It creates the store, router,
  computeds, and mirror effects **exactly once**, dispatches through
  `routes.rs`, wraps the result in the shell (`app_bar` + `el("main")`
  via `fragment([...])`, as in the demo), and returns the `View`
  (plus the root handle if tests or entries need the store).
  Long-lived `Effect`/`Mount` handles are owned by a root
  variable/struct for the page's lifetime; the demo's deliberate
  `std::mem::forget(...)` is a scaffold shortcut for genuine
  root-lifetime handles, not the default pattern for new code.
- **`routes.rs` owns the route table.** Patterns are listed with
  concrete routes before parameterised ones, because `resolve`
  returns the **first** match (`/users/:id` listed before
  `/users/new` would swallow it). Dispatch maps pattern → page
  function; no match renders the 404 page. Pages never see the table.
- **`theme.rs` is the only place CSS is assembled**: the palette for
  the active scheme (`Palette::for_scheme(..).to_css_vars(":root")`,
  Material 3 seed `#4F5BD5` by default) concatenated with
  `MATERIAL_CSS`, exactly as the demo's `main.rs` does today.
  Switching scheme recolours via CSS variables; component and page
  code is untouched. A dark-mode toggle changes the scheme/class at
  this level (cf. `examples/theme-toggle.rs`), never per component.
- **`lib.rs` (wasm entry)** declares the modules, re-exports the
  intentional public surface, and — under `cfg(target_arch = "wasm32")`
  only — starts the app: build the shared root view, find `#app`,
  `mount` it, and keep the `Mount` handle alive in the start scope.
- **`main.rs` (native/SSR entry)** builds the **same** root view from
  `app.rs`, wraps `render_to_string(&view)` in the HTML document with
  the CSS from `theme.rs`, and prints it. No markup, state, or routing
  logic lives in either entry; the demo's current duplication between
  its two entries is the scaffold anti-pattern this removes.
- **Imports** in app code use the facade: `lumen::{signal, el, View, …}`,
  `lumen::material::{button, Palette, …}`, `lumen::router::{Router, …}`.
  The `Mount` type is not reachable through the facade today, so the
  wasm entry keeps the handle unnameable in a root binding rather
  than importing `lumen-web` directly.

Dependency direction (no cycles):

```text
lib.rs / main.rs  ->  app.rs  ->  routes.rs  ->  pages/  ->  components/
                                  |               |            |
                                  +-> state/ -----+            +-> lumen::material / lumen::view
                                  +-> theme.rs (entries only)
state/ -> lumen-core + plain types only        (never View, pages, or DOM)
components/ -> lumen-material / lumen facade   (never routes, never a store)
```

## 5. Module and naming rules

- **One topic per file; namespace roots hold no logic.**
  `pages.rs`, `components.rs`, `state.rs`, and `lib.rs` contain only
  module declarations and (at the crate root) a narrow set of
  re-exports — the same shape as `lumen-material`'s `lib.rs`.
  A namespace root is `<folder>.rs` beside the folder; `mod.rs`
  files are not used.
- **Names**: files and functions `snake_case`, types `PascalCase`,
  constants `SCREAMING_SNAKE`; identifiers in English. Component
  functions are singular nouns; page functions read as pages
  (`home_page`, `user_detail_page`). Parameters that carry signals
  keep the domain word, handlers are `on_<event>`.
- **Visibility is private by default.** Modules are `pub(crate)` or
  private; `lib.rs` re-exports only what entries/tests intentionally
  consume (typically the root builder and the store type). Internal
  page/component helpers are never re-exported.
- **Wiring is a separate step.** Creating a new module file does not
  by itself declare it; the `mod` declaration in the nearest namespace
  root lands in the explicit integration step for that feature
  (`AGENTS.md` parallel rules). Unwired files must not be presented
  as part of the app.
- **Tests** live in the app crate's `tests/<name>.rs`, named by
  behaviour (`routing.rs`, `store_actions.rs`, `pages_render.rs`),
  and exercise the public root: store actions without a DOM,
  `render_to_string` output per page/component, route dispatch.
  Cargo discovers them automatically — no `lib.rs` edit needed.
  Private unit tests next to pure helpers are acceptable only for
  logic not reachable through that public surface.
- **Comments are short; no emojis in code** (`AGENTS.md`). Module
  doc comments state the file's single responsibility and what it
  must not do (mirroring the foundation crates' headers).

## 6. Growth: when to split, promote, or extract

- **Start small.** A one-page app may be a single `app.rs` plus
  `pages.rs`/`state.rs` files. The folders appear when a second file
  in that layer does. The single-file sketches in `examples/*.rs`
  are the extreme of this — fine for a sketch, not a layout: when a
  sketch gains a second page, extract along the seams above
  (state actions out of the markup, page composition out of `main`).
- **Page grows sub-components** → private helpers move to
  `pages/<page>.rs` siblings (`pages/users/detail.rs`,
  `pages/users/row.rs`); the page function stays the entry point.
- **Component gains a second user** → promote from the page to
  `components/`. **Gains a third app as a user** → propose it for
  `lumen-material` (or a shared app crate) instead of copying it.
- **State slice gains unrelated fields/actions** → split a new slice
  file in `state/`; keep `store.rs` for genuinely global state only.
- **A new crate is created only** for reuse across apps, an
  independent test/compile boundary, or platform-gated code that must
  not leak into other targets — mirroring why the framework itself is
  split into `lumen-core`/`lumen-view`/`lumen-web`/`lumen-router`/
  `lumen-material`. Splitting one app into `app-core`/`app-ui` style
  crates up front is premature: folders and modules inside the single
  app crate are the boundary until reuse proves otherwise.
- **A second app** starts as its own `examples/<app>/` (or `apps/<app>/`)
  crate copying the demo's `Cargo.toml` shape — shared code is
  extracted from the first app at that moment, not anticipated.

## 7. Anti-patterns

- A god `app.rs` (or `main.rs`/`lib.rs`) containing markup, raw signal
  writes, route parsing, and CSS assembly all at once.
- Creating `signal`/`Effect`/`Computed` inside a component or page
  body that runs per build, or dropping an `Effect` handle that was
  meant to stay alive.
- Reading `signal.get()` while building a view and expecting a live
  binding; the snapshot never updates.
- Raw `set`/`update` on shared state scattered through pages and
  components instead of one action in `state/`; several writes for
  one action without `batch(...)`.
- Components that navigate, read a global store, or fork a Material
  component instead of composing `lumen-material`.
- Concrete/parameterised route order mistakes, pages parsing URLs,
  or the route table living inside a page.
- Hex colours or palette math outside `theme.rs`/`lumen-material`;
  per-component CSS strings.
- Duplicating the view between the native and wasm entries.
- `utils.rs`/`helpers.rs` dumping grounds, empty pre-created folders,
  nesting deeper than §2 allows.

## 8. Checklist for a new page

1. **State first, if shared**: slice/action in `state/` (§3.3), derived
   values as `Computed` in the store constructor.
2. **Page**: one file in `pages/`, page function receiving handles and
   `Params`, composing material + `components/` + bindings (§3.1).
3. **Components**: private helpers in the page file; promote to
   `components/` only on a second use (§3.2, §6).
4. **Route**: add the pattern in `routes.rs` (concrete before
   parameterised) and its dispatch branch, including the 404 fallthrough.
5. **Wire**: declarations in the namespace root as the explicit
   integration step; keep both entries calling the one root in `app.rs`.
6. **Tests**: behaviour-named files under `tests/`; run
   `cargo test -p lumen-<app>` and report the result.
