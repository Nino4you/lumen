# Hydration design: SSR HTML -> attach bindings without re-creating DOM

Status: **design only, nothing implemented** (roadmap #46,
`docs/ROADMAP_100.md:52`). No `hydrate` symbol exists in the tree today.
Priorities follow `AGENTS.md`: **Performance > Readability > Design**.
Existing public API (`signal`, `Effect`, `el`, `render_to_string`,
`mount`, ...) is unchanged by this design: hydration is additive.

## 1. Current state

| Piece | Where | Behaviour today |
|---|---|---|
| View tree | `crates/lumen-view/src/lib.rs:48-65` | `Element { tag, attrs: Vec<(String, AttrValue)>, children, on_click }`, `Text(String)`, `Dynamic(Signal<String>)`, `Fragment(Vec<View>)`, `Empty`. `AttrValue` is `Static(String)` or `Bound(Signal<String>)` (lines 26-29). Plain data, no DOM types, no ids/markers. |
| SSR rendering | `crates/lumen-view/src/lib.rs:193-233` | `render_to_string` walks the tree once, reads signals with `get_untracked()`, escapes text/attrs, emits no markers/comments, ignores `on_click`, drops children of void elements (lines 223-230, `VOID` lines 186-189). Creates no effects/subscriptions. |
| WASM rendering | `crates/lumen-web/src/lib.rs:24-32,45-99` | `mount()` calls `build()`, which only ever *creates*: `create_element` / `create_text_node`, then `append_child` into the container. One `Effect` per `Dynamic`/`Bound` binding. Click handlers are wrapped in a `Closure` that is immediately `cb.forget()`-ed (line 89, scaffold leak). |
| Native `mount` | `crates/lumen-web/src/lib.rs:34-42` | Takes a `&str` container, renders to string, discards it, returns a `Mount` with zero effects. There is no DOM to walk on native targets. |
| `Mount` | `crates/lumen-web/src/lib.rs:19-21` | Owns one flat `Vec<Effect>` for the whole tree. Dropping it disposes effects (`Effect::drop`, `crates/lumen-core/src/lib.rs:213-220`); it owns no DOM nodes and no JS closures. |
| Demo server page | `examples/demo/src/main.rs:38-48` | Prints `<!DOCTYPE html>...<div id="app">{render_to_string(&view)}</div>...` — compact, no added whitespace inside `#app`. |
| Demo WASM entry | `examples/demo/src/lib.rs:38-43` | Looks up `#app` and calls `mount(&view, &app)`, which *appends a second copy* of the tree after whatever SSR already put there, then `mem::forget`s the `Mount`. |

Consequences that hydration must fix, not inherit:

1. Calling today's `mount()` on an SSR-populated container duplicates the
   tree (visual doubling, duplicated ids, lost focus/selection state).
2. `build()` has no input cursor: it cannot adopt an existing node, by
   construction. A second, mirror walker is required.
3. The demo constructs its app twice, differently, per target
   (`main.rs:10-36` direct `Effect` mirror vs `lib.rs:14-26`
   `Computed` mirror). Nothing today guarantees both constructions —
   let alone both signal *values* — agree. Hydration makes that
   disagreement detectable (§6, §8) but cannot invent the agreement.

## 2. Goal and non-goals

**Goal.** The browser parses SSR HTML once. The WASM binary then walks
the *same* `View` the server rendered, in parallel with the existing
DOM subtree, and for every matched node it only:

- verifies tag / text / attribute values against the view,
- registers the one-per-binding `Effect` (same closures `build()`
  creates, now targeting the adopted node),
- attaches the `click` listener exactly once.

No `create_element`/`create_text_node` for matched nodes, no
re-appending, no clearing. Node identity is preserved, so focus,
selection, scroll, running CSS transitions and already-decoded images
survive hydration. After hydration, `Signal::set` updates the adopted
node exactly as after `mount` — O(affected), per `AGENTS.md`.

**Non-goals (v1).**

- No VDOM/diffing, no subtree repair, no streaming (§8), no selective
  or partial hydration.
- No framework-level state serialization (§6). The caller builds the
  client `View` from state that must already match the SSR snapshot.
- No new `View` variants, no changes to `render_to_string` output
  (§10), no generic-`Computed` bindings (only `Signal<String>` exists
  in `Dynamic`/`AttrValue::Bound` today).
