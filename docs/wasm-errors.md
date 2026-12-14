# WASM error handling: audit of `lumen-web` and proposal

- Scope: `crates/lumen-web/src/lib.rs` (112 lines, the crate's only source
  file), its callers (`crates/lumen/src/lib.rs` re-export,
  `examples/demo/src/lib.rs`), and the workspace release profile.
- Method: full read of the lib plus grep for `unwrap`, `expect(`, `let _`,
  `panic!`, `unwrap_or*` in `crates/lumen-web/src`.
- Outcome: this document changes no code. Implementation is a follow-up
  integration ticket (callers in `examples/demo` and `lumen-web/tests`
  must change with the API).

## 1. Audit findings

### 1.1 Two opposite strategies in one 112-line file

The WASM path of `mount` (lib.rs:24–32) and `build` (lib.rs:45–99)
currently has no `Result` anywhere: the public API is infallible
(`pub fn mount(...) -> Mount`), so failure handling splits into two
inconsistent extremes:

| # | Site | Pattern | Count |
|---|------|---------|-------|
| 1 | lib.rs:25 `web_sys::window().unwrap().document().unwrap()` | `unwrap` on `Option` | 2 |
| 2 | lib.rs:65 `doc.create_element(&e.tag).unwrap()` | `unwrap` on `Result<_, JsValue>` | 1 |
| 3 | lib.rs:29 `container.append_child(&n)` | `let _ =` swallow | 1 |
| 4 | lib.rs:69 static `el.set_attribute(name, s)` | `let _ =` swallow | 1 |
| 5 | lib.rs:72 bound `el.set_attribute(name, &sig.get_untracked())` | `let _ =` swallow | 1 |
| 6 | lib.rs:78 bound effect `el2.set_attribute(&name, &sig.get())` | `let _ =` swallow | 1 |
| 7 | lib.rs:88 `add_event_listener_with_callback("click", …)` | `let _ =` swallow | 1 |
| 8 | lib.rs:93 `el.append_child(&n)` (children) | `let _ =` swallow | 1 |

No `expect(`, `panic!`, `unwrap_or`, or `unwrap_or_default` exists in the
crate. The `let _m = mount(…)` bindings in lib.rs:110,
`crates/lumen-web/tests/native_mount.rs`, and `binding.rs` are
keep-alive bindings (dropping `Mount` disposes effects), not error
swallows; lib.rs:38 `let _ = render_to_string(view)` on native discards
an infallible `String` result and is benign.

### 1.2 Where `unwrap` can actually fire

- `window()` / `document()` return `None` outside a DOM context
  (e.g. a web worker or non-browser host). lib.rs:25 turns that into a
  panic before anything is mounted.
- `create_element` (web-sys: `Result<Element, JsValue>`) fails for
  invalid tag names. The tag comes from app/component code
  (`el("…")`), so this is the most realistic panic trigger: a typo or
  dynamically built tag aborts the whole module instead of returning
  an error to the caller.

### 1.3 What the `let _ =` swallows hide

- lib.rs:29/93 `append_child`: on failure the subtree stays detached,
  yet `mount` still returns a live `Mount` whose effects keep mutating
  invisible nodes ("zombie bindings").
- lib.rs:69/72/78 `set_attribute`: a failed static or initial bound
  attribute renders wrong silently; a failed bound update (lib.rs:78)
  retries invisibly on every signal change.
- lib.rs:88 `add_event_listener_with_callback`: on failure the button
  is simply dead — and lib.rs:89 unconditionally `cb.forget()`s the
  closure, leaking a callback that was never attached.
- Demo caller (`examples/demo/src/lib.rs:38–45`) shows the downstream
  effect of an infallible API: a nested `if let Some(window) / Some(doc) /
  Some(app)` chain that silently does nothing when any lookup fails.

### 1.4 Native path cannot fail — and cannot be tested for failure

On non-WASM targets `mount(view, &str) -> Mount` (lib.rs:35) renders to
string and discards it; `render_to_string` is infallible, so the native
signature already diverges from the WASM one (`&web_sys::Element` vs
`&str`) and neither can express an error. The existing native tests
(`native_mount.rs`) can therefore only assert "does not panic".

## 2. Why `panic = "abort"` raises the stakes

The workspace release profile (`Cargo.toml:22–26`) sets
`panic = "abort"` (with `lto = "thin"`, `codegen-units = 1`).
Consequences for Lumen's WASM build:

