# SEO: title/meta handling for SSR + SPA navigation

Status: **design only, nothing implemented.** Priorities follow
`AGENTS.md`: **Performance > Readability > Design**. Existing public API
(`signal`, `Effect`, `el`, `render_to_string`, `Router::new`, `navigate`,
`mount`, ...) is not renamed or removed by this design; everything here is
additive. One file per implementation ticket (§11); tests live in
`crates/<crate>/tests/<name>.rs` (`AGENTS.md` rule 2).

## 1. Current state

| Piece | Where | Behaviour today |
|---|---|---|
| Demo document shell | `examples/demo/src/main.rs:45-48` | Caller assembles `<!DOCTYPE html><html lang="de"><head><meta charset="utf-8"><style>…</style></head><body><div id="app">…` by hand. **No `<title>` at all**, no `description`, `viewport`, `canonical`, OpenGraph, or `robots` meta. The only head element is `charset`. |
| `render_to_string` | `crates/lumen-view/src/lib.rs:193-235` | Walks a body `View` into a string. No document shell, no head concept, no title handling. `<meta>` is a void tag (`VOID`, lines 188-191), so `el("meta")…` *can* be built — but only as a body node (see §2.3). |
| `View` tree | `crates/lumen-view/src/lib.rs:49-67` | `Element { tag, attrs, children, on_click }`, `Text`, `Dynamic(Signal<String>)`, `Fragment`, `Empty`. There is no head variant and no place for one to hoist to. |
| WASM renderer | `crates/lumen-web/src/lib.rs:24-32,45-99` | `mount` only ever *creates* nodes inside a container (`create_element`/`append_child`). It never touches `document.head` or `document.title`. Native `mount` (lines 34-42) renders to string and discards it. |
| Router | `crates/lumen-router/src/lib.rs:71-102` | `Router { routes, current: Signal<String> }`; patterns only, no per-route metadata. `navigate` is one unconditional `current.set(...)`. `resolve` returns first match + `Params` (lines 87-91). On native targets `current` seeds to `"/"` regardless of the request path (lines 132-135). |
| Browser history | `crates/lumen-router/src/lib.rs:140-164` | `navigate_browser` pushes state, then sets the signal. `on_popstate` reads `location.pathname` only (query dropped) and calls `navigate`. |
| Signals | `crates/lumen-core/src/lib.rs:121-124,154-179,200-205` | `Signal::set` always notifies (no equality check). `Computed<T: PartialEq>` caches and notifies readers only when the derived value actually changes. `Effect::new` runs its body once immediately. |
| Document shell ownership | `docs/ssr-streaming.md` §4 (`docs/ssr-streaming.md:162-181`) | The renderer owns no doctype/head/container; the caller assembles the shell around the tree — and under streaming, the shell flushes at F0 before the body is walked. |
| Facade | `crates/lumen/src/lib.rs:15-21` | Pure re-exports. No glue logic lives there today. |

Consequences the design must fix, not inherit:

1. **SSR pages have no title.** Anything indexing, bookmarking, tabbing, or
   sharing the demo page today gets an empty/URL-derived title and no
   description. `document.title` is never set on the client either, so SPA
   navigation changes the URL while the tab/history title stays stale.
2. **`el("title")` in a `View` is not a workaround.** The parser relocates
   or drops `<title>`/`<meta>` that appear in body content, `lumen-web`'s
   `build()` would create them inside `#app` (wrong subtree, invisible to
   crawlers, and re-created on every mount), and the hydration walker
   (`docs/hydration.md` §4) adopts only the `#app` subtree. Head content
   needs an owner outside the body tree.
3. **There is no single source of truth to derive a title from.** Route
   patterns carry no metadata, and the shell (server) and `document.title`
   (client) are two independent places that would drift apart if each app
   hand-rolled them.
4. **Streaming imposes a deadline.** Under `docs/ssr-streaming.md`, the
   shell (including `<head>`) is flushed at F0 before the body tree is
   walked. Any title discovered by walking the body arrives too late to
   be in the first bytes. Head data must be resolvable *synchronously,
   before the first flush*, from route state alone.

## 2. Goal, non-goals, and what SPA updates can/cannot do for SEO

### 2.1 Goal