- No `on_input`/`on_submit`: only `on_click` exists in `Element`
  (see `docs/forms.md`). Hydration attaches what `mount` attaches.
- Keyed lists (`docs/keyed-lists.md`) hydrate only as their static
  snapshot; live reconciliation is that design's ticket, not this one.

## 3. API sketch

```rust
// crates/lumen-web (wasm32; native stub mirrors mount's dual signature)
pub fn hydrate(view: &View, container: &web_sys::Element)
    -> Result<Mount, HydrationError>;
```

- Returns the same `Mount` handle as `mount()` on success (flat
  `Vec<Effect>`, plus stored listener closures per §7). The caller
  keeps it alive exactly as with `mount`.
- On mismatch it returns `Err` and leaves the DOM **untouched**
  (no writes were made — see the verify-before-write rule in §4).
  Falling back (clear container, `mount` fresh) is the caller's
  explicit choice, e.g.:

```rust
match hydrate(&view, &app) {
    Ok(_m) => { /* keep alive */ }
    Err(_e) => { /* clear #app, then mount(&view, &app) */ }
}
```

  `hydrate` never clears or rebuilds on its own: silently discarding
  server-rendered DOM is a page-visible surprise and belongs in app
  code (and is trivially testable there).
- Native stub: `hydrate(view, _container: &str) -> Result<Mount, _>`
  renders to string and returns `Ok` with an empty `Mount`, mirroring
  native `mount` (`lib.rs:34-42`). It verifies nothing — native has no
  DOM — which is precisely why §11 needs a browser harness. The dual
  signature exists so the facade (`crates/lumen/src/lib.rs:21`) can
  re-export unconditionally, as it does for `mount`.
- Ownership contract (documented on the function):
  1. `container`'s children must be exactly the SSR rendering of the
     root `View` (modulo the whitespace/comment rules in §4).
     `container` itself is never adopted, moved or mutated except the
     hydrated-marker attribute in §7.
  2. Exactly one of `mount`/`hydrate` per container per tree lifetime;
     a second `hydrate` on the same container is an error (§7 guard),
     a `mount` after `hydrate` would append a duplicate (today's
     behaviour, now documented as caller error).
  3. Hydrate synchronously at startup, before yielding to the event
     loop. Interactions with the SSR DOM before listeners attach are
     lost (clicks) or diverge from bound attributes (typed input);
     adoption preserves the nodes, it cannot replay events.

## 4. The adoption walker (`attach`)

Mirror of `build()` (`lumen-web/src/lib.rs:45-99`) with the creation
calls replaced by cursor consumption. A cursor holds the next
unconsumed child of a parent (`first_child`, then `next_sibling`
steps) — `web_sys` features already enabled (`Node`, `Element`,
`Text`; `crates/lumen-web/Cargo.toml:16`) cover this, with a feature
audit as an implementation-ticket check, per roadmap #48.

Cursor rules:

- **Comment nodes are skipped** (left in the DOM). SSR emits none;
  page templates may. Skipping keeps template comments from breaking
  adoption and costs one `node_type` check per node.
- **Whitespace-only text nodes are skipped only where the view
  expects an element or the end of children** — never inside a text
  run (§5.1), where a space can be content (`text("Hallo ")` in
  `lumen-view/src/lib.rs:12`). Skipped whitespace stays in the DOM,
  harmless. This tolerates pretty-printed server templates around
  `#app`'s children while the demo's compact output (§1) needs no
  tolerance at all.

Per-variant contract ("verify" = read-only check, done *before* any
effect/listener for that node is registered):

