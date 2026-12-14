# Scroll restoration: browser design for `lumen-router`

Status: design proposal only — no code change yet.
Scope: `crates/lumen-router/src/lib.rs`, `browser` module (`navigate_browser`,
`on_popstate`); no change to the memory/SSR path.

## 1. What exists today, and why scroll is wrong

Verified against the current tree — there is no scroll code anywhere in
`crates/`: no `scrollTo`, no `scrollRestoration`, no element-by-id lookup.
Navigation is two functions (`lib.rs:140-160`, WASM only):

- `navigate_browser` calls `history.pushState` with a `NULL` state and the
  target path, then `router.navigate(path)` — which only sets the `current`
  signal (`lib.rs:92-94`). `pushState` by specification does not scroll, so
  after a push the new page keeps the old page's scroll offset. This is the
  everyday bug: click a link, and the new page renders mid-scroll.
- `on_popstate` reads `location.pathname` and calls `router.navigate`
  (`lib.rs:149-160`). The event's `state` is ignored, and query and
  fragment fall away: both `on_popstate` and the initial
  `current_browser_path()` (`lib.rs:123-127`) use `pathname` only.
- Whether back/forward restores scroll today is left to the browser default
  (`history.scrollRestoration = "auto"`): the browser restores at traversal
  time, relative to whatever DOM exists at that instant. For a same-document
  SPA whose subtree is swapped by an effect after `popstate` fires — and
  whose height, images, and fonts may still be settling — that race either
  clamps to the old page's height or restores against the wrong layout.
- Anchors are not integrated at all. `Route::match_path` strips `?query`
  (`lib.rs:27`) but not `#fragment`, so `/docs#api` does not match `/docs`,
  and `/users/42#team` captures `id = "42#team"`. A pushState target such as
  `/docs#api` therefore resolves incorrectly before scroll even enters the
  picture (see §7 prerequisites).

Goals: push goes to top (or to the fragment target); back/forward returns to
the exact offset (or fragment) the entry was left at; a fresh load/reload
behaves as the browser would have, but deterministically. Non-goals: nested
scroll containers, virtualised lists, focus management, intercepting plain
`<a href>` clicks.

## 2. Decision: opt-in manual restoration in the `browser` module

Two strategies were considered:

| | A: keep browser "auto", scroll-to-top on push only | B: manual, own per-entry storage (recommended) |
|---|---|---|
| Push | scroll to 0,0 after render | same, decided by one pure function (§4) |
| Pop | browser restores, races the DOM swap and late layout | router restores the saved offset after render |
| Reload | browser restores per-entry offset | stored offset survives in `history.state` (§3) |
| Fragment on pop/push | fragment target may not exist yet when the browser tries | lookup + bounded retry after render (§5) |
| Cost | a listener never, state never | one rAF-coalesced passive scroll listener; one tiny state write per frame at most |
| Failure surface | silent wrong-position bugs, hard to test | deterministic decision table, degraded fallbacks (§6) |

Recommendation: **B**, behind an explicit opt-in install step in the
`browser` module (symmetric to the existing pattern: `on_popstate` returns a
`Closure` the caller keeps alive). Apps that never install keep today's
behaviour byte-for-byte, including the memory/`MemoryHistory` path
(`lib.rs:103-120`, whose `back()` is a no-op stub with no entry stack — there
is nothing to restore). Manual mode starts with setting
`history.scrollRestoration = "manual"` once, which also disables the
browser's competing auto-restore on pop **and** reload; the router becomes
solely responsible, which is the point. Installing twice is a no-op guarded
by a page-lifetime flag (the crate is single-threaded WASM; multiple
`on_popstate` registrations are a pre-existing hazard, out of scope here).

## 3. Where positions live: `history.state`, flushed continuously

Browser auto-restoration stores offsets internally per history entry;
manual mode must replace that. The store is the entry itself:

- **Schema.** The new entry created by `navigate_browser` carries a
  namespaced object in its state, alongside (never instead of) pre-existing
  object keys, e.g. one key holding the last flushed `{x, y}` pair. Today
  every entry this crate creates has `NULL` state, so there is no in-crate
  consumer to break; foreign object state is merged, foreign non-object
  state is left untouched and that entry simply has no saved position
  (fallback in §4). Two plain integers: quota is a non-issue.