1. **An `unwrap` panic is not recoverable.** With `panic = "abort"` a
   panic traps the whole WASM module instance (JS sees an abort /
   `unreachable` trap) instead of unwinding to a `catch_unwind` at the
   `#[wasm_bindgen(start)]` boundary. Recovery strategies based on
   catching panics must not be assumed on this target/profile — the
   only supported channel to the caller is a returned `Err`.
2. **No destructors run on the way out.** `Effect`'s `Drop`
   (`crates/lumen-core`: deactivation + registry removal) and dropping
   of the partially built `Vec<Effect>` never happen; whatever DOM
   mutations were already applied (lib.rs:29/93 appends, set
   attributes) stay in place, attached to a dead module instance whose
   exported functions can no longer be called safely.
3. **Diagnostics degrade.** In release the observable failure at the JS
   boundary is primarily the trap itself, not a Rust error value the
   host page can inspect, branch on, or display. A `Result` preserves
   the `JsValue` cause and a stable variant for logging/fallback UI.
4. **Debug/release divergence.** Debug profiles unwind; a panic in
   debug tests that aborts in release is exactly the class of bug the
   current `unwrap` sites invite. Returning `Result` makes both
   profiles behave identically.

Note the same abort applies to panics inside user effect closures
(`crates/lumen-core` `Effect::new` runs the closure immediately,
lib.rs `Effect` impl). Isolating those is a separate design topic
(roadmap: `docs/effect-panic.md`); this audit covers only `lumen-web`'s
own DOM calls.

## 3. Proposal

### 3.1 Public API: `mount` returns `Result<Mount, MountError>`

```rust
pub enum MountError {
    NoWindow,
    NoDocument,
    CreateElement { name: String, source: JsValue },   // cfg(wasm32)
    AppendChild { source: JsValue },                   // cfg(wasm32)
    SetAttribute { name: String, source: JsValue },    // cfg(wasm32)
    AddEventListener { source: JsValue },              // cfg(wasm32)
    // cfg(not(wasm32)): a String-message fallback variant,
    // or no JsValue payloads at all if source is stringified.
}

#[cfg(target_arch = "wasm32")]
pub fn mount(view: &View, container: &web_sys::Element) -> Result<Mount, MountError>;

#[cfg(not(target_arch = "wasm32"))]
pub fn mount(view: &View, _container: &str) -> Result<Mount, MountError>; // always Ok today
```

Rationale, following AGENTS.md priorities (performance > readability):

- **Zero-cost success path.** `Result<Mount, _>` is one discriminant;
  the error payload (`JsValue`, already a JS refcount handle) is only
  constructed on the failure path. No `Box<dyn Error>`, no trait
  abstraction over `web-sys` (which would not be mockable anyway —
  `Element`/`Document` are concrete), no new dependency: hand-written
  `Display`/`std::error::Error` impls suffice.
- **Context-preserving errors.** Mapping each call with its operation
  (and tag/attribute name where the caller supplied it) instead of a
  blanket `From<JsValue>` keeps the failing `el("…")` name in the error.