One route-derived `HeadData` value is the single source of truth. The same
resolution function runs on the server (into the SSR shell, before the
first flush) and on the client (into `document.title` + managed `<meta>`/
`<link>` tags), so direct loads and SPA navigations agree byte-for-byte on
title/description/canonical. Client updates follow the existing signal
model: one root-owned `Effect` per head application, O(changed fields)
DOM writes, zero body re-render.

### 2.2 SEO honesty (scope the claim correctly)

- **SSR head is what crawlers and link scrapers index.** Social scrapers
  fetch the initial HTML and do not run JS or follow SPA navigation;
  updating `og:` tags during SPA navigation helps nothing there. The
  server must serve the correct SSR shell for every indexable URL on
  direct request — a server-routing requirement this design cannot enforce
  (framework ships no server; see `docs/ssr-streaming.md` §4).
- **SPA-side updates are for correctness, not indexing.** They keep tab
  titles, history/bookmarks, screen-reader page announcements, and
  JS-rendering crawlers consistent with the committed URL. `pushState`
  URLs are indexable only insofar as the server answers a direct fetch
  with the matching SSR page.
- **Out of scope (server/app-owned, listed in §12):** `robots.txt`,
  sitemaps, HTTP status/`Link: rel=canonical` headers, structured data
  (JSON-LD), `hreflang`, pagination `rel=prev/next`, description
  generation/length linting. The framework emits the tags it is given; it
  does not invent copy.

### 2.3 Non-goals (v1)

- No head nodes/components inside `View` (no collector walk, no new
  variant — §9). Putting `el("title")`/`el("meta")` in a body view remains
  unsupported by contract, documented on the new API.
- No async/data-derived titles in v1 (a page whose title needs fetched
  data). A seam is specified in §7.4, deliberately not built.
- No per-route `<html lang>`, viewport, or charset variation — shell
  constants, caller-owned (§3.1).
- No `document.head` scraping/reconciliation of arbitrary host-page tags
  beyond the managed set (§6.2).

## 3. Principles (fitting the signal model)

1. **Head is plain data, skeleton outside the tree.** `HeadData` is an
   owned, `PartialEq` struct of `String`/`Option<String>` — no signals
   inside, no `Rc`, no DOM types. It can be built identically on native
   and wasm32, compared for equality, and rendered by string walking.
2. **One `Computed<HeadData>` + one `Effect` at the root.** The computed
   derives head from `Router.current` (+ a page-override signal, §7.4).
   Because `Computed` notifies only on change
   (`crates/lumen-core/src/lib.rs:164-166`), a committed navigation whose
   head is unchanged (e.g. `/users/1` → `/users/2` under a generic title)
   costs **zero** DOM writes. Registration happens once where the router
   is constructed — never inside a component body (the lifetime rule of
   `docs/signals.md` Pitfalls 1–2).
3. **Only committed navigation updates the head.** The effect subscribes
   to the computed, which subscribes to `current` — the committed
   location. Attempts, intermediate redirects, and blocked navigations
   never reach it (§7.2). Best-effort mirror: `document.title` may lag a
   committed navigation by one synchronous effect run, never diverge.
4. **SSR resolves before anything renders.** The server resolves head
   from the request path *before* building the view or flushing F0
   (§5). This is what makes the streaming constraint (§1.4) satisfiable
   with zero extra machinery: route head is synchronous by construction.
5. **Shell constants stay the caller's.** `charset`, `viewport`, `<style>`
   (CSS delivery per `docs/css-delivery.md`), scripts, and analytics tags
   live in the caller's shell template exactly as today and are
   *unmanaged*: client head application never creates, moves, or deletes
   them (§6.2). This design adds one interpolation point (`render_head`)
   to the existing assembly, nothing more.

### 3.1 What is a shell constant vs per-route head

| Concern | Owner | Why |
|---|---|---|
| `<meta charset>`, `<meta viewport>`, `<style>`, scripts | Caller shell (unchanged) | Identical on every route; charset must sit in the first 1024 bytes |
| `<html lang>` | Caller shell | Per-locale routing is an i18n design of its own (§12) |
| `<title>`, `description`, `canonical`, `robots`, `og:*` | `HeadData` (per route) | Varies by route/query; the SEO payload |
| HTTP status, `robots.txt`, sitemap | Server (outside framework) | Not markup; no server crate exists in the tree |

## 4. `HeadData`: the data model (sketch, not implemented)