| `View` | DOM expectation | Adopt action |
|---|---|---|
| `Element` | Next node is an element whose tag matches (case-insensitive: the HTML parser upper-cases `tag_name` and lower-cases attribute names; compare accordingly). | Verify attrs (below), attach `on_click` once, recurse into *its* child cursor, then require that cursor exhausted (modulo skipped whitespace/comments). For void tags expect no children — SSR drops them (`lumen-view/src/lib.rs:223`), even though `build()` currently appends children into void elements (`lumen-web/src/lib.rs:91-95`); hydration follows SSR and §5.3 flags the divergence. |
| `Text(s)` | Part of a text run (§5.1). | No effect; the run's node(s) are adopted or split. |
| `Dynamic(sig)` | Part of a text run (§5.1); segment string is `sig.get_untracked()`. | One `Effect` targeting the segment's text node: tracked `sig.get()`, then `set_data`. First run writes nothing (flag below). |
| `Fragment(children)` | Zero or more sibling nodes, flattened. | Recurse into each child with the *same* sibling cursor; fragments consume no boundary of their own. Misalignment is caught by the next sibling's tag/value check or the parent exhaustion check. |
| `Empty` | Nothing. | No-op. An `Empty` in tail position cannot detect server-only trailing content by itself — the parent exhaustion check does. |

Attribute contract (per element, all verified before effects):

- `Static(s)`: require `get_attribute(name) == Some(s)`. Note the
  parser has already entity-decoded the value, so compare decoded
  values, never raw SSR bytes (`render_to_string` escapes
  `&<>"'`; the DOM holds the decoded string).
- `Bound(sig)`: require `get_attribute(name) == Some(sig.get_untracked())`,
  then register the same effect `build()` registers
  (`set_attribute(name, &sig.get())`), first run writing nothing.
- **Extra DOM attributes** not present in the view: `Err` in v1
  (strict). Missing/duplicated attributes land in the same bucket:
  `render_to_string` can emit duplicates if the builder was fed them
  (`attr()` does not dedupe), while the parser keeps the first — a
  divergence the walker must not paper over. The container's own
  attributes are exempt (it is not adopted; its marker in §7 lives
  there).
- Tag/attribute case: HTML content only in v1. Inside `<svg>`/
  `<math>` the parser preserves case (`viewBox`) and namespaces
  differ from `create_element` — out of scope (§12); such trees will
  mismatch and fall back rather than adopt wrongly.