- **Native parity of shape.** Both targets return
  `Result<Mount, MountError>`; native returns `Ok` because
  `render_to_string` cannot fail. The container argument stays
  cfg-divergent as today (pre-existing, not this ticket's problem).
- **`JsValue` payloads stay WASM-only**, mirroring the existing
  cfg-gated dependencies in `crates/lumen-web/Cargo.toml`
  (`web-sys`/`wasm-bindgen` only under `wasm32`). If a single enum
  definition for both targets is preferred, stringify the JS error on
  the WASM side instead — costs one allocation on the error path only.
  Decision for the integration ticket; keeping the raw `JsValue` is
  recommended because JS hosts can then inspect `name`/`message`.

Breaking-change note (AGENTS rule 7): changing `mount`'s return type
renames nothing but does change the signature. Callers are few and
in-repo (`lumen` re-export, `examples/demo`, two test files), and the
crate is pre-1.0 scaffold. Recommended: change `mount` directly in the
integration ticket and update those callers there. Alternative if a
non-breaking bridge is required: add `try_mount` returning `Result`
and deprecate `mount` as a panicking wrapper — but that wrapper keeps
the abort behaviour alive for existing callers, so it should be
time-boxed, not permanent.

### 3.2 Internal `build`: propagate with `?`, dispose on error

- `fn build(...) -> Result<Vec<Node>, MountError>`; every site in
  §1.3 rows 1–8 becomes `?`-propagated. `View::Fragment`'s `flat_map`
  becomes a `collect::<Result<Vec<_>, _>>()` (or an explicit loop).
- **Partial-build cleanup is already free:** `mount` builds the whole
  tree before touching the container (lib.rs:27–30), so on `Err` the
  `Vec<Effect>` is dropped — each `Effect`'s `Drop` deactivates it —
  and detached nodes are dropped by JS GC. The container stays
  untouched. One residual leak: click closures already `.forget()`en
  before a later failure stay registered (lib.rs:89 comment already
  flags this scaffold); fixing closure lifetime belongs with removing
  `forget()` and storing closures in `Mount`, a separate ticket.
- Only `cb.forget()` **after** the listener registration succeeded.
- Optional phase 2 (atomicity): append built roots into a detached
  `DocumentFragment` first, then a single append to the container —
  on error nothing partial reaches the page, and it is one JS call
  instead of ≤ roots calls. Fail-fast without a fragment is acceptable
  for phase 1 if documented as non-atomic (earlier siblings may
  already be appended when a later root fails).

### 3.3 Errors inside running effects (lib.rs:78) cannot return

A bound attribute's effect closure runs at `Effect::new` and on every
signal change; it has no channel back to `mount`. Proposal: keep the
**initial** `set_attribute` (lib.rs:72) as a `?`-checked call before
creating the effect — same name/value class that can ever fail, so the
checked initial call validates the binding — and treat a later failure
inside the effect as practically unreachable (the name is unchanged;
only the value changes). Options for that residual case, in order of
preference:

1. Explicit, commented `let _ =` (status quo) after the initial check —
   no new dependency, no logging surface.
2. Log via `web_sys::console` — requires enabling the `Console`
   feature in `crates/lumen-web/Cargo.toml`, i.e. an explicit ticket
   under AGENTS rule 1.
3. An error sink/callback stored in `Mount` — most flexible, most API
   surface; defer until a real consumer needs it.

`View::Dynamic`'s `text.set_data` (lib.rs:55) is infallible
(`web-sys` returns `()`) and needs no handling.

### 3.4 Caller guidance (integration ticket)

- `examples/demo`: replace the silent `if let` chain with a match on
  `mount(...)`; on `Err`, log and render a visible fallback instead of
  a blank page. The `#[wasm_bindgen(start)]` entry returns `()`, so the
  JS-boundary policy (log + fallback DOM vs. throwing to the loader)
  must be decided with the host page contract — but never a Rust panic,
  per §2.
- Tests (`native_mount.rs`, `binding.rs`): bind with
  `let _m = mount(…).unwrap();` — keep-alive semantics unchanged.

### 3.5 Testing the proposal

- Native: `cargo test -p lumen-web` — assert `mount` returns `Ok`
  (native cannot fail today); error-type `Display` formatting can be
  unit-tested with a constructed variant.
- WASM failure paths (invalid tag → `CreateElement` error, missing
  `window`) need a DOM: either a browser test harness
  (`wasm-bindgen-test`, new dependency — separate ticket) or, minimally,
  `cargo build -p lumen-demo --target wasm32-unknown-unknown` as the
  compile gate (see `docs/wasm-build-check.md`). Do not claim browser
  coverage that does not exist.
- New tests, when written, go to `crates/lumen-web/tests/<name>.rs`
  (AGENTS rule 2); no `lib.rs` test-module growth.

## 4. Summary

| Site class | Today | Proposed |
|------------|-------|----------|
| `window`/`document`/`create_element` (`unwrap`) | Release abort of whole module (panic=abort), no `Drop` cleanup | `Err(MountError::…)` with `JsValue` cause |
| `append_child`/`set_attribute`/`add_event_listener` (`let _ =`) | Silent partial/dead UI, zombie effects | `?` in `build`; container untouched on build error |
| Bound-effect `set_attribute` | Silent retry per change | Initial call checked; later failure documented/ignored (option 1) |
| Native `mount` | Infallible, untestable | `Ok(Mount)` with same `Result` shape |

The change is small and mechanical, costs nothing on the success path,
and is the only mechanism that survives `panic = "abort"` in release
WASM builds. No code was changed by this audit.