```rust
// crates/lumen-view — plain data, alongside render_to_string
pub struct HeadData {
    pub title: String,                          // required after fallback (§4.1)
    pub description: Option<String>,
    pub canonical: Option<String>,              // emitted verbatim, escaped
    pub robots: Option<String>,                 // e.g. "noindex, follow"
    pub og_title: Option<String>,               // default: derives from title
    pub og_description: Option<String>,         // default: derives from description
    pub og_type: Option<String>,                // default: "website"
    pub og_url: Option<String>,                 // default: derives from canonical
    pub og_image: Option<String>,
}
```

A public struct with public fields, following `Element`/`Route` house
style — no builder in v1 (nine fields is below the pain threshold, and a
builder would be new API surface to keep stable; revisit only if a second
field group lands). `#[non_exhaustive]` is *not* proposed: this is the
framework's own crate, and exhaustive construction at app call sites is
the readable shape (cf. `Params`).

### 4.1 Fallback and derivation rules (applied once, at resolution)

Resolution (§5) produces the final `HeadData`; rendering does no further
policy. Rules, in order:

1. **Title fallback:** route title → app-supplied default title (the
   registry's `default_head`, §5) → `String::new()`. An empty final title
   emits **no** `<title>` element rather than `<title></title>` (invalid,
   and a test failure should be loud — §10 pins it). Apps are expected to
   always supply a default site title; the type cannot enforce it because
   `title` must stay a plain field for the `Computed` equality gate.
2. **OG derivation:** unset `og_title` ← `title`; unset `og_description` ←
   `description` (omitted if that is `None`); unset `og_url` ←
   `canonical` (omitted if `None` — the framework never fabricates an
   origin); unset `og_type` ← `"website"`. Explicit values always win;
   derivation fills gaps at resolution time so SSR string and client DOM
   contain identical tags, and `PartialEq` compares final values.
3. **Omission:** every `None` field emits nothing. `robots: None` means
   "emit no robots meta" (indexing defaults apply) — it does **not** emit
   `index, follow`.

### 4.2 Emission (SSR string) rules

`render_head(&HeadData) -> String` in `lumen-view`, next to
`render_to_string`, reusing the existing `escape_html`
(`crates/lumen-view/src/lib.rs:174-185`):

```
<title>…</title>                                   (always first)
<meta name="description" content="…">
<meta name="robots" content="…">
<link rel="canonical" href="…">
<meta property="og:title" content="…">
<meta property="og:description" content="…">
<meta property="og:type" content="…">
<meta property="og:url" content="…">
<meta property="og:image" content="…">
```

- **Order is fixed** as above (title first: it is the highest-value tag
  and must land early for scrapers that read a bounded prefix). Exactly
  one `<title>` by construction — the struct has one title field, so
  duplicates are unrepresentable.
- **Escaping:** title text and all attribute values pass through the same
  `escape_html` as body rendering. A title containing `</title><script>`
  renders inert; a description containing `"` renders `&quot;`. Tests pin
  both (§10). No raw-HTML variant exists.
- **`meta`/`link` are void** (`VOID` list already contains `meta`;
  `link` is in the same list, `crates/lumen-view/src/lib.rs:188-191`) —
  no closing tags, matching body rendering.
- **Canonical is verbatim.** The framework does not normalize trailing
  slashes, strip query strings, or absolutize relative URLs — those are
  server-convention decisions (§12). It guarantees only presence/absence
  and escaping.

## 5. Route → head resolution

### 5.1 The registry is app-root code (no new crate dependency)

`Router::new(&[&str])` carries patterns only and stays untouched
(`AGENTS.md` rule 7). The route→head mapping is a small
`Vec<(String, Rc<dyn Fn(&Params, &Params) -> HeadData + 'static>)>` —
pattern string, params, query — owned by the app root next to the
`Router`, mirroring the erased-callback house style (`on_click` in
`lumen-view`) and the guard-registry shape in `docs/nav-guards.md` §3.
Lookup is by the pattern `Router::resolve` returns (string equality),
so first-match ordering semantics are inherited, not re-decided
(`crates/lumen-router/src/lib.rs:87-91`).

Why app-root and not inside `lumen-router`: the router crate depends only
on `lumen-core` (`crates/lumen-router/Cargo.toml:8-9`) and adding a
`lumen-view` dependency to hold `HeadData` pollutes a deliberately tiny
crate for every router-only consumer. Why not the facade: `crates/lumen`
is re-export-only today (`crates/lumen/src/lib.rs:15-21`); the wiring is
~15 lines the root already writes for router + mount, and promoting it
can wait for a second consumer (§12, D3).

### 5.2 Resolution (sketch)

```rust
// app root (server main.rs and client lib.rs run the SAME app() fn)
let head: Computed<HeadData> = Computed::new({
    let router = router.clone();
    let registry = registry.clone();
    move || resolve_head(&router, &registry)   // reads router.current tracked
});
```

`resolve_head` per run: snapshot `current` via tracked `get()` (inside
the `Computed` the read subscribes correctly); `resolve(path)` →
`(pattern, params)`; query via existing `parse_query`; registry hit →
`fn(params, query)`; miss (unmatched path or unregistered pattern) →
registry default. Title templating (`"{page} · {site}"`) is the app's
function — the framework applies **no** template of its own, so the same
string serves SSR and client with no double-application risk.

### 5.3 SSR sequence

```
request path P
  server: router seeded with P (see caveat) ─┐
  app(): router, registry, head Computed     │
  resolve_head(P) -> HeadData                ┘  (before any rendering)
  build View (same app fn; params from P)
  shell: <!DOCTYPE html><html lang="…"><head>
           <meta charset="utf-8">            (first 1024 bytes)
           <meta name="viewport" …>          (shell constant)
           {render_head(&head)}              (this design)
           <style>…</style>                  (css-delivery.md)
         </head><body><div id="app">{render_to_string(&view)}</div>…
  [streaming: shell flush F0 may follow immediately — head already final]
```

**Seeding caveat (load-bearing):** on native targets `Router::new`
seeds `current` to `"/"` (`crates/lumen-router/src/lib.rs:132-135`), so a
server that forgets to navigate to the request path renders the home
head *and* home body for every URL — silently consistent, silently
wrong. The recipe must set the path before `app()` builds views or
resolves head. Whether `Router` gains a `with_current(path)` constructor
is an implementation-ticket decision (additive, so rule-7-safe); the
design requires only that the documented server recipe does it before
first resolution. The client needs no equivalent: wasm32 seeds from
`location.pathname` (lines 125-130).

## 6. Client application (`lumen-web`)

### 6.1 Shape

`apply_head` in `lumen-web` (wasm32), paired with a native stub returning
the SSR string path — mirroring `mount`'s dual signature
(`crates/lumen-web/src/lib.rs:23-42`) so the facade re-export stays
unconditional:

```rust
// sketch: returns a handle the root keeps alive next to Mount
pub fn mount_head(head: &Computed<HeadData>, doc: &Document) -> HeadMount;
```

`HeadMount` owns the one `Effect` and the adopted/created managed nodes.
Dropping it disposes the effect (same contract as `Mount`); the tags it
created stay in `<head>` (same as `mount` never removes nodes —
`docs/hydration.md` §7). It is registered at the root alongside `mount`,
**never inside the body `View`**, so a hydration fallback that remounts
the body (`docs/hydration.md` §8) cannot double-register it.

### 6.2 Managed-set reconciliation (adopt, update, create, remove)

Managed keys and their identity attributes:

| Key | Selector identity | SSR tag | Client write |
|---|---|---|---|
| title | the singleton `<title>` (`document.title`) | `<title>text</title>` | `set_title` / text content |
| description | `meta[name="description"]` | `content` | `set_attribute("content", …)` |
| robots | `meta[name="robots"]` | `content` | same |
| canonical | `link[rel="canonical"]` | `href` | same |
| og:* (5) | `meta[property="og:…"]` | `content` | same |

Rules:

- **Adopt before creating.** On first run, each managed key looks up an
  existing node (by the identity above); if found, the handle is kept
  and its value compared. This is what makes SSR→SPA continuous: the
  tags the server emitted become the very nodes the effect updates — no
  duplicates, no flash. Only a missing key is created (and marked
  `data-lumen-head="<key>"` so later runs distinguish framework-owned
  tags from a host page's own same-key tags if adoption was skipped).
- **Unmanaged tags are untouchable.** Charset, viewport, `<style>`,
  scripts, and any tag whose key is not in the table are never read for
  writing, moved, or removed — even if the app's `HeadData` has opinions
  about them. (A host page that ships its own static
  `meta[name=description]`: adopted per above; if the app never supplies
  a description, the adopted tag is *removed* on first run because the
  resolved value is `None` — see next rule. Hosts that want a permanent
  static description simply put it in their default head.)
- **Per-field diff, in place.** On each effect run, compare new vs
  previously applied value per field: equal → no DOM write; changed →
  `set_attribute`/title write on the *same* node (node identity
  preserved, matching `build()`'s one-effect-per-binding discipline);
  `Some→None` → remove the managed node; `None→Some` → create (marked)
  and insert. Insertion point: append to `<head>` — order within head is
  not observable to crawlers after first parse, and tracking a canonical
  position would cost more than it buys.
- **First run over SSR is a no-op when equal.** `Effect::new` runs
  immediately (core line 203). Adoption compares values before writing:
  if the SSR tag already carries the resolved value, the first run writes
  nothing (the hydration design's first-run-flag precedent,
  `docs/hydration.md` §4). If client resolution disagrees with SSR (state
  divergence between the two processes, `docs/hydration.md` §6), the
  client value wins with one write per differing field — the correct
  degradation, visible in the tab title immediately.
- **No per-run queries.** Handles are cached in `HeadMount` after first
  adoption; steady-state cost is one `get()` clone of `HeadData` per
  committed navigation plus writes for changed fields only. Navigation-
  timescale work; no perf-budget concern (§8).

### 6.3 web-sys surface

`lumen-web` already depends on `web-sys` (features `Document, Element,
Node, Text`, `crates/lumen-web/Cargo.toml:16`).
`document.title`, `document.head()`, `create_element`, `set_attribute`,
`query_selector` coverage must be audited by the implementation ticket
(the `docs/hydration.md` §4 / roadmap #48 precedent); no new dependency
is expected. `document.title = …` sets text safely — never `inner_html`.

## 7. Navigation lifecycle

### 7.1 Committed transitions (the only ones that exist today)

| Event | Path | Head effect |
|---|---|---|
| Initial load (client) | `mount_head` first run | Adopt SSR tags; zero writes if equal (§6.2) |
| `navigate_browser` (`crates/lumen-router/src/lib.rs:143-150`) | pushState, then `current.set(final)` | One computed re-eval; effect writes changed fields once |
| `on_popstate` (lines 152-163) | `navigate(pathname)` | Same — head follows Back/Forward automatically, query-only caveat below |
| Memory `navigate` (tests/SSR/embed) | `current.set` | Same; native stub is a no-op beyond `render_head` for tests |

Note `on_popstate` reads `pathname` only (line 156): a Back to
`/search?q=x` resolves head for `/search` with an *empty* query until
something re-reads `location.search`. Inherited router limitation,
recorded in `docs/nav-guards.md` §5.2 — this design inherits it
unchanged; fixing it belongs to the router ticket, not this one.

### 7.2 Blocked / redirect navigations (when guards land)

`docs/nav-guards.md` is design-only today; its pipeline commits exactly
once, at the final target, and performs no `set` at all on block/loop.
Head handling needs nothing guard-aware: no commit → no computed
re-eval → no effect run → title/meta untouched, which is precisely the
desired semantics (the user never left the page the title describes).
Redirect intermediates never become `current`, so the head jumps
`from → final` in one transition, never painting a login page's title
en route. If guards never land, this section is vacuous and the rest of
the design stands.

### 7.3 Same-path and query-only navigations

Direct `navigate(from)` still notifies (no equality check in
`Signal::set`); the `Computed` gate absorbs it: identical `HeadData` →
no downstream notification → zero DOM writes. Query-only changes that
*do* affect head (a search page titling itself by `?q=`) flow through
the same single commit. No special-casing anywhere.

### 7.4 Async/dynamic page titles — seam only (phase 2)

A page whose title depends on fetched data (article slug → headline)
cannot be served by §5's synchronous route function. The seam: an
app-owned `Signal<Option<HeadOverride>>` where the override carries the
committed path it was minted for:

```rust
struct HeadOverride { for_path: String, title: String /* …partial fields… */ }
```

Effective head = override fields winning over route head **iff**
`override.for_path == current`; a path change makes the override stale
and it is ignored (no clearing race, no watcher needed). The page sets
it once data arrives; navigation away discards it by construction.
Explicitly deferred from v1: the partial-merge type, SSR behavior for
streamed boundaries (§1.4 — a late title can only ever be a client-side
`document.title` write, invisible to the first-byte crawler), and any
debounce/suppression policy. v1's contract: route-synchronous titles
only; document the limitation where `mount_head` is documented.

## 8. Performance

- **SSR:** one `resolve` (linear pattern scan the router already treats
  as cheap, `crates/lumen-router/src/lib.rs:1-3`) + O(fields) string
  appends with the existing escaping. No body-tree walk for head data —
  the rejected in-tree-collector alternative (§9) would pay O(N) per
  render *and* still miss the F0 deadline. Adds ≤ ~200 bytes/page to SSR
  output (title + a few metas), inside any sane cap; the F0 flush point
  is unchanged.
- **Client:** per committed navigation: one `Computed` re-eval
  (`resolve` + registry closure + `HeadData` clone) + one effect run +
  writes for changed fields. Unchanged-head navigations: the clone and
  a `PartialEq` compare, zero DOM writes. No subscriptions are created
  per navigation; the single effect lives in `HeadMount` like `Mount`'s
  flat `Vec<Effect>`.
- **Allocations:** `HeadData` clones its strings on each `get()` (the
  existing `Signal<T: Clone>` cost model). At navigation timescale this
  is noise; it must never be wired to a per-keystroke path — §7.4's
  override is set once per data arrival, not per render.

## 9. Alternatives considered

- **In-tree `<Title>`/`<Meta>` components (collector walk).** Rejected
  for v1: requires either a new `View` variant both renderers must learn
  (breaks the zero-change SSR story, `docs/ssr-streaming.md` §5.1's
  warning applies) or `el("title")` nodes that the parser and `build()`
  mishandle (§1.2). Worse, discovery-by-walk cannot satisfy the F0
  streaming deadline (§1.4), needs precedence rules for duplicates at
  arbitrary nesting depths, and re-runs per SPA mount. Colocation is
  genuinely nicer for page authors; revisit only behind a
  route-head-compatible collector if a streaming-head design ever
  lands (§12).
- **`View::Head` variant.** Same costs, plus a breaking exhaustive-match
  change for downstream `View` matchers (`docs/hydration.md` §10). The
  plain-data struct achieves the same rendering without touching the
  tree.
- **Imperative `set_title(...)` calls** (in navigate handlers / page
  setup). Rejected: scattered, silently forgotten on `popstate`, no SSR
  parity (server shell hand-built separately — the §1.1 drift returns),
  and no equality gating (every call writes).
- **Arbitrary meta list `Vec<(String,String)>`.** Rejected for v1:
  typo keys and duplicate `description`s become representable, the
  client managed-set (§6.2) loses its closed identity table, and OG
  derivation (§4.1) has no typed fields to derive into. A typed struct
  plus a future `extra` field (D2) keeps the door open without paying
  the validation cost now.
- **Shell-only, forever (status quo).** Rejected: §1.1/§1.3 are the
  problem statement. The caller's shell stays the assembler; this design
  only gives it a `render_head` interpolation and the client a matching
  applier.

## 10. Acceptance tests (for the implementation tickets)

Native (no browser needed; `crates/lumen-view/tests/head.rs`,
`crates/lumen-web/tests/` native parts):

- `render_head`: exact-string snapshots for a full `HeadData`; `None`
  fields omitted; exactly one `<title>`; empty title → no `<title>`
  element; OG derivation (unset `og_title` ← title, unset `og_url` ←
  canonical, explicit wins, derived-from-`None` omitted).
- Escaping: title `</title><script>alert(1)</script>` inert; description
  with `&`, `"`, `'` escaped; canonical with `&` → `&amp;`.
- Fallback chain: route head missing a field → default fills it; both
  missing → omission per §4.1.
- `Computed` gate (native, via a counting probe effect): navigation that
  changes only a param under a generic title re-runs the head computed
  but **not** the apply effect; navigation that changes the title runs
  it exactly once; same-path `navigate` runs it zero times.
- Parity: the demo-shaped shell with `render_head` interpolated contains
  charset within the first bytes and exactly one title (string asserts
  on `cargo run -p lumen-demo` output shape, per `docs/css-delivery.md`
  §3's extraction precedent).

Browser (requires the harness ticket from `docs/hydration.md` §11 H0 —
no `wasm-bindgen-test` exists in the tree yet; native tests above must
not be mistaken for coverage of the DOM half):

- Adopt-then-update: SSR page with managed tags → `mount_head` → node
  identities and counts unchanged (one `meta[name=description]`, no
  duplicates created); tag values byte-identical to SSR when resolution
  agrees (first run writes nothing — mutation observer).
- Transitions: `Some→None` removes the managed node only; `None→Some`
  creates exactly one marked node; changed description rewrites the
  *same* node's `content`; title setter reflects new text.
- Unmanaged safety: charset/viewport/`<style>` nodes are the same DOM
  nodes before and after application and after navigations.
- Navigation: pushState navigation and `popstate` (Back) each update
  title/meta once; a blocked navigation (if `docs/nav-guards.md` lands)
  leaves title and URL untouched.
- Mismatch: client resolution disagreeing with SSR title → exactly one
  write, client value wins, no duplicate tags.

## 11. Implementation tickets (one file per ticket, per `AGENTS.md`)

| # | File | Change |
|---|---|---|
| S1 | `crates/lumen-view/src/lib.rs` | `HeadData` (§4) + `render_head` reusing `escape_html`; derivation/fallback per §4.1. `render_to_string` output byte-identical. |
| S2 | `crates/lumen-view/tests/head.rs` | §10 native render/escape/fallback cases. |
| S3 | `crates/lumen-web/src/lib.rs` | `HeadMount` + `mount_head` (wasm32 adoption/reconciliation per §6.2, native stub per §6.1); web-sys feature audit recorded in the ticket. |
| S4 | `crates/lumen/src/lib.rs` | Re-export `HeadData`, `render_head`, `mount_head` (facade pattern, lines 15-21). |
| S5 | `examples/demo/src/main.rs` + `examples/demo/src/lib.rs` | Wire the §5 recipe: registry + default site title, `render_head` in the shell, `mount_head` at the WASM root. Demo gains a real `<title>` — the §1.1 gap closed in the example that exhibits it. (Two demo files = two tickets if the one-file rule is applied strictly.) |
| S6 | `crates/lumen-web/tests/head.rs` | §10 browser cases, gated on the hydration H0 harness landing first. |

Each ticket runs its crate's tests (`cargo test -p lumen-view` /
`-p lumen-web`) before reporting, per `AGENTS.md` rule 4; wasm32-only
paths additionally get `cargo check --target wasm32-unknown-unknown`
where the target is installed, honestly reported otherwise.

## 12. Open decisions and deferred work

| # | Decision | Lean |
|---|---|---|
| D1 | `Router::with_current(path)` constructor vs documenting `navigate(request_path)` in the server recipe (§5.3 caveat) | Constructor — additive, removes a silent-wrong footgun at the exact seam every SSR caller hits |
| D2 | Arbitrary extra tags (`extra: Vec<…>` for `twitter:*`, `theme-color`, JSON-LD `<script>`) | Defer until a real consumer needs a tag outside the typed set; the struct gains a field then, fields are additive |
| D3 | Promoting the §5.2 wiring recipe into a facade helper (`lumen::head_for(router, registry)`) | Defer until two apps copy the recipe; today it is root-owned app code (§5.1) |
| D4 | Canonical absolutization helper (origin base + path join) | Caller-supplied verbatim strings in v1 (§4.2); helper only if a server crate emerges to own the origin |
| D5 | In-tree `<Title>` collector for streamed/async pages (§9) | Revisit only with a streaming-head design; §7.4's stamped override is the v1 seam |

Deferred, separate designs: `robots.txt`/sitemap generation and HTTP
status/header handling (server crate, `docs/ssr-streaming.md` §6);
per-locale `<html lang>` / `hreflang` (i18n); query preservation in
`on_popstate` (§7.1 inherited limitation); async-guard interaction
beyond §7.2's no-commit observation.

## 13. Summary

Today the framework emits no title anywhere: the SSR shell is hand-built
without one, the `View` tree has no head, and the client never touches
`document.title`. This design adds exactly one new concept — `HeadData`,
a plain route-derived struct — and renders it in the two places the
status quo already forces callers to assemble by hand: the SSR shell
(before the first flush, synchronously from the request path) and the
browser `<head>` (one root-owned effect, adopted managed tags updated in
place, only on committed navigation, gated by `Computed` equality). No
`View` change, no `Router` signature change, no new dependency, and SPA
titles can never diverge from SSR titles because both are the same
function's output.
