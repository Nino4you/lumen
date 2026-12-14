# Navigation guards: allow / block / redirect

Status: **design proposal only — nothing implemented.** Scope:
`crates/lumen-router/src/lib.rs` (`Router`, `browser` module).
Priorities follow `AGENTS.md`: **Performance > Readability > Design**.
One file per implementation ticket (§10); tests in
`crates/lumen-router/tests/` (`AGENTS.md` rule 2). Existing public API
(`Router::new`, `navigate`, `resolve`, `path`, `Route`, `Params`,
`parse_query`, `MemoryHistory`) is not renamed or removed (rule 7).

## 1. Current behaviour and the gap

| Piece | Where | Behaviour today |
|---|---|---|
| `Router { routes, current }` | `lib.rs:71-81` | `current: Signal<String>` is the committed location. `Router::new` seeds it from `current_browser_path()` (`"/"` on native/SSR). |
| `Router::navigate(&self, path)` | `lib.rs:92-94` | Unconditional: `self.current.set(path.to_string())`. No return value, no veto, no notion of an attempted-but-rejected navigation. |
| `Router::resolve(path)` | `lib.rs:84-88`, `26-48` | First matching pattern + `Params` (`lib.rs:70-88`); query stripped before matching (`lib.rs:27`). Returns `None` for unmatched paths — apps handle 404 themselves (e.g. a trailing `/*`, see `tests/notfound.rs`). |
| `MemoryHistory` | `lib.rs:101-120` | A second, independent `Signal<String>`; `push` is unconditional, `back()` is a no-op. Not connected to `Router::current`. |
| `browser::navigate_browser` | `lib.rs:140-147` | Pushes history **first**, then calls `router.navigate(path)`. The URL change is already irreversible before the signal is set. |
| `browser::on_popstate` | `lib.rs:149-160` | Reads `location.pathname` and calls `router.navigate(&p)`. By the time the callback runs, the browser has already moved; nothing can veto that. |
| `Route` | `lib.rs:13-24` | `pattern: String` + private `segments`. No place to attach per-route metadata; `Router::new(&[&str])` carries patterns only. |

Consequences a guard feature must fix, not inherit:

1. **There is no decision point.** Anything that wants to keep the user on
   the current page (unsaved form), send them elsewhere first (login
   wall), or forbid a target (feature flag) has nowhere to hook in except
   wrapping every call site by hand.
2. **Browser sequencing is backwards for guards.** `navigate_browser`
   commits the URL before the signal — and `on_popstate` runs after the
   browser committed. A guard needs evaluation *between* "attempt" and
   both commits, or it can only ever paint a page the URL has left behind.
3. **Signal semantics leave no room for a tentative write.** `Signal::set`
   always notifies (no equality check — `docs/signals.md`, Pitfall 4), and
   notifications are synchronous: one `set` immediately re-runs every
   bound text/attribute effect. "Set the new path, let a watcher revert it
   if a guard objects" would paint the blocked page for one synchronous
   pass, notify twice, and push a history entry that should not exist.

Gate examples that motivate the design: an auth guard (`/admin/*` →
redirect `/login?next=…` while logged out), a dirty-form guard (block
*leaving* `/edit` while dirty), a role/param guard (block `/users/:id`
when `:id` is not the current user).

## 2. Principles: fitting the signal model

`Router.current` is the only location state, and it means **committed**
location — the value bound `Signal<String>` children/attributes read,
the value SSR snapshots, the value `Router::path()` returns. Guards fit
that model with five rules:

1. **Evaluate before the single committed write.** A navigation attempt
   is an imperative event (a handler calls `try_navigate`), not a signal.
   The pipeline (§3) computes a *plan* — final destination or rejection —
   with zero mutation, then commits with exactly one `current.set(final)`
   on success. Blocked or looping attempts perform no `set` at all:
   zero effect re-runs, the view never learns the attempt happened.