- **Why not a URL-keyed map.** Keyed by URL, `/users/42` visited twice, or
  `/list?page=1` left at two offsets, collide. Keyed by a generated entry
  id, the id still has to live in `history.state` — so the map buys nothing
  over storing the pair directly, costs unbounded growth, and dies on
  reload. `history.state` survives reload, is truncated with forward
  entries automatically, and needs no eviction policy. Rejected.
- **Capture timing (the subtle part).** On popstate it is already too late
  to save the *outgoing* entry: `history.state` then denotes the target.
  Positions must therefore be flushed while their entry is current:
  1. a passive, rAF-coalesced `scroll` listener records the latest offset
     and writes it into the current entry via `replaceState` (no URL
     argument — the URL is never rewritten from a stored string, so query
     and fragment survive untouched), at most once per frame and only on
     change;
  2. `navigate_browser` additionally captures synchronously just before
     `pushState`, covering a scroll-and-click inside one frame;
  3. a `pagehide` flush covers back-forward-cache freeze, where a pending
     rAF may never run.
  Conversely, a programmatic restore fires `scroll` too. Capture is
  suppressed until a frame after each applied restore, so a clamped
  transient position (target page momentarily shorter than the saved
  offset) cannot overwrite the true saved value before layout settles.

## 4. The decision, as one pure table

Scroll behaviour is a pure function of navigation kind, fragment, and saved
position — testable natively, no DOM (§8). The `browser` module classifies
the kind itself: it *knows* when it calls `pushState` (push), runs inside
`popstate` (pop), and runs once at install (initial). Its own saving
`replaceState` calls are never navigations. Application of the outcome:

| Kind | Fragment | Saved position | Action |
|---|---|---|---|
| initial | — | no | leave alone (browser already at top / fragment case below) |
| initial | present | no | anchor to fragment |
| initial (reload) | any | yes | restore saved position |
| push | present | n/a (fresh entry) | anchor to fragment; missing after retry → top |
| push | absent | n/a | top (0,0) — including same path with different query, and fragment removed |
| pop (back or forward) | any | yes | restore saved position |
| pop | present | no | anchor to fragment |
| pop | absent | no | top |
| internal save / future replace | any | any | leave alone |

Precedence notes: a saved position beats a fragment on pop/initial, because
the saved offset is where the user actually was when leaving that entry
(which already reflects any earlier anchor jump). Back and forward are
deliberately indistinguishable — both read the target entry's saved value.
Hash-only pushes (same path and query, only `#…` changes) take the anchor
row; removing the fragment takes the top row. Split of path/query/fragment
is shared with routing (§7) so the router and the scroller can never
disagree about what the fragment is; the empty fragment and `top` resolve
to the top row without a lookup succeeding or failing on an element so
named.

## 5. Applying an action: order and timing

Effects in `lumen-core` run synchronously on `signal.set` outside a batch
(`notify` → `run_registered`), so the sequence inside `navigate_browser` is:

1. flush the outgoing entry's position (§3.2);
2. `history.pushState` with the new entry's (empty) scroll slot;
3. `router.navigate(...)` — bound effects update the DOM synchronously;
4. apply the §4 action immediately: instant scroll to (0,0) or the saved
   pair, or `scrollIntoView` on the fragment element — *instant*
   regardless of CSS `scroll-behavior`, since animating through a page on
   back/forward is never wanted; the element's own `scroll-margin` (the
   app's sticky-header offset) is honoured by the browser, no JS magic
   numbers;
5. re-apply once on the next animation frame and, for anchors, retry the
   lookup there — a navigation-generation counter, bumped per navigation,
   makes any superseded frame a no-op. The frame exists for layout that
   lands after the synchronous effects (web fonts, image boxes, an app
   that mounts its page subtree from a later effect); anchor retry is
   bounded to a small frame budget, then the top fallback stands. Async
   data pages that render their anchor target seconds later are out of
   scope: the app re-issues the same fragment navigation when ready.

On `popstate` the same steps 3–5 run under the pop row of the table; by
then the current entry is the target, so its saved position is read from
`event.state`. Anchor lookup means the element with that `id` in the new
DOM (fragment percent-decoded, raw form as fallback). Scrolling does not
move focus; heading-focus conventions stay with the app/`docs/a11y.md`.