First-run-no-write: `Effect::new` runs its body immediately
(`crates/lumen-core/src/lib.rs:201-205`), and `build()` relies on
that (it pre-writes the untracked value, then the effect rewrites
it). For hydration the pre-verify above makes the first write
provably redundant, so binding effects created by `attach` capture a
`Cell<bool>` first-run flag: subscribe via `get()`, skip the DOM
write once, write unconditionally thereafter. This keeps the
steady-state update path byte-for-byte the `mount` path (no
per-update DOM read to compare against — performance matters here,
the flag is one cell read on run #1 only). Skipping the write is
safe *only* because verify ran first; if client and server values
disagree, verify fails before any effect exists (§8).

Single pass, atomic failure: `attach` pushes effects into the same
flat `Vec<Effect>` `Mount` owns and attaches listeners as it goes.
On the first mismatch it stops, drops the partial vec (disposing
those effects via `Drop`), removes any listeners attached so far
(handles stored per §7 — not `forget()`), and returns `Err` with a
diagnostic (§8). The DOM was never written, so the caller's fallback
starts from pristine SSR HTML. No events can interleave: hydration
is one synchronous call on the single JS thread.

## 5. Structural ambiguities the walker must resolve

### 5.1 Adjacent text coalesces in parsed HTML (the main problem)

`build()` creates one text node per `Text`/`Dynamic`. The HTML parser
does not: contiguous character data with no intervening markup becomes
**one** text node. So

```rust
el("p").child(text("Hallo ")).child(name.clone())   // lumen-view doc example
```

renders as `<p>Hallo Welt</p>` and parses back as a *single* text node
`"Hallo Welt"`, while a naive walker expects two nodes. The same
applies to `Text+Text`, `Dynamic+Text`, text split across a
`Fragment` boundary, and conditional tests like
`crates/lumen-view/tests/conditional.rs:28-42` (`<div>abc</div>` from
three `Text` views). A related edge: a `Dynamic` whose value is empty
produces **no** text node at all in parsed HTML — yet its effect
needs a node to write to when the signal later becomes non-empty.

Options considered:

| Option | Cost / risk |
|---|---|
| **A. Text-run adoption (chosen for v1).** Group each maximal run of consecutive text-producing siblings (expanding `Fragment`/`Empty` transparently; an `Element` breaks the run). Expected string = concat of static strings and `get_untracked()` values. If the next DOM text node equals it, adopt it — splitting via `Text.split_text` into one node per segment when the run has several segments, at UTF-16 offsets (DOM offsets are UTF-16 code units, not Rust byte indices — non-BMP text must be measured accordingly). If the run's expected string is empty (all segments empty), or a segment is empty inside a split, materialize an empty text node at the cursor (inserted before the next sibling). That is the *only* creation hydration permits, and it is invisible. | Localizes all complexity in one `attach_text_run` helper. Keeps `render_to_string` byte-identical (§10). Splitting a not-yet-interacted-with text node has no visible effect; selection offsets pre-hydration are out of contract anyway (§3). |
| B. SSR comment separators between adjacent text siblings (`Hallo <!-- -->Welt`), forcing separate text nodes. | Robust boundaries, but changes SSR output (new hydration-mode renderer or flag in `lumen-view`), adds bytes/nodes per binding, and breaks every snapshot test that pins today's output. Kept as the fallback if A proves hairy in implementation (§12). |
| C. Forbid adjacent text siblings in hydrated views / merge adjacent statics in the builder. | Does not solve `Text+Dynamic`, the most common greeting pattern. Rejected. |

Under A, strictness rules: if the next text node's data is neither
exactly the run's expected string nor (empty-run case) absent,
`attach` fails with `Err` — no prefix-matching across separate DOM
text nodes (which only arise if a template injected comments;
§4 skips them but the surrounding text nodes then simply mismatch
and fall back). Static segments need no node of their own beyond
their split share; `Text("")` segments may be skipped entirely
(nothing to write later), while every `Dynamic` segment always gets
a node, empty or not — its future writes depend on it.

### 5.2 `Fragment` and `Empty` are invisible

Fragments flatten and `Empty`/`when(false)`/`child_opt(None)` emit
nothing (`lumen-view/src/lib.rs:167-170,199-208`). The walker
therefore has no per-fragment boundary to check: correctness rests
on (a) the next real node still matching its expected tag/value,
and (b) the parent exhaustion check catching leftovers. Accepted
risk, stated plainly: an `Empty` on the client where the server
rendered a sibling *text run with identical expected content* folds
into §5.1's run comparison and is caught by string equality; an
`Empty`-vs-structure swap is caught by tag mismatch. The dangerous
case (conditional flips between two shapes that both start with the
same text) degrades to fallback, not silent mis-adoption, because
every `Dynamic`/`Bound` value is verified before effects exist.

### 5.3 Parser-stable trees only

`create_element` + `append_child` tolerates nesting the HTML parser
rewrites: `<p><div>` auto-closes the `p`, stray table content gets
foster-parented, `<li>`/`<tr>` imply end tags, nested `<form>`/
`<button>` get dropped. A hydrated view must be valid, parser-stable
HTML; beyond that subset, adoption hits a tag/structure mismatch
and falls back (§8). This is a stricter contract than `mount`
today — document it on `hydrate`, don't try to detect it ahead.

### 5.4 State is in a different process (§6 overlaps)

Structural adoption can be perfect while values are wrong. Every
`Dynamic` segment string and `Bound` attribute is compared against
the *client* signal's untracked value during verify, so a state
divergence is reported as a value mismatch at that binding — caught,
never silently overwritten by the first effect run.

## 6. Signal state transfer: the second-process problem

SSR and WASM run the app constructor in two different processes
(native `main.rs` vs `wasm32` `lib.rs` in the demo). `Signal` has no
id, no registry and no serialization (`crates/lumen-core/src/lib.rs:89-145`);
`render_to_string` reads values and discards the instances. Nothing
in the HTML records what the signals held.

Therefore v1's contract is **deterministic reconstruction**: the
same `app()` function, compiled for both targets, creates signals
with the same initial values on both sides (literals, route/query
data available to both, constants). `hydrate` takes the already-built
client `View`; the caller owns the equivalence. Verification (§5.4)
is the safety net, fallback (§8) the remedy.

Explicitly deferred (future seam, not `hydrate`'s signature): the
server embeds a JSON state island in the page, the client app reads
it *before* constructing signals (`app(state) -> View`), and signals
are created from it. Framework-auto-serialization is impossible
without a signal registry and `T: Serialize` bounds — app-internal
signals are generic (`Signal<i64>` count in the demo, hidden behind
a `Signal<String>` mirror effect) and only the mirror is visible in
the `View`. That registry would be a `lumen-core` design of its own.

## 7. `Mount` lifecycle changes hydration needs

Prerequisites inside `lumen-web`, each behavior-preserving for
`mount` (one file per ticket, `AGENTS.md`):

1. **Store listener closures instead of `forget()`.** Today
   `cb.forget()` (`lib.rs:89`) leaks one JS closure per element and
   makes removal impossible. Hydration attaches listeners to nodes
   it does not own the creation of, and on failure (§4) must detach
   the ones it added. Store the `Closure`s (with their target
   element) in `Mount` next to `_effects`; dropping `Mount` then
   also unregisters listeners. This shares fate with the events
   lifetime work (roadmap #43) and should land first or together.
2. **Double-hydration guard.** A marker attribute on the container
   (e.g. `data-lumen-hydrated`, checked on entry, set on success)
   turns a second `hydrate` into an immediate `Err` instead of
   duplicate effects/listeners. It lives on the container precisely
   because the container is exempt from the strict extra-attribute
   check (§4). Cost: one attribute read/write per page load.
3. **Flat effects suffice for v1.** Because failure is whole-root
   (§8), partial effects are disposed by dropping the in-progress
   `Vec<Effect>` — no per-subtree handles needed. Per-subtree
   ownership (the prerequisite `docs/keyed-lists.md` §4 calls out
   for row disposal) becomes necessary only if subtree repair is
   ever adopted (§12).

Dropping a hydrated `Mount` disposes effects and detaches listeners;
the adopted DOM nodes stay in the container (same as `mount` today:
dropping `Mount` never removed nodes). Removing the root subtree on
drop is out of scope for both paths.

## 8. Mismatch policy: whole-root fallback in v1

Any single mismatch — tag, text-run string, attribute
missing/different/extra, unconsumed DOM nodes, value divergence
(§5.4) — aborts the whole hydration; the caller clears the container
and calls `mount` (client state wins). Rationale:

- **Performance/readability:** subtree repair needs per-subtree
  `Mount` disposal (§7.3), an anchor strategy for replacing one
  fragment's nodes, and re-verification that siblings still align —
  a second design's worth of machinery for a failure path that
  should be rare and visible.
- **Correctness:** after a structural mismatch, neighbouring
  bindings can no longer be trusted to have adopted the *right*
  nodes. Half-hydrated pages (some interactive, some not, listeners
  on possibly-wrong elements) are worse than a clean client render.
- SSR first paint is preserved up to the moment WASM starts; fallback
  may flash once. Acceptable, and loud in development:

`HydrationError` carries a view path (`root/child[2]/child[0]`),
expected vs found, and the binding kind. Building the path only on
the error path keeps success cost at zero; the walker otherwise
tracks nothing but the sibling cursor.

## 9. Sequence

```
server (native)                          browser
---------------                          -------
app() -> View, signals                   parse HTML: #app subtree exists (paint)
render_to_string(view)  ---- HTML ---->  load WASM, start():
#app children == SSR output                app() -> View', signals' (== app())
                                           hydrate(&view, #app)
                                             attach: verify + adopt each node,
                                             register Effect per binding,
                                             attach click listeners once
                                           keep Mount alive
user clicks                              count.set(...) -> adopted text node only
```

Failure at any verify step: `Err` -> caller clears `#app` ->
`mount()` builds fresh from client state (today's code path,
unchanged). The demo's current `lib.rs` is exactly the fallback arm.

## 10. Compatibility

- `render_to_string` output: **byte-identical** (no markers in v1).
  All existing snapshot tests (`crates/lumen-view/tests/*`,
  `crates/lumen-web/tests/binding.rs`) pass untouched, and the SSR
  allocation profile (`docs/perf-budget.md`) is unchanged.
- `mount`, `View`, `Element`, builders: unchanged. `hydrate` adds
  one function in `lumen-web` plus one facade re-export.
- Cost added to the page: zero SSR bytes; one O(N) DOM walk on the
  client (the same order as the `build()` walk it replaces, with
  reads instead of creates). Steady-state updates are untouched.
- Future warning: adding a `View` variant (e.g. anchors for subtree
  repair) is a breaking change for downstream exhaustive matches —
  another reason v1 stays marker-free.

## 11. Acceptance tests for the implementation tickets

Native tests can only pin SSR invariants (output unchanged, incl. the
adjacent-text greeting). Adoption itself is DOM behaviour, and **no
browser test harness exists yet** (`crates/lumen-web/tests/*` are
`#![cfg(not(target_arch = "wasm32"))]`; there is no `wasm-bindgen-test`
anywhere). A harness ticket (browser runner + `wasm-bindgen-test`
dev-dependency in `lumen-web` only) is a prerequisite, listed as H0
below. The existing native contract tests will pass even if
hydration is broken — they must not be mistaken for coverage here.

Browser tests must assert *identity*, not just final strings:

- Node identity: every captured `#app` descendant is the same DOM
  node after hydration (`isSameNode`); child counts unchanged; zero
  elements created for a matched tree.
- Bindings on adopted nodes: `set` on a `Dynamic`/`Bound` signal
  rewrites only its adopted node; one signal driving text+attr
  updates both (mirrors `binding.rs` cases); first effect run
  performs no DOM write (observable via adopted-node value staying
  byte-identical, or a mutation observer in the harness).
- Events: click on an adopted button fires exactly once; second
  `hydrate` on the same container returns `Err` and adds nothing.
- Text runs: static+dynamic, dynamic+dynamic, static+static,
  fragment-split runs, empty dynamic then `set("x")` (materialized
  node receives the write), non-BMP text across a split boundary.
- Structure: fragment root, `Empty` tail, nested fragments, void
  element with bound `value`, whitespace-padded template between
  elements, template comment between elements (fallback acceptable
  only if it errors — never silent mis-adoption).
- Mismatch: wrong tag, wrong dynamic value, wrong bound attr,
  extra/missing child -> `Err`, DOM untouched by `hydrate`, partial
  effects disposed (signal `set` after `Err` runs no orphan effect —
  counts via a probe effect), then caller fallback renders client
  state correctly and click works once.
- Focus: focus an SSR `<input>` before `hydrate`; `activeElement`
  is the same node after.

## 12. Open questions and deferred work

- **Text-run splitting (option A) vs SSR separators (option B):**
  implement A first; if the segment/split logic (UTF-16 offsets,
  fragment expansion) threatens readability, switch to B behind a
  hydration-mode render function — the walker rules in §4 are
  written so only §5.1 changes. Decide from the implementation
  ticket's diff, not now.
- **Subtree repair** instead of whole-root fallback: needs the
  per-subtree `Mount` handles from `docs/keyed-lists.md` §4 plus
  anchors; revisit only if mismatch telemetry (error path only)
  shows real-world corruption is common.
- **Serialized state** (§6), **streaming/selective hydration**,
  **SVG/MathML adoption**, **keyed-list hydration** beyond the
  static snapshot: separate designs/tickets.
- Void-element children divergence between `build()` and SSR
  (§4): align `build()` to ignore void children as a stack-up
  cleanup in the same implementation ticket if it touches those
  lines anyway; not hydration's to silently change.

## 13. Suggested ticket breakdown (one file per ticket)

| # | File | Content |
|---|---|---|
| H0 | `crates/lumen-web/Cargo.toml` + test file | Browser test harness (`wasm-bindgen-test` dev-dep); no production change. |
| H1 | `crates/lumen-web/src/lib.rs` | Store listener closures in `Mount` (drop `forget()`); remove on drop/`dispose`. `mount` behaviour unchanged. |
| H2 | `crates/lumen-web/src/lib.rs` | `HydrationError`, cursor + `attach()` (incl. §5.1 text runs, first-run flag), `hydrate()` on wasm32, native stub per §3. |
| H3 | `crates/lumen/src/lib.rs` | Re-export `hydrate` (and error type) from the facade. |
| H4 | `crates/lumen-web/tests/hydration.rs` | Browser acceptance tests per §11 (new file; native part pins SSR invariants only). |
| H5 | `examples/demo/src/lib.rs` | `start()` uses `hydrate` with explicit clear+`mount` fallback (§3, §9). `examples/demo/src/main.rs` unchanged — that is the point of §10. |

Each ticket runs `cargo test -p lumen-web` (and `-p lumen-view` if
SSR output is touched, which v1 says it never is) before reporting,
per `AGENTS.md` rule 4.