2. **Redirects commit once, at the end.** Intermediate redirect targets
   are never written to the signal or to browser history. A view bound to
   `current` observes one transition, `from → final`, however many hops
   the guards took. (Contrast with set-then-revert, §9.)
3. **Guards are snapshots, re-run per attempt.** A guard reads app state
   (auth, dirty flag) as of the attempt and decides; it is not a
   `Computed` and its result is never cached. The same target attempted
   twice must be re-evaluated — otherwise "block while dirty, allow after
   saving" cannot work with a retry. Conversely, a guard never re-runs on
   its own: logging out does not eject the user from the current page.
   Ejection is an explicit `try_navigate("/login")` from app code (§4).
4. **No new router signals in v1.** No `target`/`pending` signal (effects
   would render pages that may never commit) and no `blocked` signal
   (feedback travels through the returned `NavOutcome` to the calling
   handler, which can set an app-owned snackbar/banner signal itself).
   The commit remains the single `set` of rule 1, so `batch()` is not
   needed by the router; callers batching their own signals see the
   usual semantics — values change immediately, only notifications defer
   (`docs/signals.md`, `batch()`).
5. **Guards gate transitions only — they are not a security boundary.**
   `Router.current` is a public `Signal` (`lib.rs:73`) and
   `MemoryHistory::push` writes its own signal directly; both bypass
   guards, as does initial page load (§5.3). Guards sequence in-app
   navigation for UX/flow; the server must still enforce access.

## 3. Proposed API (sketch, not implemented)

Two small enums and a request struct, following the house style of
erased `Rc<dyn Fn(…) + 'static>` callbacks (cf. `on_click` in
`lumen-view`, handler slots in `docs/forms.md` §3 — no `Send`/`Sync`,
consistent with `Rc`-based `Signal`/`Effect` in `lumen-core`):

```rust
/// What a guard decided for one hop of an attempt.
pub enum GuardDecision {
    Allow,
    Block,
    Redirect(String), // new target; pipeline re-runs for it (§3.1)
}

/// Everything a guard may judge. All borrows — constructing the request
/// allocates only what `resolve`/`parse_query` already allocate.
pub struct NavRequest<'a> {
    pub from: &'a str,                 // committed path, original attempt
    pub to: &'a str,                   // this hop's target (may carry ?query)
    pub pattern: Option<&'a str>,      // resolve(to); None if unmatched
    pub params: &'a Params,            // empty when unmatched
    pub query: &'a Params,             // parse_query of `to` (no %-decoding,
                                       // the existing `parse_query` limit)
}

/// Result of one guarded attempt, returned to the caller/handler.
pub enum NavOutcome {
    Allowed { path: String },          // final committed path (post-redirect)
    Blocked { from: String, to: String }, // `to` = hop a guard blocked
    RedirectLoop { chain: Vec<String> },  // attempt + every redirect target
}
```

Registration and entry points on `Router` (signatures are the contract;
exact `Rc<dyn …>` binder spelling is an implementation detail):

```rust
impl Router {
    /// Global guard: runs for every attempt, in registration order.
    pub fn add_guard(&mut self, guard: impl Fn(&NavRequest<'_>) -> GuardDecision + 'static);
    /// Guard for one resolved pattern (matched by equality with the
    /// pattern `resolve` returned, not by re-matching the path).
    pub fn add_route_guard(&mut self, pattern: &str,
                           guard: impl Fn(&NavRequest<'_>) -> GuardDecision + 'static);
    /// Canonical guarded navigation (memory mode): plan, then commit.
    pub fn try_navigate(&self, path: &str) -> NavOutcome;
    /// Existing name/signature kept: delegates to `try_navigate` and
    /// drops the outcome, so existing call sites gain guard behaviour
    /// instead of silently bypassing it.
    pub fn navigate(&self, path: &str);
}
```

Notes on the sketch:

- **Registration is setup-time, `&mut self`.** Guards are added next to
  signals/effects at root construction and live as long as the `Router`
  (the same lifetime rule as `docs/signals.md` Pitfall 2: registering
  inside a component body would stack duplicate guards per call). There
  is deliberately no removal API in v1 — a guard that must sometimes not
  apply reads a captured `Signal<bool>`/`Signal<Option<…>>` with
  `get_untracked()` and returns `Allow` itself. Registering a guard for a
  pattern that is not in the route table is allowed but inert (it can
  never be the resolved pattern); this is documented, not an error.
- **`navigate` must not bypass.** It is the public name every existing
  caller (and `browser` internals) uses; making it a thin wrapper over
  `try_navigate` keeps one code path. With no guards registered,
  `try_navigate` has exactly today's behaviour: one `set(to)`.
- **Storage is router-side:** a `Vec` of global guards plus a
  `Vec<(String, guard)>` keyed by pattern. `Route`'s public shape and
  `Router::new(&[&str])` stay untouched (rule 7).
- **Guards must not navigate.** A guard calling `try_navigate` /
  `current.set(...)` re-enters the pipeline mid-decision; the contract
  is "decide via the return value" (`Redirect` is the way to move). The
  implementation should additionally refuse re-entrancy cheaply — one
  in-progress flag on `Router` (the `running` flag precedent in
  `lumen-core`'s `run_registered`): a nested attempt immediately returns
  `Blocked`. Plain `Cell` state adds no API surface and is consistent
  with the single-threaded `Rc` model.

### 3.1 Pipeline (per attempt)

```
try_navigate(to):
  from = current.get_untracked()        # snapshot; never subscribe the caller
  chain = [to]; current_target = to
  loop:
    (pattern, params) = resolve(current_target)     # None is allowed (§3.2)
    query = parse_query(after '?' in current_target)
    req = NavRequest{ from, to: current_target, pattern, params, query }
    for guard in globals then guards_of(pattern):   # registration order
        match guard(req):
          Allow            -> continue
          Block            -> return Blocked{from, to: current_target}   # no writes
          Redirect(next)   -> if next ∈ chain or hops == MAX_REDIRECTS(8):
                                  return RedirectLoop{chain}             # no writes
                              chain.push(next); current_target = next; restart loop
    # all guards allowed this hop:
    #   memory path:  current.set(current_target)        (the one write)
    #   browser path: see §5 — push/replace BEFORE the set, final only
    return Allowed{path: current_target}
```

Properties worth pinning in tests:

- **Short-circuit:** the first `Block`/`Redirect` ends the guard list for
  that hop; later guards do not run (their side-effect-free snapshot
  reads are promised only until a decision).
- **`from` is the original committed path on every hop**, not the
  previous redirect. Guards judge "the user is on `from`, may they end
  up at `to`?" — intermediate hops are router internals, not locations.
- **Guards re-run on every hop**, globals included; a global guard must
  exempt its own redirect target (e.g. allow `/login`) or the loop
  detector (§6) stops the attempt with no commit.
- **Direct same-path attempt is not special-cased.** `try_navigate(from)`
  runs the pipeline and, on `Allow`, performs the `set` — matching
  today's unconditional notify (no equality check in `Signal::set`).
  Only *redirect* cycles are loops. A query-only change
  (`/search?q=a` → `/search?q=b`) is likewise a normal attempt: same
  pattern, guards re-run, one commit.
- **No matching route is not an error.** Globals still run with
  `pattern: None`; on `Allow` the target commits exactly as today and
  `resolve` keeping to return `None` (the app's `/*` 404 handling,
  `tests/notfound.rs`) is unchanged. A global guard may instead
  `Redirect` unknown paths to a not-found page.

## 4. Signal-model interactions (the fine print)

- **Tracked vs untracked reads.** Views keep subscribing by reading
  `router.current` — `path()` uses `get()` (`lib.rs:96-98`), so an
  effect/computed calling `path()` tracks the committed location and
  re-runs once per committed navigation, as today. The pipeline itself
  reads `from` with `get_untracked()`: if `try_navigate` is (against
  advice) called from inside an effect body, the router must not
  subscribe that effect to `current`, or every successful navigation
  would re-trigger its caller. The documented contract stays the
  existing one (`docs/signals.md` Pitfalls 1–2): call navigation from
  handlers/setup (no computation running → nothing subscribes), and
  guards read app signals with `get_untracked()` for the same reason —
  a guard's tracked read would subscribe whatever computation happens
  to be innermost, which is never the guard itself.
- **Ordering inside one handler matters, as with any snapshot.** Guards
  judge state as of the attempt. A handler that clears `dirty` and then
  navigates must clear first; one that navigates first is judged dirty.
  Inside `batch(...)` this is unchanged: values are visible immediately,
  only effect notifications defer.
- **Auth-style guards read the *current* snapshot at attempt time.**
  `logout.set(false); router.try_navigate("/login")` — the guard for
  `/login` sees logged-out state because the `set` happened before the
  attempt. Nothing re-evaluates guards when `auth` later changes (§2,
  rule 3); apps that want "kick out on logout" write that effect
  themselves, ending in an explicit navigation.
- **Feedback is imperative.** `Blocked` goes to the handler that called
  `try_navigate`, which may set an app signal (snackbar text) — one
  ordinary binding effect, no router-originated notifications on block.
- **Panic safety (no half-commits).** The pipeline's plan phase performs
  no writes, so a panicking guard leaves `current` — and, on the
  `navigate_browser` path, history — untouched. Guards still must not
  panic (no `catch_unwind` in v1; on `wasm32` panics abort anyway), but
  the failure mode is "attempt aborted", never "committed then died".

## 5. Browser integration (WASM)

The memory pipeline above splits into **plan** (pure: `from` snapshot →
final target or rejection) and **commit**. Splitting is mandatory here:
today's push-then-set order (`lib.rs:140-147`) cannot be kept.

### 5.1 `navigate_browser`: plan, push final, then set

```text
today:  pushState(to)        → set(to)          # URL committed before any decision
guards: plan(to)             → pushState(final) → set(final)    # Allowed only
        plan(to) = Block/Loop → (no push, no set)                # URL & signal agree
```

Intermediate redirect targets never enter history — Back from the final
page goes to the page before the attempt, not through a chain of
login/index hops. `pushState`'s result is currently ignored
(`let _ =`, `lib.rs:144`); keep that in v1 — a failed push with a
committed signal is a pre-existing divergence, not worsened by guards,
since on the allowed path push and set still happen back-to-back
synchronously with the same final path.

### 5.2 `on_popstate`: cannot veto — repair with `replaceState`

The browser has already moved when the callback fires, and the signal
still holds `from`. So the plan's outcome maps to a *correction*, never
a push:

| Plan outcome | Signal | URL |
|---|---|---|
| `Allowed(final)` | `set(final)` | unchanged (browser already there; `final == to`) |
| `Redirect(final)` | `set(final)` | `replaceState(final)` |
| `Block` / `RedirectLoop` | **no `set`** | `replaceState(from)` |

`replaceState`, never `pushState(from)`: pushing the repaired entry
would strand the blocked entry in history, so Back/Forward would
oscillate between the blocked page and its correction. Replacing
rewrites the entry the user just landed on; the known wart is a
duplicated `from` entry (`[…, from, from]`) — unavoidable without
history-traversal APIs, and strictly better than leaving URL and signal
permanently diverged. `replace_state_with_url` lives on the same
web-sys `History` feature already enabled for `push_state_with_url`
(`crates/lumen-router/Cargo.toml:12`) — the implementation ticket
verifies this and needs no Cargo change unless the audit says otherwise.

Two inherited limitations stay out of scope: `on_popstate` reads
`location.pathname` only (`lib.rs:151-153`), so guards on a Back/Forward
attempt see a query-less target; and a panicking guard during popstate
leaves the browser-moved URL unrepaired until reload (§4).

### 5.3 Initial load and SSR: no guard evaluation

`Router::new` seeds `current` from the browser path (or `"/"` natively)
without running guards — there is no `from` to judge against, and
blocking the initial location would strand the app on a page the URL
disagrees with. SSR renders whatever `current` was seeded with;
`render_to_string` runs no guards. A deep link straight to a guarded
page therefore loads it in the SPA shell (§2, rule 5) — guards gate
*transitions*, exactly like client-side routers elsewhere.

## 6. Redirect loops

Two independent stops, both returning `RedirectLoop { chain }` with no
commit anywhere:

1. **Cycle detection:** a `Redirect(next)` whose `next` already appears
   in `chain` (string equality; `chain` starts with the original
   target). Self-redirect (`/a → /a`) is caught on the first hop.
2. **Hop cap:** `MAX_REDIRECTS = 8` redirects per attempt, for chains
   that never repeat exactly (e.g. a guard alternating `?next=` values,
   or an auth flag flapping between two guards). The cap is an internal
   constant in v1 — not configurable API.

Detection happens *before* the offending hop's guards run and before
any write, so a loop is indistinguishable from a block for the committed
state: signal untouched, history untouched (or repaired, §5.2). The
`chain` in the outcome is the observability surface — log it, don't
panic on it.

## 7. Worked examples (sketches)

```rust
// Auth: per-route guard on the resolved pattern, reads a snapshot.
router.add_route_guard("/admin/*", {
    let authed = authed.clone();
    move |req: &NavRequest<'_>| {
        if authed.get_untracked() { GuardDecision::Allow }
        else { GuardDecision::Redirect(format!("/login?next={}", req.to)) }
    }
});

// Dirty form: a global guard keyed on `from` blocks *leaving*.
router.add_guard({
    let dirty = dirty.clone();
    move |req: &NavRequest<'_>| {
        let leaving_edit = req.from.starts_with("/edit");
        if leaving_edit && dirty.get_untracked() {
            GuardDecision::Block
        } else { GuardDecision::Allow }
    }
});

// Handler: feedback is the caller's job, via the outcome
// (`router`/`snackbar` are the app's root-owned handles in scope).
move || match router.try_navigate("/dashboard") {
    NavOutcome::Allowed { .. } => {}
    NavOutcome::Blocked { .. } => snackbar.set("Unsaved changes".into()),
    NavOutcome::RedirectLoop { .. } => snackbar.set("Navigation error".into()),
};
```

Caveats carried over from existing router limits: `req.to` interpolated
into `?next=` is not percent-encoded (no decoding/encoding anywhere in
`parse_query`/`match_path` today — separate concern, ROADMAP #25), and
the `/admin/*` guard follows whatever pattern `resolve` returns under
first-match ordering today; if the specificity proposal
(`docs/route-priority.md`) lands, guards follow the resolved route
automatically because lookup is by resolved pattern.

## 8. Cost

Per attempt: one `resolve` per hop, `O(routes × segments)` — the same
linear scan the crate already treats as cheap ("routes are few",
`lib.rs:1-3`) — plus `O(guards)` snapshot reads, short-circuiting at
the first decision, plus one `parse_query` per hop. Navigations happen
at human timescale, never per render/keystroke/effect-run, so no
perf-budget concern. Allocations on the `Allow` path are today's
(`resolve`'s pattern/params, the `set` clone); the redirect `chain`
allocates only when a redirect actually occurs. No subscriptions are
created by the pipeline if callers/guards honour §4 — cost stays
O(affected) effects: one commit wakes each `current` binding once.

## 9. Alternatives considered

- **Watcher effect on `current` (set-then-revert):** rejected (§1.3) —
  paints blocked/intermediate pages, double-notifies, pollutes history,
  and re-entering `set` from a running effect is exactly the
  self-write the core skips (`docs/signals.md` Pitfall 5).
- **Guard as `Computed`/`Effect` deriving the allowed path:** rejected —
  decisions are per-attempt events, but `Computed` caches by equality:
  a retry after auth/dirty changes could return a stale cached verdict,
  and subscriptions would accumulate per attempt.
- **Globals only / per-route only:** rejected — globals-only duplicates
  pattern checks in every guard; route-only cannot express the
  leave-guard (§7), which must fire for *any* destination. Both kinds
  share one decision type and one ordering rule (§3.1).
- **Boolean or `Option<String>` return:** rejected — `false` conflates
  block and loop, and neither says where a redirect went; the
  three-variant outcome is the readable shape for handlers.
- **Async guards (`Future`/`async fn`):** deferred — there is no task
  runtime in core, and async introduces a pending state plus the
  out-of-order-completion race (two rapid attempts resolving backwards)
  needing a generation counter. A future design can add a
  `pending` signal then; v1 guards are synchronous predicates, and
  anything slow belongs behind a synchronous session snapshot signal.
- **Guard metadata on `Route` (builder):** rejected for v1 — would
  change `Route`'s shape and the `Router::new(&[&str])` call shape for
  no extra expressive power over pattern-keyed registration (§3).

## 10. Implementation tickets (one file each, per `AGENTS.md`)

| # | File | Change |
|---|---|---|
| G1 | `crates/lumen-router/src/lib.rs` | `GuardDecision`/`NavRequest`/`NavOutcome`; guard storage + `add_guard`/`add_route_guard`; plan/commit split; `try_navigate` + `navigate` wrapper; re-entrancy flag; `MAX_REDIRECTS` + cycle detection; `browser::navigate_browser` reorder (§5.1); `browser::on_popstate` `replaceState` repair (§5.2, verify web-sys `History` surface first). No Cargo change expected; the `lumen` facade needs no edit (`crates/lumen/src/lib.rs:17` already `pub use lumen_router as router`). |
| G2 | `crates/lumen-router/tests/nav_guards.rs` | Native/memory-path tests (no browser needed): no-guard parity with today; global block leaves `current` unchanged **and** an effect counting `current` re-runs does not run; route guard fires only for its resolved pattern (incl. via `:param` and `/*`); redirect commits final only, intermediate never observed by the counting effect; `from` preserved across hops; short-circuit (a guard after `Block` is never called); self-redirect, A→B→A cycle, and >8 distinct-hop chains return `RedirectLoop` uncommitted; block *after* a redirect hop; retry after block re-evaluates (flip the captured signal); unmatched path: global allow commits, global redirect commits final; query-only change re-runs guards; `navigate` wrapper is guarded; nested attempt returns `Blocked`. |
| G3 (optional, follow-up) | `examples/guards.rs` | Unwired sketch of §7 (auth + dirty-form), checked by eye like other example sketches — not built by any crate. |

Acceptance for G1+G2: `cargo test -p lumen-router` green including the
pre-existing suites (no-guard parity is the compatibility proof);
WASM-only paths (`navigate_browser`, `on_popstate`) checked with
`cargo check -p lumen-router --target wasm32` if the target is
installed, otherwise reported honestly per `AGENTS.md` rule 4;
manual browser check (block leaves URL unchanged, Back-to-blocked
repairs via replace) documented, not automated in v1.

## 11. Open questions / deferred

- **Exact hop cap** (8 proposed) and whether it should ever be
  configurable — internal constant in v1.
- **Async/pending guards** — needs its own design (runtime or
  signal-driven pending state + attempt generation counter); the
  synchronous `GuardDecision` return is the seam it would extend.
- **`MemoryHistory` unification** — guarded apps should route through
  `Router`; whether `MemoryHistory::push` should delegate to a router
  is a separate history-design ticket. Until then, §2 rule 5 stands:
  direct signal/`push` writes bypass guards by construction.
- **Blocked-attempt observability beyond the outcome** (e.g. a router
  `Signal` for a global snackbar) — deliberately not in v1 (§2 rule 4);
  add only if a second real consumer appears.
- **Scroll restoration on commit** — separate ticket (ROADMAP #27);
  guards do not interact with it beyond committing exactly once.