Initial load follows install: the app installs after `mount` (which builds
the DOM once, `crates/lumen-web/src/lib.rs:24-32`), then the initial row
applies — anchor if the URL has one, saved position on reload, else
nothing. Back-forward-cache restores (`pagehide`/`pageshow` persisted)
fire neither `popstate` nor a scroll; the frozen page resumes as left and
the design touches nothing there.

## 6. Degradation and edge cases

- **State/API failures are silent degrade, never panic** — matching the
  existing `let _ =` posture on `pushState` (`lib.rs:142-144`). Sandboxed
  or opaque-origin contexts where `pushState`/`replaceState` throw, foreign
  non-object state that cannot be merged, undecodable saved state: the entry
  has no saved position and §4's fallback rows apply (anchor, else top).
- **Pre-upgrade entries** in a live back stack have `NULL` state and no
  recoverable offset; first pop to one lands on anchor-or-top. This is a
  one-time, one-session regression versus browser auto-restore and is the
  accepted migration cost of opting in.
- **Rapid navigation**: the generation counter (§5.5) collapses bursts;
  intermediate frames and pending anchor retries of superseded navigations
  do nothing. Back during a pending anchor retry cancels it the same way.
- **Same URL pushed twice** creates two entries with independent slots —
  the case a URL-keyed map cannot express (§3).
- **`replaceState` write rate**: the rAF coalescing bounds writes to one
  per frame; browsers that throttle history-state writes degrade to the
  last successful flush, which the §3.2 synchronous capture usually
  covers. Exact throttle (frame vs. timed) is an implementation-ticket
  measurement, not a design fork.
- **Nested scrollers** (`overflow: auto` panes) are not saved or restored;
  only the window scrolls. Deferred indefinitely; a future design would
  need stable container ids in the same state slot.

## 7. Prerequisites and boundaries with other tickets

This design assumes, and does not itself deliver:

1. **Full-URL parsing in the router.** `navigate_browser` targets,
   `current_browser_path`, and `on_popstate` must carry path + query +
   fragment (today: `pathname` only), and `match_path` must strip the
   fragment as it strips the query. One parser shared by matching and
   scrolling; percent-decoding policy follows `docs/percent-decoding.md`
   (roadmap #25) — this design only needs decode-with-raw-fallback for the
   element lookup.
2. **App-side page swapping.** `mount` builds once; reacting to
   `router.current` by swapping subtrees is app/effect code today (no
   in-repo example wires `navigate_browser`/`on_popstate` — only the
   tutorial's memory-mode `navigate`). Scroll application is sequenced
   after that synchronous effect work (§5); if a future renderer defers
   subtree swaps, the frame re-apply is the seam, and nothing here changes.
3. **WASM surface.** `crates/lumen-router/Cargo.toml:12` today enables only
   `Window, History, Location, PopStateEvent, EventTarget`. Document/element
   lookup and animation-frame callbacks need further `web-sys` features —
   the implementation ticket pins the exact list (cf. roadmap #48) and
   verifies with a `wasm32` build; the pure decision logic stays outside
   `cfg(wasm32)` so native tests cover it.

Explicitly not introduced: a `Scroll::Leave` navigation variant, replace
navigation, `<a>` click interception, and any change to `Router::navigate`,
`MemoryHistory`, or SSR output (no scroll markup is emitted server-side;
memory mode never touches `history`).

## 8. Acceptance tests for the implementation tickets

Per `AGENTS.md`: one file per ticket, tests under
`crates/<crate>/tests/<name>.rs`, run `cargo test -p lumen-router`.

- Native (decision table §4, no DOM): every row; saved-beats-fragment;
  fragment-removal on push → top; empty/`top` fragment → top; percent-encoded
  fragment decodes for lookup with raw fallback; same-URL entries keep
  independent saved positions; undecodable/foreign state → fallback rows.
- Parsing prerequisite (with §7.1's ticket): `/docs#api`, `/users/42#team`,
  `/a?x=1#api` resolve and expose the same fragment to scroll logic.
- Browser-level (wasm test or scripted manual checklist, recorded in the
  ticket): push → top instantly under `scroll-behavior: smooth`; back and
  forward restore offsets after a DOM swap and after late layout growth;
  push with present/missing fragment; reload restores the saved offset;
  scroll-then-immediate-back keeps the pre-back offset; state-throwing
  context degrades to anchor/top without panic; memory/SSR paths untouched.
